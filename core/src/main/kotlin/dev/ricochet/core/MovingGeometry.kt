package dev.ricochet.core

data class Bounds(val left:Double,val top:Double,val right:Double,val bottom:Double) {
    fun contains(x:Double,y:Double)=x in left..right && y in top..bottom
}

/** Translation of local-space faces at monotonic observation times. */
data class BodyPose(val timeMs:Long,val position:V)
data class TranslatingBody(val localEdges:List<Edge>,val pose:BodyPose,val velocityPerSecond:V=V(0.0,0.0)) {
    fun edgesAt(timeMs:Long,maxPredictionMs:Long=0):List<Edge>{
        val dt=(timeMs-pose.timeMs).coerceIn(0,maxPredictionMs.coerceAtLeast(0))/1000.0
        val p=pose.position+velocityPerSecond*dt
        return localEdges.map{Edge(it.a+p,it.b+p)}
    }
    fun observed(next:BodyPose):TranslatingBody {
        if(next.timeMs<=pose.timeMs)return this
        return copy(pose=next,velocityPerSecond=(next.position-pose.position)*(1000.0/(next.timeMs-pose.timeMs)))
    }
}
/** Instantaneous pose snapshot only. Does not solve time-of-impact for moving walls. */
fun Scene.withBodies(bodies:List<TranslatingBody>,timeMs:Long,maxPredictionMs:Long=0):Scene =
    if(bodies.isEmpty())this else copy(edges=edges+bodies.flatMap{it.edgesAt(timeMs,maxPredictionMs)})
