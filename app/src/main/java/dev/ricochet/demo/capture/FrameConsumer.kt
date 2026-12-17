package dev.ricochet.demo.capture

import android.media.Image
import android.media.ImageReader
import dev.ricochet.analysis.*
import dev.ricochet.core.*
import dev.ricochet.demo.*
import dev.ricochet.demo.recording.FrameRouter
import dev.ricochet.demo.recording.VideoEncoder
import dev.ricochet.demo.storage.DumpWriter
import kotlinx.coroutines.flow.update
import java.nio.ByteOrder
import java.util.concurrent.Executor
import kotlin.math.*

class FrameConsumer(
    maps:Executor,search:Executor,private val route:FrameRouter?,private val writer:DumpWriter?,
    private val encoder:VideoEncoder?,private val publish:(RenderData?,Options)->Unit
) {
    private var pixels=IntArray(0)
    private var start=0L
    private var count=0L
    private var reportAt=0L
    private var reportedFrames=0L
    private var encoded=0L
    private var fresh=0
    private var previous:Options?=null
    private var last:Stamp?=null
    private var paused=false
    private var snapshot=false
    private val observer=if(writer==null) EventSink.NONE else EventSink {
        writer.accept(it)
        if(it.kind==Kind.LOST || it.kind==Kind.JUMP)snapshot=true
    }
    private val engine=FrameAnalyzer(observer,maps,search)
    @Volatile var stopped=false

    // Called after the analysis handler, map and search queues have all drained.
    fun finish() {
        last?.let{engine.reset(it,"capture stopped")}
        route?.takeAnalysisStamp()?.let{writer?.accept(Event(it,Kind.SUPERSEDED,"capture stopped"))}
    }

    fun consume(reader:ImageReader) {
        if(stopped)return
        val image=try{reader.acquireLatestImage()}catch(_:IllegalStateException){null} ?: return
        val now=System.nanoTime()
        if(start==0L)start=now
        val s=route?.takeAnalysisStamp() ?: if(route==null)Stamp(++count,(now-start)/1000,image.timestamp,now)
            else {image.close();writer?.fail("分析帧缺少时间戳");return}
        val options=Session.options.value
        last=s
        try {
            if(previous!=options){
                writer?.accept(Event(s,Kind.SETTINGS,options.toString()))
                previous=options
            }
            val result=if(Session.dashboardVisible) {
                if(!paused)engine.reset(s,"dashboard")
                paused=true
                writer?.accept(Event(s,Kind.ANALYSIS,"dashboard"))
                null
            }else {
                paused=false
                val frame=read(image)
                val prediction=engine.analyze(frame,s,options.reflections,options.adaptive)
                if(snapshot){writer?.snapshot(s,frame);snapshot=false}
                prediction
            }
            val d=result?.decision
            if(d?.raw!=null && d.trace!=null)fresh++
            if(stopped)return
            val data=result?.let{
                val scene=it.scene
                val edges=it.decision.platform?.edges().orEmpty()
                RenderData(if(edges.isEmpty())scene else scene.copy(edges=scene.edges+edges),
                    it.decision.trace,it.style,s,observer)
            }
            writer?.accept(Event(s,Kind.PUBLISH,if(data==null)"clear" else "path",model=result?.model ?: 0))
            publish(data,options)
            if(reportAt==0L)reportAt=now
            if(now-reportAt>=500_000_000L){
                val seconds=(now-reportAt)*1e-9
                val recorded=encoder?.frames ?: 0L
                val message=when {
                    paused -> "助手界面已暂停分析"
                    result==null -> "等待游戏画面"
                    d?.trace==null -> "寻找瞄准线"
                    else -> "正在追踪"
                }
                Session.state.update{it.copy(message=message,edges=data?.scene?.edges?.size ?: 0,
                    reflections=d?.trace?.hits?.size ?: 0,trackingHz=fresh/seconds,
                    captureHz=(s.id-reportedFrames)/seconds,encodeHz=(recorded-encoded)/seconds,
                    recordedUs=if(writer!=null)s.us else 0L,bytes=(encoder?.bytes ?: 0)+(writer?.logBytes ?: 0))}
                fresh=0
                encoded=recorded
                reportedFrames=s.id
                reportAt=now
            }
        }catch(e:Exception){
            writer?.accept(Event(s,Kind.FAILURE,"analysis ${e.javaClass.simpleName}"))
            publish(null,options)
            Session.state.update{it.copy(message="分析失败")}
        }finally{image.close()}
    }

    private fun read(image:Image):Frame {
        val w=image.width
        val h=image.height
        if(pixels.size!=w*h)pixels=IntArray(w*h)
        val plane=image.planes[0]
        val buffer=plane.buffer
        if(plane.pixelStride==4 && plane.rowStride%4==0) {
            val ints=buffer.order(ByteOrder.BIG_ENDIAN).asIntBuffer()
            val stride=plane.rowStride/4
            for(y in 0 until h){ints.position(y*stride);ints.get(pixels,y*w,w)}
            for(i in pixels.indices)pixels[i]=(pixels[i] ushr 8) or (0xff shl 24)
        }else for(y in 0 until h)for(x in 0 until w){
            val i=y*plane.rowStride+x*plane.pixelStride
            pixels[y*w+x]=(0xff shl 24) or ((buffer.get(i).toInt() and 255) shl 16) or
                ((buffer.get(i+1).toInt() and 255) shl 8) or (buffer.get(i+2).toInt() and 255)
        }
        return Frame(w,h,pixels)
    }
}
