package dev.ricochet.analysis

import dev.ricochet.core.*
import kotlin.math.*

enum class AimPolicy { TOLERANCE, NEAREST }

data class Suggestion(val ray:Ray,val target:V,val span:Double,val bounces:Int,val policy:AimPolicy) {
    fun strokes(scene:Scene,draw:(V,V)->Unit){
        val d=ray.direction
        val n=V(-d.y,d.x)
        val wall=Ricochet.trace(scene,ray,0).points.last()
        val length=minOf(scene.width*.17,(wall-ray.origin).length()*.97,(target-ray.origin).length())
        val head=min(scene.width*.018,length*.27)
        val tip=ray.origin+d*length
        for(i in 0..3)draw(ray.origin+d*(length*(.10+i*.22)),ray.origin+d*(length*(.23+i*.22)))
        draw(tip,tip-d*head+n*(head*.66))
        draw(tip,tip-d*head-n*(head*.66))
    }
}
data class AimRequest(val scene:Scene,val origin:V,val player:Platform?,val other:Platform?,
                      val targets:List<Target>,val limit:Int,val policy:AimPolicy)
fun interface Advisor { fun suggest(request:AimRequest):Suggestion? }

/** Find contiguous hit windows on a circle, including the seam at zero degrees.
 * A different collision sequence splits the interval even for the same actor. */
object WindowAdvisor : Advisor {
    private data class Route(val target:Int,val normals:List<V>)
    override fun suggest(request:AimRequest):Suggestion? = with(request) {
        if(targets.isEmpty() || listOfNotNull(player,other).any{it.confidence<.8})return null
        val flight=Flight(scene,player,other,targets)
        fun ray(deg:Double):Ray {
            val a=Math.toRadians(deg)
            return Ray(origin,V(cos(a),sin(a)))
        }
        fun route(angle:Double):Route? {
            val trace=flight.solve(ray(angle),limit)
            val id=trace.termination.removePrefix("target ").toIntOrNull() ?: return null
            return Route(id,trace.hits.map{it.normal})
        }
        val n=360
        val routes=Array(n){route(it.toDouble())}
        val begin=routes.indices.firstOrNull{routes[it]!=routes[(it+n-1)%n]} ?: 0
        var start=begin
        var best:Suggestion?=null
        var bestDistance=Double.POSITIVE_INFINITY
        while(start<begin+n){
            val path=routes[start%n]
            var end=start+1
            while(end<begin+n && routes[end%n]==path)end++
            if(path!=null){
                fun boundary(inside:Int,outside:Int):Double {
                    var a=inside.toDouble()
                    var b=outside.toDouble()
                    repeat(5){
                        val mid=(a+b)*.5
                        if(route(mid)==path)a=mid else b=mid
                    }
                    return a
                }
                val lo=boundary(start,start-1)
                val hi=boundary(end-1,end)
                val mid=(lo+hi)*.5
                val target=targets[path.target].center
                val distance=(target-origin).length()
                val prior=best
                val better=when {
                    prior==null -> true
                    policy==AimPolicy.NEAREST && distance!=bestDistance -> distance<bestDistance
                    abs(hi-lo-prior.span)>.05 -> hi-lo>prior.span
                    else -> path.normals.size<prior.bounces
                }
                if(better && hi-lo>=.35 && route(mid)==path && route(mid-.15)==path && route(mid+.15)==path){
                    best=Suggestion(ray(mid),target,hi-lo,path.normals.size,policy)
                    bestDistance=distance
                }
            }
            start=end
        }
        best
    }
}
