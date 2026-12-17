package dev.ricochet.analysis

import dev.ricochet.core.*
import kotlin.math.*

data class Selection(val ray:Ray, val trace:Trace, val diagnostic:String?=null,val held:Boolean=false)

/** Defer a disputed corner by at most one sample. Never combine points from different rays. */
class CornerGuard {
    private var previous:Selection?=null
    private var previousScene:Scene?=null
    private var previousLimit=0
    private var lastUs=0L
    private var waiting=false

    fun reset(){
        previous=null
        previousScene=null
        waiting=false
    }

    fun choose(scene:Scene,ray:Ray,trace:Trace,us:Long,limit:Int):Selection {
        val prior=previous
        val next=Selection(ray,trace)
        val result=if(prior==null || previousScene!==scene || previousLimit!=limit ||
            us-lastUs !in 1L..50_000L)next else compare(scene,prior,next)
        waiting=result.held
        if(!waiting)previous=next
        previousScene=scene
        previousLimit=limit
        lastUs=us
        return result
    }

    private fun compare(scene:Scene,prior:Selection,next:Selection):Selection {
        val a=prior.ray.direction
        val b=next.ray.direction
        val angle=abs(atan2(a.cross(b),a.dot(b)))
        val offset=abs((prior.ray.origin-next.ray.origin).cross(a))
        val scale=scene.width/706.0
        if(angle>Math.toRadians(.10) || offset>1.2*scale)return next
        val old=prior.trace
        val fresh=next.trace
        var travel=0.0
        for(i in 0 until min(old.hits.size,fresh.hits.size)){
            val x=old.hits[i]
            val y=fresh.hits[i]
            travel+=(x.point-old.points[i]).length()
            val uncertainty=min(4*scale,.55*scale+offset+travel*angle)
            if(x.normal==y.normal && (x.point-y.point).length()<=max(6*scale,uncertainty*2))continue
            val first=face(scene,x)
            val second=face(scene,y)
            if(first==second)return next
            val margin=min(distance(first,x),distance(second,y))
            if(margin>uncertainty)return next
            val choice=if(waiting)next else prior
            return choice.copy(held=!waiting,diagnostic="bounce=${i+1} edges=$first,$second margin=$margin " +
                "angleRad=$angle uncertaintyPx=$uncertainty held=${!waiting}")
        }
        return next
    }

    private fun face(scene:Scene,hit:Hit)=scene.edges.indexOfFirst { edge ->
        val displacement=hit.point-edge.a
        edge.normal.dot(hit.normal)<-.999999 &&
            abs(displacement.dot(edge.normal))<1e-4 &&
            displacement.dot(hit.point-edge.b)<=1e-4
    }

    private fun distance(index:Int,hit:Hit):Double {
        val e=previousScene?.edges?.getOrNull(index) ?: return Double.POSITIVE_INFINITY
        return min((hit.point-e.a).length(),(hit.point-e.b).length())
    }
}
