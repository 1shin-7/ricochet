package dev.ricochet.analysis

import dev.ricochet.core.*
import java.util.concurrent.Executor
import java.util.concurrent.ConcurrentLinkedQueue

/** Single-owner frame processing. Background results cross back at frame boundaries. */
class FrameAnalyzer(
    private val sink: EventSink = EventSink.NONE,
    private val maps: Executor = Executor { it.run() },
    private val search: Executor = Executor { it.run() },
    private val tracker: PlatformTracker = PlatformTracker(),
    private val solver: BodySolver = Instantaneous
) {
    private val pending=ConcurrentLinkedQueue<(Stamp)->Unit>()
    private val cache=SceneCache()
    private var fusion=GridFusion()
    private var gate=SceneGate()
    private val filter=AimFilter()
    private val corners=CornerGuard()
    private val curtain=TransitionGate()
    private var scene:Scene?=null
    private var model=0L
    private var epoch=0
    private var lastRelease=-1L
    private var mapBusy=false
    private var searchBusy=false
    private var lastProbe=-100L
    private var nextSearch=0L
    private var visible=false
    private var previous:Platform?=null
    private var previousAmmo:Int?=null
    private var lastGood:Event?=null
    private var fallback:Candidate?=null
    private var scratch=IntArray(0)
    private var mapPixels=IntArray(0)
    private var searchPixels=IntArray(0)
    private data class Candidate(val stamp:Stamp,val body:Platform?,val ray:Ray,val anchor:V?)

    private fun drain(at:Stamp) {
        while(true) (pending.poll() ?: return)(at)
    }

    fun reset(at:Stamp,reason:String) {
        epoch++
        scene=null
        fusion=GridFusion()
        gate=SceneGate()
        visible=false
        lastProbe=-100
        nextSearch=0
        filter.reset()
        corners.reset()
        tracker.reset()
        lastGood=null
        previous=null
        previousAmmo=null
        lastRelease=-1L
        fallback=null
        drain(at)
        sink.accept(Event(at,Kind.RESET,reason))
    }

    private fun requestMap(f:Frame, at:Stamp, mask:Bounds?, probe:ByteArray, reason:String) {
        val token=epoch
        val state=fusion
        val subset=if(reason=="resample")gate.resample() else null
        val size=f.width*f.height
        if(mapPixels.size!=size)mapPixels=IntArray(size)
        val input=Frame(f.width,f.height,f.pixels.copyInto(mapPixels,0,0,size))
        mapBusy=true
        sink.accept(Event(at,Kind.MAP_REQUEST,reason))
        maps.execute {
            val start=System.nanoTime()
            val generation=state.generation
            val before=cache.hits
            var pendingTiles=intArrayOf()
            var details:String?=null
            val result=runCatching {
                GridScene.build(input,state,cache,mask,subset){ report ->
                    pendingTiles=report.pending
                    if(sink!==EventSink.NONE)details=report.describe()
                }
            }
            val cost=(System.nanoTime()-start)/1000
            pending.add { applied ->
                mapBusy=false
                val built=result.getOrNull()
                val disposition=when {
                    epoch!=token -> "stale"
                    built==null -> result.exceptionOrNull()?.javaClass?.simpleName ?: "not visible"
                    else -> {
                        if(state.generation!=generation)filter.reset()
                        if(built!=scene) {
                            model++
                            scene=built
                            sink.accept(Event(applied,Kind.MODEL,"static",at.id,model,scene=built))
                        }
                        gate.committed(at.us/1000,probe,pendingTiles,subset)
                        details?.let{sink.accept(Event(applied,Kind.GRID,it,at.id,model))}
                        if(cache.hits>before)"cache hit" else "rebuilt"
                    }
                }
                sink.accept(Event(applied,Kind.MAP_RESULT,disposition,at.id,model,cost))
            }
        }
    }

    private fun requestSearch(f:Frame, at:Stamp, body:Platform?) {
        val token=epoch
        val size=f.width*f.height
        if(searchPixels.size!=size)searchPixels=IntArray(size)
        val input=Frame(f.width,f.height,f.pixels.copyInto(searchPixels,0,0,size))
        searchBusy=true
        sink.accept(Event(at,Kind.FALLBACK_REQUEST))
        search.execute {
            val start=System.nanoTime()
            val evidence=AimEvidence()
            val result=runCatching { Vision.fallbackAim(input,evidence) }
            val elapsed=(System.nanoTime()-start)/1000
            pending.add { applied ->
                searchBusy=false
                val ray=result.getOrNull()
                val disposition=when {
                    token!=epoch || at.id<=lastRelease -> "reset"
                    result.isFailure -> "failed"
                    ray==null -> "no line"
                    applied.us-at.us>55_000 -> "expired"
                    at.id<(lastGood?.source ?: 0) -> "superseded"
                    else -> { fallback=Candidate(at,body,ray,evidence.anchor); "candidate" }
                }
                if(token==epoch)nextSearch=at.us+if(ray==null)65_000 else 12_000
                sink.accept(Event(applied,Kind.FALLBACK_RESULT,disposition,at.id,model,elapsed))
            }
        }
    }

    fun analyze(f:Frame,at:Stamp,limit:Int,adaptive:Boolean=true):Prediction? {
        val started=System.nanoTime()
        drain(at)
        val now=at.us/1000
        val game=GridScene.matches(f)
        val wasActive=curtain.active
        val suspended=curtain.update(f,at.us,game)
        if(wasActive!=suspended) {
            sink.accept(Event(at,Kind.TRANSITION,if(suspended)"enter" else "exit"))
            if(suspended)reset(at,"transition")
        }
        if(suspended){
            sink.accept(Event(at,Kind.ANALYSIS,"transition ${curtain.score}"))
            return null
        }
        if(!game){
            if(visible)reset(at,"game hidden")
            sink.accept(Event(at,Kind.ANALYSIS,"outside game"))
            return null
        }
        visible=true
        val body=tracker.observe(f,now)
        val prior=previous
        val changed=body?.id!=prior?.id
        if(changed) {
            filter.reset()
            corners.reset()
            lastGood=null
            fallback=null
            epoch++
            fusion=GridFusion()
            gate=SceneGate()
            scene=null
        }
        if(body?.reversed==true)sink.accept(Event(at,Kind.TURN,"horizontal"))
        previous=body
        if(!mapBusy && (scene==null || now-lastProbe>=50)){
            lastProbe=now
            val probe=GridScene.probe(f,body?.mask)
            val reason=if(scene==null)"initial" else gate.reason(now,probe)
            sink.accept(Event(at,Kind.PROBE,"${probe.contentHashCode()} ${gate.changeCount} $reason"))
            if(reason!="stable")requestMap(f,at,body?.mask,probe,reason)
        }
        drain(at)
        if(scratch.size!=f.width/2*(f.height/2))scratch=IntArray(f.width/2*(f.height/2))
        val evidence=AimEvidence()
        var raw=Vision.fastAim(f,scratch,evidence)
        var source=at.id
        var mode="fast"
        if(raw==null) {
            if(!searchBusy && at.us>=nextSearch) requestSearch(f,at,body)
            drain(at)
            val candidate=fallback
            mode=when {
                candidate==null -> if(searchBusy)"searching" else "missing"
                candidate.body?.id!=body?.id || body?.reversed==true -> "motion reset"
                at.us-candidate.stamp.us>55_000 -> "expired"
                else -> {
                    source=candidate.stamp.id
                    val offset=if(body!=null && candidate.body!=null)body.center-candidate.body.center else V(0.0,0.0)
                    raw=candidate.ray.copy(origin=candidate.ray.origin+offset)
                    evidence.anchor=candidate.anchor?.plus(offset)
                    "fallback"
                }
            }
        } else if(fallback!=null)mode="fast superseded fallback"
        fallback=null
        val ammo=ammoCount(f)
        val fired=ammo!=null && previousAmmo==ammo+1
        if(ammo!=null)previousAmmo=ammo
        val last=lastGood
        if(fired) {
            val valid=last!=null && at.us-last.stamp.us<=100_000
            sink.accept(Event(at,Kind.SHOT,if(valid)"latched" else "no fresh aim",
                if(valid)last.stamp.id else 0,if(valid)last.model else 0,decision=if(valid)last.decision else null))
            filter.reset()
            corners.reset()
            lastGood=null
            raw=null
            mode="released"
            lastRelease=at.id
        }
        if(body!=null && last!=null && at.us-last.stamp.us>45_000)filter.reset()
        val motion=if(body!=null && prior!=null && !changed)body.center-prior.center else null
        val guide=filter.update(now,raw,motion)
        if(raw==null && guide!=null && last!=null){
            source=last.source
            mode="held $mode"
            evidence.anchor=last.decision?.anchor?.let{if(motion==null)it else it+motion}
        }
        val current=scene
        val launch=if(current!=null && guide!=null)LaunchResolver.resolve(current,guide,evidence.anchor) else guide
        if(sink!==EventSink.NONE && guide!=null && launch!=guide)
            sink.accept(Event(at,Kind.LAUNCH,"guide=${guide.origin} origin=${launch?.origin} anchor=${evidence.anchor}",source,model))
        val selected=if(current!=null && launch!=null && current.edges.size>=4){
            val candidate=solver.solve(current,body,launch,limit)
            if(body==null)corners.choose(current,launch,candidate,at.us,limit) else Selection(launch,candidate)
        }else {corners.reset();null}
        if(selected?.held==true && last!=null){
            mode="corner hold"
            source=last.source
        }
        if(selected?.diagnostic!=null && sink!==EventSink.NONE)
            sink.accept(Event(at,Kind.CORNER,selected.diagnostic,source,model))
        val aim=selected?.ray ?: launch
        val path=selected?.trace
        val before=last?.decision?.trace?.hits?.firstOrNull()
        val after=path?.hits?.firstOrNull()
        if(sink!==EventSink.NONE && before!=null && after!=null &&
            (before.normal!=after.normal || (before.point-after.point).length()>f.width*.04))
            sink.accept(Event(at,Kind.FIRST_HIT,"from=$before to=$after",last.stamp.id,model))
        val style=path?.let{Foreground.style(f,it,adaptive)}
        val decision=Decision(raw,aim,body,path,limit,ammo,evidence.anchor,evidence.coarse,
            evidence.candidates,evidence.inliers,if(sink===EventSink.NONE)byteArrayOf() else style?.pack() ?: byteArrayOf())
        val event=Event(at,Kind.ANALYSIS,mode,source,if(current!=null)model else 0,
            (System.nanoTime()-started)/1000,decision)
        sink.accept(event)
        if(last?.decision?.aim!=null && aim==null && !fired) {
            sink.accept(Event(at,Kind.LOST,mode,last.stamp.id,model))
            lastGood=null
        }
        val oldEnd=last?.decision?.trace?.points?.lastOrNull()
        if(oldEnd!=null && path!=null && (oldEnd-path.points.last()).length()>f.width*.4)
            sink.accept(Event(at,Kind.JUMP,"endpoint",last.stamp.id,model))
        if(raw!=null && path!=null)lastGood=event
        return current?.let { Prediction(it,model,decision,style) }
    }
}
