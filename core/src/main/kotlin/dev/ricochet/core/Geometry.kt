package dev.ricochet.core

import kotlin.math.*

data class V(val x: Double, val y: Double) {
    operator fun plus(v: V) = V(x+v.x,y+v.y)
    operator fun minus(v: V) = V(x-v.x,y-v.y)
    operator fun times(s: Double) = V(x*s,y*s)
    fun dot(v: V) = x*v.x+y*v.y
    fun cross(v: V) = x*v.y-y*v.x
    fun length() = hypot(x,y)
    fun unit() = if(length()>1e-10) this*(1/length()) else V(0.0,0.0)
}
data class Edge(val a: V,val b: V) { val delta=b-a; val normal = V(-delta.y,delta.x).unit() }
data class Ray(val origin: V,val direction: V)
data class Hit(val point: V,val normal: V)
data class Trace(val points: List<V>,val hits: List<Hit>,val termination: String)
data class Scene(val width: Int,val height: Int,val edges: List<Edge>)

/** Distance along the current segment. Absorbing contacts have no reflecting normal. */
data class Contact(val distance:Double,val normal:V?,val target:Int=-1)
fun interface FlightField {
    fun nearest(origin:V,direction:V,travelled:Double,limit:Double):Contact?
}

object Ricochet {
    // Lattice normals have exact reflection permutations. Preserve components across
    // repeated diagonal bounces instead of re-normalizing after each reflection.
    private fun reflected(d:V,n:V):V = when {
        abs(n.x)<1e-12 -> V(d.x,-d.y)
        abs(n.y)<1e-12 -> V(-d.x,d.y)
        abs(abs(n.x)-abs(n.y))<1e-12 -> if(n.x*n.y>0) V(-d.y,-d.x) else V(d.y,d.x)
        else -> (d-n*(2*d.dot(n))).unit()
    }
    fun trace(scene: Scene, ray: Ray, reflections: Int, range: Double = hypot(scene.width.toDouble(),scene.height.toDouble())*20,
              field:FlightField?=null): Trace {
        var o=ray.origin; var d=ray.direction.unit(); var left=range.coerceAtLeast(0.0)
        val points=mutableListOf(o); val hits=mutableListOf<Hit>()
        if(d.length()<.5) return Trace(points,hits,"invalid direction")
        val eps=1e-5
        repeat(reflections.coerceIn(0,64)+1) { i ->
            var best=Double.POSITIVE_INFINITY; val normals=mutableListOf<V>()
            for(e in scene.edges) {
                val s=e.delta; val q=e.a-o; val det=d.cross(s)
                if(abs(det)<1e-10) continue
                val t=q.cross(s)/det; val u=q.cross(d)/det
                if(t<=eps || u< -1e-7 || u>1+1e-7) continue
                // Contours are oriented with solid on the right; only entering faces collide.
                val n=e.normal*(-1.0)
                if(d.dot(n)>= -1e-9) continue
                if(t<best-1e-4){best=t; normals.clear(); normals.add(n)}
                else if(abs(t-best)<=1e-4) normals.add(n)
            }
            val contact=field?.nearest(o,d,range-left,min(best,left))
            if(contact!=null && contact.distance>eps && contact.distance<best-eps && contact.distance<=left){
                val normal=contact.normal
                if(normal==null){
                    points.add(o+d*contact.distance)
                    return Trace(points,hits,"target ${contact.target}")
                }
                best=contact.distance
                normals.clear()
                normals.add(normal)
            }
            if(!best.isFinite() || best>left) {
                // Clip rays that escape the captured scene; do not reflect at image boundaries.
                val exit=listOf(if(d.x>0)(scene.width-o.x)/d.x else if(d.x<0)-o.x/d.x else Double.POSITIVE_INFINITY,
                    if(d.y>0)(scene.height-o.y)/d.y else if(d.y<0)-o.y/d.y else Double.POSITIVE_INFINITY).filter{it>=0}.minOrNull()?:left
                points.add(o+d*min(left,exit)); return Trace(points,hits,if(left<=exit)"range" else "escaped")
            }
            val p=o+d*best; points.add(p); left-=best
            if(i==reflections.coerceIn(0,64)) return Trace(points,hits,"reflection limit")
            val unique=normals.distinctBy{(it.x*1000).roundToInt() to (it.y*1000).roundToInt()}
            val n=unique.fold(V(0.0,0.0)){a,b->a+b}.unit()
            if(n.length()<.5) return Trace(points,hits,"ambiguous corner")
            hits.add(Hit(p,n))
            d=if(unique.size==2 && abs(unique[0].dot(unique[1]))<1e-6) d*(-1.0) else reflected(d,n)
            o=p // exact hit origin; reject t <= epsilon instead of advancing the ray
            if(left<=0) return Trace(points,hits,"range")
        }
        return Trace(points,hits,"reflection limit")
    }
}
