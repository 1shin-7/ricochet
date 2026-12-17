package dev.ricochet.dump

import dev.ricochet.analysis.*
import dev.ricochet.core.*

class Replay(private val solver:BodySolver=Instantaneous) {
    private val models=mutableMapOf<Long,Scene>()
    fun register(e:Event) {e.scene?.let{models[e.model]=it}}
    fun scene(event:Event)=models[event.model]
    fun solve(e:Event):Trace? {
        val d=e.decision ?: return null
        val sc=models[e.model] ?: return null
        val ray=d.aim ?: return null
        return if(d.timed)Flight(sc,d.platform,d.companionBody,d.targets).solve(ray,d.limit)
            else solver.solve(sc,d.platform,ray,d.limit)
    }
    fun compare(e:Event):Double? {
        val original=e.decision?.trace ?: return null
        val replayed=solve(e) ?: return Double.POSITIVE_INFINITY
        if(original.points.size!=replayed.points.size || original.termination!=replayed.termination ||
            original.hits!=replayed.hits)return Double.POSITIVE_INFINITY
        return original.points.indices.maxOf { (original.points[it]-replayed.points[it]).length() }
    }
}

data class VideoSample(val stamp:Stamp,val part:Int,val ptsUs:Long) {
    fun event()=Event(stamp,Kind.ENCODED,source=ptsUs,model=part.toLong())
    companion object {
        fun from(event:Event):VideoSample {
            require(event.kind==Kind.ENCODED)
            return VideoSample(event.stamp,event.model.toInt(),event.source)
        }
    }
}
