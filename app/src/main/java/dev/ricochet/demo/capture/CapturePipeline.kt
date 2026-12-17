package dev.ricochet.demo.capture

import android.content.Context
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.os.*
import android.view.Surface
import dev.ricochet.analysis.*
import dev.ricochet.demo.*
import dev.ricochet.demo.recording.*
import dev.ricochet.demo.storage.*
import kotlinx.coroutines.flow.update
import java.util.concurrent.Executors
import kotlin.math.*

class CapturePipeline(
    private val context:Context,
    private val projection:MediaProjection,
    private val publish:(RenderData?,Options)->Unit,
    private val notifyRecording:(Boolean)->Unit,
    private val stop:()->Unit
) {
    private val thread=HandlerThread("capture-gl").apply{start()}
    private val control=Handler(thread.looper)
    private val worker=HandlerThread("capture-analysis").apply{start()}
    private val processing=Handler(worker.looper)
    private val maps=Executors.newSingleThreadExecutor()
    private val searches=Executors.newSingleThreadExecutor()
    private val advice=Executors.newSingleThreadExecutor()
    private val finalize=Executors.newSingleThreadExecutor()
    private val store=DumpStore(context)
    private var width=0
    private var height=0
    private var display:VirtualDisplay?=null
    private var reader:ImageReader?=null
    private var router:FrameRouter?=null
    private var writer:DumpWriter?=null
    private var encoder:VideoEncoder?=null
    private var consumer:FrameConsumer?=null
    private var generation=0L
    @Volatile private var stopped=false

    private val callback=object:MediaProjection.Callback() {
        override fun onStop(){stop()}
        override fun onCapturedContentResize(w:Int,h:Int){
            if(!stopped && w>0 && h>0 && (w!=width || h!=height))configure(w,h,Session.options.value)
        }
    }

    fun start(w:Int,h:Int) {
        projection.registerCallback(callback,control)
        control.post{if(!stopped)configure(w,h,Session.options.value)}
    }

    fun update() {
        control.post {
            val o=Session.options.value
            if(!stopped && width>0 && o.dump!=(router!=null))configure(width,height,o)
        }
    }

    private fun configure(w:Int,h:Int,o:Options) {
        width=w
        height=h
        try {
            display?.surface=null
            detach()
            val token=++generation
            val scale=min(1.0,706.0/min(w,h))
            val aw=max(2,(w*scale).roundToInt())
            val ah=max(2,(h*scale).roundToInt())
            val input=ImageReader.newInstance(aw,ah,PixelFormat.RGBA_8888,3)
            reader=input
            var target:Surface=input.surface
            if(o.dump) {
                val codec=VideoEncoder.open(w,h,o.fps,o.mbps)
                encoder=codec
                val version=context.packageManager.getPackageInfo(context.packageName,0).versionName.orEmpty()
                val sink=store.create(codec.profile.toString(),o.toString(),version,o.reserveMb*1048576L){reason->
                    control.post{
                        if(!stopped && token==generation)disable(reason)
                        else if(!stopped)Session.state.update{it.copy(failure=reason)}
                    }
                }
                writer=sink
                Session.revision.update{it+1}
                val gl=FrameRouter(codec,sink,w,h,aw,ah)
                router=gl
                target=gl.attach(control,input.surface)
                codec.start(sink)
                val rotation=if(Build.VERSION.SDK_INT>=30)context.getSystemService(android.hardware.display.DisplayManager::class.java)
                    .getDisplay(android.view.Display.DEFAULT_DISPLAY)?.rotation else null
                sink.accept(Event(Stamp(0,0),Kind.SETTINGS,
                    "source=${w}x$h analysis=${aw}x$ah rotation=$rotation profile=${codec.profile}"))
            }
            val handler=FrameConsumer(maps,searches,advice,router,writer,encoder,publish)
            consumer=handler
            input.setOnImageAvailableListener({handler.consume(it)},processing)
            val dw=if(o.dump)w else aw
            val dh=if(o.dump)h else ah
            val dpi=context.resources.displayMetrics.densityDpi
            val current=display
            if(current==null) {
                display=checkNotNull(projection.createVirtualDisplay("Ricochet",dw,dh,dpi,
                    DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,target,null,control))
            }else{
                current.resize(dw,dh,dpi)
                current.surface=target
            }
            val format=encoder?.profile?.toString().orEmpty()
            val downgraded=encoder?.profile?.let{it.fps<o.fps || it.width<w-8 || it.height<h-8}==true
            Session.state.update{it.copy(format=format,recordedUs=0,bytes=0,encodeHz=0.0,
                failure=if(downgraded)"编码器能力受限，已降低规格" else if(o.dump)null else it.failure)}
            if(!stopped)notifyRecording(o.dump)
        }catch(e:Exception) {
            if(o.dump && consumer==null)disable(e.message ?: "录屏初始化失败")
            else {
                Session.state.update{it.copy(failure=e.message ?: "屏幕捕获失败")}
                stop()
            }
        }
    }

    private fun disable(reason:String) {
        val next=Session.options.value.copy(dump=false)
        Session.save(context,next)
        Session.state.update{it.copy(failure=reason)}
        configure(width,height,next)
    }

    private fun detach() {
        val source=reader
        val codec=encoder
        val sink=writer
        val captured=consumer
        captured?.stopped=true
        source?.setOnImageAvailableListener(null,null)
        router?.close()
        publish(null,Session.options.value)
        reader=null;router=null;encoder=null;writer=null;consumer=null
        processing.post{
            source?.close()
            if(codec!=null || sink!=null){
                val mapsDone=maps.submit {}
                val searchDone=searches.submit {}
                val adviceDone=advice.submit {}
                finalize.execute{
                    try {
                        codec?.finish()
                        mapsDone.get()
                        searchDone.get()
                        adviceDone.get()
                        captured?.finish()
                    }catch(e:Exception){
                        sink?.fail(e.message ?: "录制收尾失败")
                    }finally{
                        sink?.finish()
                        Session.revision.update{it+1}
                    }
                }
            }
        }
    }

    fun close() {
        stopped=true
        control.post {
            runCatching{display?.release()}
            runCatching{projection.unregisterCallback(callback)}
            runCatching{projection.stop()}
            detach()
            processing.post{
                maps.shutdown()
                searches.shutdown()
                advice.shutdown()
                finalize.shutdown()
                worker.quitSafely()
            }
            thread.quitSafely()
        }
    }
}
