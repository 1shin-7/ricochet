package dev.ricochet.analysis

import dev.ricochet.core.*
import java.util.concurrent.Executor
import java.util.concurrent.ConcurrentLinkedQueue

/** Single outstanding sweep. Only the analysis thread publishes and journals a result. */
class Guidance(private val executor:Executor,private val advisor:Advisor,private val sink:EventSink) {
    private data class Result(val frame:Stamp,val model:Long,val version:Long,val request:AimRequest,
                              val choice:Suggestion?,val cost:Long,val failed:Boolean)
    private val ready=ConcurrentLinkedQueue<Result>()
    private var version=0L
    private var busy=false
    private var next=0L
    private var current:Result?=null

    fun clear(){
        version++
        next=0L
        current=null
    }

    private fun drain(at:Stamp,model:Long){
        val result=ready.poll() ?: return
        busy=false
        if(result.version!=version || result.model!=model)return
        current=result
        if(sink!==EventSink.NONE){
            val c=result.choice
            val reason=if(result.failed)"failed" else if(c==null)"unreachable" else
                "target=${c.target} span=${c.span} bounces=${c.bounces}"
            sink.accept(Event(at,Kind.ADVICE,"${result.request.policy} $reason candidates=${result.request.targets}",
                result.frame.id,model,result.cost))
        }
    }

    fun update(at:Stamp,model:Long,request:AimRequest?):Suggestion? {
        drain(at,model)
        if(request==null || request.targets.isEmpty() ||
            (request.player?.confidence ?: 1.0)<.8 || (request.other?.confidence ?: 1.0)<.8){
            clear()
            return null
        }
        val moving=request.player!=null || request.other!=null
        if(!busy && at.us>=next){
            val token=version
            busy=true
            next=at.us+if(moving)40_000 else 180_000
            executor.execute {
                val start=System.nanoTime()
                val result=runCatching{advisor.suggest(request)}
                ready.add(Result(at,model,token,request,result.getOrNull(),
                    (System.nanoTime()-start)/1000,result.isFailure))
            }
            drain(at,model)
        }
        val data=current ?: return null
        val choice=data.choice ?: return null
        if(data.model!=model || data.request.policy!=request.policy || data.request.limit!=request.limit ||
            at.us-data.frame.us>(if(moving)110_000 else 360_000))return null
        val ray=choice.ray.copy(origin=request.origin)
        val trace=Flight(request.scene,request.player,request.other,request.targets).solve(ray,request.limit)
        val hit=trace.termination.removePrefix("target ").toIntOrNull() ?: return null
        val target=request.targets[hit]
        if((target.center-choice.target).length()>target.radius*1.6)return null
        return choice.copy(ray=ray,target=target.center)
    }
}

/** Rotate around the projected player anchor, not around the first visible dash. */
fun aimPivot(ray:Ray,anchor:V):V =
    ray.origin+ray.direction*((anchor-ray.origin).dot(ray.direction))
