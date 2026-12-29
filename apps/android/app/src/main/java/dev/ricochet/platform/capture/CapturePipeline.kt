package dev.ricochet.platform.capture

import dev.ricochet.demo.localized
import dev.ricochet.demo.R

import android.content.Context
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.os.*
import android.view.Surface
import dev.ricochet.framework.FrameTime
import java.util.concurrent.Executors
import kotlin.math.*

class CapturePipeline<W:RecordingSink>(
    private val context:Context,
    private val projection:MediaProjection,
    private val host:CaptureHost<W>,
    private val notifyRecording:(Boolean)->Unit,
    private val stop:()->Unit
) {
    private val thread=HandlerThread("capture-gl").apply{start()}
    private val control=Handler(thread.looper)
    private val worker=HandlerThread("capture-analysis").apply{start()}
    private val processing=Handler(worker.looper)
    private val finalize=Executors.newSingleThreadExecutor()
    private var width=0
    private var height=0
    private var display:VirtualDisplay?=null
    private var reader:ImageReader?=null
    private var router:FrameRouter?=null
    private var writer:W?=null
    private var encoder:VideoEncoder?=null
    private var consumer:ImageConsumer?=null
    private var generation=0L
    @Volatile private var stopped=false

    private val callback=object:MediaProjection.Callback() {
        override fun onStop(){stop()}
        override fun onCapturedContentResize(w:Int,h:Int){
            if(!stopped && w>0 && h>0 && (w!=width || h!=height))configure(w,h,host.format)
        }
    }

    fun start(w:Int,h:Int) {
        projection.registerCallback(callback,control)
        control.post{if(!stopped)configure(w,h,host.format)}
    }

    fun update() {
        control.post {
            val o=host.format
            if(!stopped && width>0 && o.dump!=(router!=null))configure(width,height,o)
        }
    }

    private fun configure(w:Int,h:Int,o:CaptureFormat) {
        width=w
        height=h
        try {
            display?.surface=null
            detach()
            val token=++generation
            val scale=min(1.0,o.shortSide.toDouble()/min(w,h))
            val aw=max(2,(w*scale).roundToInt())
            val ah=max(2,(h*scale).roundToInt())
            val input=ImageReader.newInstance(aw,ah,PixelFormat.RGBA_8888,3)
            reader=input
            var target:Surface=input.surface
            if(o.dump) {
                val codec=VideoEncoder.open(w,h,o.fps,o.mbps)
                encoder=codec
                val sink=host.writer(codec.profile){reason->
                    control.post{
                        if(!stopped && token==generation)disable(reason)
                        else if(!stopped)host.failure(reason)
                    }
                }
                writer=sink
                host.changed()
                val gl=FrameRouter(codec,sink,w,h,aw,ah)
                router=gl
                target=gl.attach(control,input.surface)
                codec.start(sink)
                val rotation=if(Build.VERSION.SDK_INT>=30)context.getSystemService(android.hardware.display.DisplayManager::class.java)
                    .getDisplay(android.view.Display.DEFAULT_DISPLAY)?.rotation else null
                sink.record(FrameTime(0,0),StreamEvent.SETTINGS,
                    "source=${w}x$h analysis=${aw}x$ah rotation=$rotation profile=${codec.profile}")
            }
            val handler=host.consumer(router,writer,encoder)
            consumer=handler
            input.setOnImageAvailableListener({handler.consume(it)},processing)
            val dw=if(o.dump)w else aw
            val dh=if(o.dump)h else ah
            val dpi=context.resources.displayMetrics.densityDpi
            val current=display
            if(current==null) {
                display=checkNotNull(projection.createVirtualDisplay("Screen analysis",dw,dh,dpi,
                    DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,target,null,control))
            }else{
                current.resize(dw,dh,dpi)
                current.surface=target
            }
            val format=encoder?.profile?.toString().orEmpty()
            val downgraded=encoder?.profile?.let{it.fps<o.fps || it.width<w-8 || it.height<h-8}==true
            host.configured(format,downgraded,o.dump)
            if(!stopped)notifyRecording(o.dump)
        }catch(e:Exception) {
            if(o.dump && consumer==null)disable(e.message ?: localized(R.string.could_not_start_recording))
            else {
                host.failure(e.message ?: localized(R.string.screen_capture_failed))
                stop()
            }
        }
    }

    private fun disable(reason:String) {
        host.disableRecording(reason)
        configure(width,height,host.format)
    }

    private fun detach() {
        val source=reader
        val codec=encoder
        val sink=writer
        val captured=consumer
        captured?.stopped=true
        source?.setOnImageAvailableListener(null,null)
        router?.close()
        host.clear()
        reader=null;router=null;encoder=null;writer=null;consumer=null
        processing.post{
            source?.close()
            if(captured!=null || codec!=null || sink!=null){
                finalize.execute{
                    try {
                        try { codec?.finish() }
                        finally { captured?.finish() }
                    }catch(e:Exception){
                        sink?.fail(e.message ?: localized(R.string.could_not_finish_recording))
                    }finally{
                        sink?.finish()
                        if(sink!=null)host.changed()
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
                finalize.shutdown()
                worker.quitSafely()
            }
            thread.quitSafely()
        }
    }
}
