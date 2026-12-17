package dev.ricochet.demo

import android.app.*
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.*
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.hardware.input.InputManager
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.*
import android.provider.Settings
import android.view.*
import dev.ricochet.core.*
import kotlin.math.*

class CaptureService:Service() {
    private val main=Handler(Looper.getMainLooper())
    private lateinit var worker:HandlerThread
    private lateinit var bg:Handler
    private lateinit var wm:WindowManager
    private var projection:MediaProjection?=null
    private var display:VirtualDisplay?=null
    private var reader:ImageReader?=null
    private var overlay:PathOverlay?=null
    private var params:WindowManager.LayoutParams?=null
    private var scene:Scene?=null
    private val mapExecutor=java.util.concurrent.Executors.newSingleThreadExecutor()
    private val fallbackExecutor=java.util.concurrent.Executors.newSingleThreadExecutor()
    private val mapBusy=java.util.concurrent.atomic.AtomicBoolean(false)
    private val fallbackBusy=java.util.concurrent.atomic.AtomicBoolean(false)
    private var epoch=0L
    private var lastFallback=0L
    private var fallbackInterval=14L
    private var rateStart=0L
    private var freshPaths=0
    private var trackingHz=0.0
    private var fallback:Pair<Long,Ray>?=null
    private var pixels=IntArray(0)
    private var coarse=IntArray(0)
    private var mapSnapshot=IntArray(0)
    private var fallbackSnapshot=IntArray(0)
    private var mapFusion=GridFusion()
    private var mapGate=SceneGate()
    private val sceneCache=SceneCache()
    private var lastProbe=0L
    private var lastRawTime=0L
    private var gameVisible=false
    private fun resetTracking(){epoch++;scene=null;mapFusion=GridFusion();mapGate=SceneGate();lastProbe=0;aimFilter.reset();fallback=null;lastRawTime=0;lastFallback=0;fallbackInterval=14;rateStart=0;freshPaths=0;trackingHz=0.0}
    private val aimFilter=AimFilter()
    
    private var lastFrame=0L
    private var lastStatus=0L
    private var captureW=0;private var captureH=0
    private val pendingRender=java.util.concurrent.atomic.AtomicReference<Pair<RenderData?,Options>?>(null)
    private val renderScheduled=java.util.concurrent.atomic.AtomicBoolean(false)
    private val renderLatest=object:Runnable{override fun run(){
        val latest=pendingRender.getAndSet(null)
        if(!closing&&latest!=null){val (result,o)=latest;overlay?.apply{data=if(Session.dashboardVisible)null else result;options=o;postInvalidateOnAnimation()};val p=params;if(p!=null){val max=if(Build.VERSION.SDK_INT>=31)getSystemService(InputManager::class.java).maximumObscuringOpacityForTouch else 1f;val a=min(o.opacity,max-.01f).coerceAtLeast(0f);if(abs(p.alpha-a)>.005f){p.alpha=a;overlay?.let{wm.updateViewLayout(it,p)}}}}
        renderScheduled.set(false);if(pendingRender.get()!=null&&renderScheduled.compareAndSet(false,true))main.post(this)
    }}
    private fun publish(data:RenderData?,options:Options=Session.options.value){pendingRender.set(data to options);if(renderScheduled.compareAndSet(false,true))main.post(renderLatest)}
    @Volatile private var closing=false
    private val callback=object:MediaProjection.Callback(){
        override fun onStop(){main.post{stopSelf()}}
        override fun onCapturedContentResize(width:Int,height:Int){if(width>0&&height>0)bg.post{if(!closing)resize(width,height)}}
        override fun onCapturedContentVisibilityChanged(isVisible:Boolean){ /* Full-display projection is used. */ }
    }
    override fun onCreate(){super.onCreate();wm=getSystemService(WindowManager::class.java);worker=HandlerThread("capture-analysis").apply{start()};bg=Handler(worker.looper);Session.load(this)
        getSystemService(NotificationManager::class.java).createNotificationChannel(NotificationChannel("capture","Screen capture",NotificationManager.IMPORTANCE_LOW))}
    override fun onBind(intent:Intent?)=null
    override fun onStartCommand(intent:Intent?,flags:Int,startId:Int):Int {
        if(intent?.action=="STOP"){stopSelf();return START_NOT_STICKY}
        if(projection!=null)return START_NOT_STICKY
        val open=PendingIntent.getActivity(this,0,Intent(this,MainActivity::class.java),PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val stop=PendingIntent.getService(this,1,Intent(this,CaptureService::class.java).setAction("STOP"),PendingIntent.FLAG_IMMUTABLE)
        val notification=Notification.Builder(this,"capture").setSmallIcon(android.R.drawable.ic_menu_view).setContentTitle("Ricochet is active").setContentText("Screen analysis stays on your device").setContentIntent(open).addAction(Notification.Action.Builder(null,"Stop",stop).build()).setOngoing(true).build()
        if(Build.VERSION.SDK_INT>=29)startForeground(1,notification,ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)else startForeground(1,notification)
        try {
            check(Settings.canDrawOverlays(this)){"Overlay permission is missing"}
            val data=if(Build.VERSION.SDK_INT>=33)intent?.getParcelableExtra("data",Intent::class.java)else @Suppress("DEPRECATION") intent?.getParcelableExtra<Intent>("data")
            check(data!=null){"Screen capture consent is missing"}
            projection=getSystemService(MediaProjectionManager::class.java).getMediaProjection(intent!!.getIntExtra("code",0),data) ?: error("Screen capture not available")
            projection!!.registerCallback(callback,bg)
            val bounds=if(Build.VERSION.SDK_INT>=30)wm.maximumWindowMetrics.bounds else @Suppress("DEPRECATION") android.graphics.Rect().also{val p=Point();wm.defaultDisplay.getRealSize(p);it.set(0,0,p.x,p.y)}
            val size=scaled(bounds.width(),bounds.height());captureW=size.first;captureH=size.second
            reader=makeReader(captureW,captureH)
            display=projection!!.createVirtualDisplay("Ricochet",captureW,captureH,resources.displayMetrics.densityDpi,DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,reader!!.surface,null,bg)
            attachOverlay();Session.state.value=LiveState(true,"Looking for aim line")
        }catch(e:Exception){Session.state.value=LiveState(false,e.message?:"Could not start capture");stopSelf()}
        return START_NOT_STICKY
    }
    private fun scaled(w:Int,h:Int):Pair<Int,Int>{val factor=min(1.0,706.0/min(w,h));return max(1,(w*factor).roundToInt()) to max(1,(h*factor).roundToInt())}
    private fun makeReader(w:Int,h:Int)=ImageReader.newInstance(w,h,PixelFormat.RGBA_8888,2).apply{setOnImageAvailableListener({r->analyze(r)},bg)}
    private fun resize(w:Int,h:Int){val (x,y)=scaled(w,h);if(x==captureW&&y==captureH)return;val old=reader;val fresh=makeReader(x,y);reader=fresh;captureW=x;captureH=y;display?.resize(x,y,resources.displayMetrics.densityDpi);display?.surface=fresh.surface;old?.close();resetTracking();gameVisible=false;publish(null)}
    private fun attachOverlay(){
        val alphaLimit=if(Build.VERSION.SDK_INT>=31)getSystemService(InputManager::class.java).maximumObscuringOpacityForTouch else 1f
        val p=WindowManager.LayoutParams(-1,-1,WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,PixelFormat.TRANSLUCENT).apply{gravity=Gravity.TOP or Gravity.LEFT;alpha=min(Session.options.value.opacity,alphaLimit-.01f).coerceAtLeast(0f);if(Build.VERSION.SDK_INT>=30)layoutInDisplayCutoutMode=WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS; if(Build.VERSION.SDK_INT>=30)setFitInsetsTypes(0)}
        overlay=PathOverlay(this);params=p;wm.addView(overlay,p)
    }
    private fun requestMap(frame:Frame,now:Long,probe:ByteArray){
        if(!mapBusy.compareAndSet(false,true))return
        val generation=epoch;val fusion=mapFusion;val gate=mapGate
        if(mapSnapshot.size!=frame.width*frame.height)mapSnapshot=IntArray(frame.width*frame.height)
        frame.pixels.copyInto(mapSnapshot,0,0,frame.width*frame.height)
        val snapshot=Frame(frame.width,frame.height,mapSnapshot)
        mapExecutor.execute{
            val old=fusion.generation
            val result=runCatching{GridScene.build(snapshot,fusion,sceneCache)}.getOrNull()
            bg.post{mapBusy.set(false);if(!closing&&generation==epoch){if(result!=null){if(fusion.generation!=old)aimFilter.reset();scene=result;gate.committed(now,probe)}}}
        }
    }
    private fun requestFallback(frame:Frame,now:Long){
        if(now-lastFallback<fallbackInterval||!fallbackBusy.compareAndSet(false,true))return
        lastFallback=now;val generation=epoch
        if(fallbackSnapshot.size!=frame.width*frame.height)fallbackSnapshot=IntArray(frame.width*frame.height)
        frame.pixels.copyInto(fallbackSnapshot,0,0,frame.width*frame.height)
        val snapshot=Frame(frame.width,frame.height,fallbackSnapshot)
        fallbackExecutor.execute{val ray=runCatching{Vision.fallbackAim(snapshot)}.getOrNull()
            bg.post{fallbackBusy.set(false);if(!closing&&generation==epoch){fallbackInterval=if(ray!=null)14L else 65L;if(ray!=null&&now>=lastRawTime)fallback=now to ray}}}
    }
    private fun analyze(r:ImageReader){
        val image=try{r.acquireLatestImage()}catch(_:Exception){null}?:return
        try{val now=SystemClock.elapsedRealtime();if(closing||r!==reader||now-lastFrame<14)return;lastFrame=now
            if(Session.dashboardVisible){if(gameVisible){resetTracking();gameVisible=false};publish(null);return}
            val plane=image.planes[0];val buffer=plane.buffer;val w=image.width;val h=image.height
            if(pixels.size!=w*h)pixels=IntArray(w*h)
            if(coarse.size!=(w/2)*(h/2))coarse=IntArray((w/2)*(h/2))
            // Bulk reads avoid four ByteBuffer calls for every screen pixel. RGBA bytes -> ARGB ints.
            if(plane.pixelStride==4&&plane.rowStride%4==0){
                val ints=buffer.order(java.nio.ByteOrder.BIG_ENDIAN).asIntBuffer();val stride=plane.rowStride/4
                for(y in 0 until h){ints.position(y*stride);ints.get(pixels,y*w,w)}
                for(i in pixels.indices)pixels[i]=(pixels[i] ushr 8) or (0xff shl 24)
            }else for(y in 0 until h)for(x in 0 until w){val i=y*plane.rowStride+x*plane.pixelStride;pixels[y*w+x]=(0xff shl 24) or ((buffer.get(i).toInt() and 255) shl 16) or ((buffer.get(i+1).toInt() and 255) shl 8) or (buffer.get(i+2).toInt() and 255)}
            val frame=Frame(w,h,pixels)
            if(!GridScene.matches(frame)){if(gameVisible){resetTracking();gameVisible=false};publish(null);if(now-lastStatus>250){lastStatus=now;Session.state.value=LiveState(true,"Waiting for game")};return}
            gameVisible=true
            if(!mapBusy.get()&&(scene==null||now-lastProbe>=50)){
                lastProbe=now;val probe=GridScene.probe(frame)
                if(scene==null||mapGate.shouldBuild(now,probe))requestMap(frame,now,probe)
            }
            var raw=Vision.fastAim(frame,coarse)
            if(raw!=null){lastRawTime=now;fallback=null}else{requestFallback(frame,now);val old=fallback;fallback=null;if(old!=null&&now-old.first<=55&&old.first>=lastRawTime)raw=old.second}
            val aim=aimFilter.update(now,raw);val sc=scene?:return;val o=Session.options.value
            val path=if(aim!=null&&sc.edges.size>=4)Ricochet.trace(sc,aim,o.reflections)else null
            publish(RenderData(sc,path,path?.let{Foreground.style(frame,it,o.adaptive)}),o)
            if(rateStart==0L)rateStart=now
            if(raw!=null&&path!=null)freshPaths++
            if(now-rateStart>=500){trackingHz=freshPaths*1000.0/(now-rateStart);freshPaths=0;rateStart=now}
            if(now-lastStatus>250){lastStatus=now;Session.state.value=LiveState(true,if(path==null)"Looking for aim line" else "Tracking",sc.edges.size,path?.hits?.size?:0,trackingHz)}
        }catch(e:Exception){publish(null);Session.state.value=LiveState(true,"Capture frame unavailable")}
        finally{image.close()}
    }
    override fun onDestroy(){closing=true;mapExecutor.shutdownNow();fallbackExecutor.shutdownNow();overlay?.let{runCatching{wm.removeView(it)}};overlay=null;bg.post{runCatching{reader?.close()};runCatching{display?.release()};runCatching{projection?.unregisterCallback(callback);projection?.stop()};worker.quitSafely()};if(Session.state.value.running)Session.state.value=LiveState(false,"Stopped");stopForeground(STOP_FOREGROUND_REMOVE);super.onDestroy()}
}

private class PathOverlay(context:android.content.Context):View(context){
    var data:RenderData?=null;var options=Options();private val paint=Paint(Paint.ANTI_ALIAS_FLAG)
    override fun onDraw(c:Canvas){super.onDraw(c);if(Session.dashboardVisible)return;val d=data?:return;val scene=d.scene
        // Never stretch a mismatched capture onto the device (app-only or multi-window capture).
        if(abs(width.toFloat()/height-scene.width.toFloat()/scene.height)>.035f)return
        val scale=width.toFloat()/scene.width; c.save();c.scale(scale,scale);c.translate(0f,(height/scale-scene.height)/2)
        fun line(a:V,b:V){c.drawLine(a.x.toFloat(),a.y.toFloat(),b.x.toFloat(),b.y.toFloat(),paint)}
        paint.strokeCap=Paint.Cap.ROUND;paint.style=Paint.Style.STROKE
        if(options.walls){paint.color=Color.rgb(164,123,255);paint.strokeWidth=1.2f;for(e in scene.edges)line(e.a,e.b)}
        val t=d.trace;val style=d.style
        if(t!=null){
            val chunks=style?.segments?:emptyList()
            for(seg in chunks){if(seg.index==0)continue // preserve the original yellow guide
                paint.style=Paint.Style.STROKE;paint.color=seg.ink.outline;paint.strokeWidth=options.width+2.4f;line(seg.a,seg.b)
                paint.color=seg.ink.fill;paint.strokeWidth=options.width;line(seg.a,seg.b)}
            if(options.nodes)for((i,h) in t.hits.withIndex()){
                val ink=style?.nodes?.getOrNull(i)?:Foreground.light
                paint.style=Paint.Style.STROKE;paint.strokeWidth=1.5f;paint.color=ink.outline;c.drawCircle(h.point.x.toFloat(),h.point.y.toFloat(),3.8f,paint)
                paint.strokeWidth=1f;paint.color=ink.fill;c.drawCircle(h.point.x.toFloat(),h.point.y.toFloat(),2.7f,paint)
            }
            val end=t.points.last();val ink=style?.end?:Foreground.light;val radius=max(6.5f,options.width*2.0f)
            paint.style=Paint.Style.FILL;paint.color=ink.outline;c.drawCircle(end.x.toFloat(),end.y.toFloat(),radius+2f,paint)
            paint.color=ink.fill;c.drawCircle(end.x.toFloat(),end.y.toFloat(),radius,paint)
        }
        c.restore()
    }
}
