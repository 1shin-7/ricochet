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
    private val fusion=GridFusion()
    private val aimFilter=AimFilter()
    
    private var lastMap=0L
    private var lastFrame=0L
    private var lastStatus=0L
    private var captureW=0;private var captureH=0
    private val pendingRender=java.util.concurrent.atomic.AtomicReference<Pair<RenderData?,Options>?>(null)
    private val renderScheduled=java.util.concurrent.atomic.AtomicBoolean(false)
    private val renderLatest=object:Runnable{override fun run(){
        val latest=pendingRender.getAndSet(null)
        if(!closing&&latest!=null){val (result,o)=latest;overlay?.apply{data=if(Session.dashboardVisible)null else result;options=o;invalidate()};val p=params;if(p!=null){val max=if(Build.VERSION.SDK_INT>=31)getSystemService(InputManager::class.java).maximumObscuringOpacityForTouch else 1f;val a=min(o.opacity,max-.01f).coerceAtLeast(0f);if(abs(p.alpha-a)>.005f){p.alpha=a;overlay?.let{wm.updateViewLayout(it,p)}}}}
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
    private fun resize(w:Int,h:Int){val (x,y)=scaled(w,h);if(x==captureW&&y==captureH)return;val old=reader;val fresh=makeReader(x,y);reader=fresh;captureW=x;captureH=y;display?.resize(x,y,resources.displayMetrics.densityDpi);display?.surface=fresh.surface;old?.close();scene=null;fusion.reset();aimFilter.reset();lastMap=0;publish(null)}
    private fun attachOverlay(){
        val alphaLimit=if(Build.VERSION.SDK_INT>=31)getSystemService(InputManager::class.java).maximumObscuringOpacityForTouch else 1f
        val p=WindowManager.LayoutParams(-1,-1,WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,PixelFormat.TRANSLUCENT).apply{gravity=Gravity.TOP or Gravity.LEFT;alpha=min(Session.options.value.opacity,alphaLimit-.01f).coerceAtLeast(0f);if(Build.VERSION.SDK_INT>=30)layoutInDisplayCutoutMode=WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS; if(Build.VERSION.SDK_INT>=30)setFitInsetsTypes(0)}
        overlay=PathOverlay(this);params=p;wm.addView(overlay,p)
    }
    private fun analyze(r:ImageReader){
        val image=try{r.acquireLatestImage()}catch(_:Exception){null}?:return
        try{val now=SystemClock.elapsedRealtime();if(closing||now-lastFrame<32)return;lastFrame=now
            val plane=image.planes[0];val buffer=plane.buffer;val w=image.width;val h=image.height;val pixels=IntArray(w*h)
            for(y in 0 until h){val offset=y*plane.rowStride;for(x in 0 until w){val i=offset+x*plane.pixelStride;val rr=buffer.get(i).toInt() and 255;val gg=buffer.get(i+1).toInt() and 255;val bb=buffer.get(i+2).toInt() and 255;pixels[y*w+x]=(255 shl 24) or (rr shl 16) or (gg shl 8) or bb}}
            val frame=Frame(w,h,pixels)
            if(Session.dashboardVisible || !GridScene.matches(frame)){scene=null;fusion.reset();aimFilter.reset();lastMap=0;publish(null);if(now-lastStatus>250){lastStatus=now;Session.state.value=LiveState(true,"Waiting for game")};return}
            val raw=Vision.aim(frame)
            // Refresh static collision geometry at most twice a second. No stale path if aim is missing.
            if(scene==null||now-lastMap>180){val generation=fusion.generation;scene=GridScene.build(frame,fusion);if(generation!=fusion.generation)aimFilter.reset();lastMap=now}
            val aim=aimFilter.update(now,raw);val sc=scene?:return;val o=Session.options.value;val path=if(aim!=null&&sc.edges.size>=4)Ricochet.trace(sc,aim,o.reflections)else null
            val result=RenderData(sc,path)
            publish(result,o)
            if(now-lastStatus>250){lastStatus=now;Session.state.value=LiveState(true,if(path==null)"Looking for aim line" else "Tracking",sc.edges.size,path?.hits?.size?:0)}
        }catch(e:Exception){publish(null);Session.state.value=LiveState(true,"Capture frame unavailable")}
        finally{image.close()}
    }
    override fun onDestroy(){closing=true;overlay?.let{runCatching{wm.removeView(it)}};overlay=null;bg.post{runCatching{reader?.close()};runCatching{display?.release()};runCatching{projection?.unregisterCallback(callback);projection?.stop()};worker.quitSafely()};if(Session.state.value.running)Session.state.value=LiveState(false,"Stopped");stopForeground(STOP_FOREGROUND_REMOVE);super.onDestroy()}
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
        val t=d.trace;if(t!=null){paint.color=Color.rgb(40,239,241);paint.strokeWidth=options.width;for(i in 1 until t.points.lastIndex)line(t.points[i],t.points[i+1]);if(options.nodes){paint.style=Paint.Style.FILL;for(h in t.hits)c.drawCircle(h.point.x.toFloat(),h.point.y.toFloat(),3f,paint)};paint.style=Paint.Style.STROKE;paint.color=Color.WHITE;val end=t.points.last();c.drawCircle(end.x.toFloat(),end.y.toFloat(),6f,paint)}
        c.restore()
    }
}
