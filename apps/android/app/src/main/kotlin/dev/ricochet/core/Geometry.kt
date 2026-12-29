package dev.ricochet.core

import kotlin.math.*

data class V(val x: Double, val y: Double) {
    operator fun plus(v: V) = V(x+v.x,y+v.y)
    operator fun minus(v: V) = V(x-v.x,y-v.y)
    operator fun times(s: Double) = V(x*s,y*s)
    fun cross(v: V) = x*v.y-y*v.x
    fun length() = hypot(x,y)
    fun unit() = if(length()>1e-10) this*(1/length()) else V(0.0,0.0)
}
data class Edge(val a: V,val b: V)
data class Ray(val origin: V,val direction: V)
data class Hit(val point: V,val normal: V)
data class Trace(val points: List<V>,val hits: List<Hit>,val termination: String)
data class Calibration(val anchor:V,val pitch:Double)
data class Scene(val width: Int,val height: Int,val edges: List<Edge>,val calibration:Calibration?=null)
