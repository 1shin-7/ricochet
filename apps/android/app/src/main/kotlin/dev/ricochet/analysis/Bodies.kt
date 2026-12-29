package dev.ricochet.analysis

import dev.ricochet.core.*

data class Platform(
    val id: Long, val center: V, val size: V, val velocity: Double,
    val confidence: Double, val low: Double?, val high: Double?, val periodMs: Long?,
    val reversed: Boolean, val vy:Double=0.0,
    val lowY:Double?=null, val highY:Double?=null, val periodY:Long?=null
) {
    fun edges(): List<Edge> {
        val a=center-size*.5
        val b=center+size*.5
        val points=listOf(a,V(b.x,a.y),b,V(a.x,b.y))
        return points.indices.map { Edge(points[it],points[(it+1)%4]) }
    }
}

data class Target(val center:V,val radius:Double,val velocity:V=V(0.0,0.0))
