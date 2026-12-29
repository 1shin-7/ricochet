package dev.ricochet.demo

import android.app.*
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.*
import android.hardware.input.InputManager
import android.media.projection.MediaProjectionManager
import android.os.*
import android.provider.Settings
import android.view.*
import dev.ricochet.analysis.*
import dev.ricochet.platform.overlay.OverlayView
import dev.ricochet.platform.capture.CapturePipeline
import dev.ricochet.demo.capture.CaptureAdapter
import dev.ricochet.demo.storage.DumpWriter
import kotlin.math.*

class CaptureService:Service() {
    private val main=Handler(Looper.getMainLooper())
    private lateinit var wm:WindowManager
    private var pipeline:CapturePipeline<DumpWriter>?=null
    private var overlay:OverlayView?=null
    private var params:WindowManager.LayoutParams?=null
    @Volatile private var closing=false
    private val pendingRender=java.util.concurrent.atomic.AtomicReference<Pair<RenderData?,Options>?>(null)
    private val renderScheduled=java.util.concurrent.atomic.AtomicBoolean(false)
    private val renderLatest=object:Runnable{override fun run(){
        val latest=pendingRender.getAndSet(null)
        if(!closing&&latest!=null){val (result,o)=latest;overlay?.apply{data=if(Session.dashboardVisible)null else result;postInvalidateOnAnimation()};val p=params;if(p!=null){val max=if(Build.VERSION.SDK_INT>=31)getSystemService(InputManager::class.java).maximumObscuringOpacityForTouch else 1f;val a=min(o.opacity,max-.01f).coerceAtLeast(0f);if(abs(p.alpha-a)>.005f){p.alpha=a;overlay?.let{wm.updateViewLayout(it,p)}}}}
        renderScheduled.set(false);if(pendingRender.get()!=null&&renderScheduled.compareAndSet(false,true))main.post(this)
    }}
    private fun publish(data:RenderData?,options:Options=Session.options.value){val old=pendingRender.getAndSet(data to options)?.first
        old?.sink?.accept(Event(old.stamp,Kind.SUPERSEDED,"render"));if(renderScheduled.compareAndSet(false,true))main.post(renderLatest)}

    override fun onBind(intent:Intent?)=null
    override fun onCreate() {
        super.onCreate()
        wm=getSystemService(WindowManager::class.java)
        Session.load(this)
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel("capture",localized(R.string.screen_capture),NotificationManager.IMPORTANCE_LOW))
    }
    private fun notification(recording:Boolean):Notification {
        val flags=PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        val open=PendingIntent.getActivity(this,0,Intent(this,MainActivity::class.java),flags)
        val stop=PendingIntent.getService(this,1,Intent(this,CaptureService::class.java).setAction("STOP"),flags)
        return Notification.Builder(this,"capture").setSmallIcon(android.R.drawable.ic_menu_view)
            .setContentTitle(if(recording)localized(R.string.ricochet_recording) else localized(R.string.ricochet_analyzing))
            .setContentIntent(open).addAction(Notification.Action.Builder(null,localized(R.string.stop_assistant),stop).build())
            .setOngoing(true).build()
    }
    override fun onStartCommand(intent:Intent?,flags:Int,startId:Int):Int {
        if(intent?.action=="STOP"){stopSelf();return START_NOT_STICKY}
        if(intent?.action=="OPTIONS"){
            pipeline?.update() ?: stopSelf()
            return START_NOT_STICKY
        }
        if(pipeline!=null)return START_NOT_STICKY
        val notification=notification(Session.options.value.dump)
        if(Build.VERSION.SDK_INT>=29)startForeground(1,notification,ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)
        else startForeground(1,notification)
        try {
            check(Settings.canDrawOverlays(this)){localized(R.string.allow_display_over_other_apps)}
            val data=if(Build.VERSION.SDK_INT>=33)intent?.getParcelableExtra("data",Intent::class.java)
                else @Suppress("DEPRECATION") intent?.getParcelableExtra<Intent>("data")
            check(data!=null){localized(R.string.screen_capture_permission_required)}
            val projection=checkNotNull(getSystemService(MediaProjectionManager::class.java)
                .getMediaProjection(intent!!.getIntExtra("code",0),data))
            val bounds=if(Build.VERSION.SDK_INT>=30)wm.maximumWindowMetrics.bounds
                else @Suppress("DEPRECATION") Rect().also{val p=Point();wm.defaultDisplay.getRealSize(p);it.set(0,0,p.x,p.y)}
            val capture=CapturePipeline(this,projection,CaptureAdapter(this,::publish),
                {active->main.post{if(!closing)getSystemService(NotificationManager::class.java).notify(1,notification(active))}},
                {main.post{stopSelf()}})
            pipeline=capture
            attachOverlay()
            Session.state.value=LiveState(true,localized(R.string.starting))
            capture.start(bounds.width(),bounds.height())
        }catch(e:Exception){
            Session.state.value=LiveState(false,localized(R.string.could_not_start),failure=e.message)
            stopSelf()
        }
        return START_NOT_STICKY
    }
    private fun attachOverlay(){
        val alphaLimit=if(Build.VERSION.SDK_INT>=31)getSystemService(InputManager::class.java).maximumObscuringOpacityForTouch else 1f
        val p=WindowManager.LayoutParams(-1,-1,WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,PixelFormat.TRANSLUCENT).apply{gravity=Gravity.TOP or Gravity.LEFT;alpha=min(Session.options.value.opacity,alphaLimit-.01f).coerceAtLeast(0f);if(Build.VERSION.SDK_INT>=30)layoutInDisplayCutoutMode=WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS; if(Build.VERSION.SDK_INT>=30)setFitInsetsTypes(0)}
        overlay=OverlayView(this){Session.dashboardVisible};params=p;wm.addView(overlay,p)
    }

    override fun onDestroy(){
        closing=true
        overlay?.let{runCatching{wm.removeView(it)}}
        overlay=null
        pipeline?.close()
        val state=Session.state.value
        if(state.running)Session.state.value=LiveState(message=localized(R.string.stopped),failure=state.failure)
        stopForeground(STOP_FOREGROUND_REMOVE)
        super.onDestroy()
    }
}
