package dev.ricochet.demo.capture

import android.media.ImageReader
import dev.ricochet.analysis.*
import dev.ricochet.core.*
import dev.ricochet.demo.*
import dev.ricochet.demo.R
import dev.ricochet.platform.capture.*
import dev.ricochet.session.AnalysisConfig
import dev.ricochet.session.NativeSession
import dev.ricochet.demo.storage.DumpWriter
import kotlinx.coroutines.flow.update
import kotlin.math.*

class FrameConsumer(
    private val route:FrameRouter?,private val writer:DumpWriter?,
    private val encoder:VideoEncoder?,
    open:(EventSink)->NativeSession,private val publish:(RenderData?,Options)->Unit
):ImageConsumer {
    private val pixels=ImagePixels()
    private var config:AnalysisConfig?=null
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
    private val engine=open(observer)
    @Volatile override var stopped=false

    // The analysis handler has drained before the native session is released.
    override fun finish() {
        last?.let{engine.reset(it,"capture stopped")}
        engine.close()
        route?.takeAnalysisStamp()?.let{writer?.accept(Event(it,Kind.SUPERSEDED,"capture stopped"))}
    }

    override fun consume(reader:ImageReader) {
        if(stopped)return
        val image=try{reader.acquireLatestImage()}catch(_:IllegalStateException){null} ?: return
        val now=System.nanoTime()
        if(start==0L)start=now
        val s=route?.takeAnalysisStamp() ?: if(route==null)Stamp(++count,(now-start)/1000,image.timestamp,now)
            else {image.close();writer?.fail(localized(R.string.missing_frame_timestamp));return}
        val options=Session.options.value
        last=s
        try {
            if(previous!=options){
                writer?.accept(Event(s,Kind.SETTINGS,options.toString()))
                previous=options
                config=AnalysisConfig(options.reflections,options.adaptive,options.activePolicy,options.priority,options.positions)
            }
            val result=if(Session.dashboardVisible) {
                if(!paused)engine.reset(s,"dashboard")
                paused=true
                writer?.accept(Event(s,Kind.ANALYSIS,"dashboard"))
                null
            }else {
                paused=false
                val plane=image.planes[0]
                val prediction=engine.frame(plane.buffer,image.width,image.height,plane.rowStride,
                    plane.pixelStride,s,checkNotNull(config))
                if(snapshot){writer?.snapshot(s,pixels.read(image));snapshot=false}
                prediction
            }
            val d=result?.decision
            if(d?.raw!=null && d.trace!=null)fresh++
            if(stopped)return
            val data=result?.let{
                val scene=it.decision.renderScene(it.scene)
                val guides=guideMarks(scene,it.decision.suggestion,it.decision.release,options.width)
                val path=if(options.hideWhenFiring && it.shot!=null)null else it.presented ?: it.decision.trace
                RenderData(TrajectoryPlan(scene,path,it.style,options.width,options.walls,
                    options.nodes,guides,it.shot?.takeIf{options.shots}),s,observer)
            }
            writer?.accept(Event(s,Kind.PUBLISH,if(data==null)"clear" else "path",model=result?.model ?: 0))
            publish(data,options)
            if(reportAt==0L)reportAt=now
            if(now-reportAt>=500_000_000L){
                val seconds=(now-reportAt)*1e-9
                val recorded=encoder?.frames ?: 0L
                val message=when {
                    paused -> localized(R.string.analysis_paused_while_the_assistant_is)
                    result==null -> localized(R.string.waiting_for_game)
                    d?.trace==null -> localized(R.string.looking_for_aim_guide)
                    else -> localized(R.string.tracking)
                }
                Session.state.update{it.copy(message=message,edges=data?.plan?.scene?.edges?.size ?: 0,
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
            Session.state.update{it.copy(message=localized(R.string.analysis_failed))}
        }finally{image.close()}
    }
}
