package dev.ricochet.core

import kotlin.math.abs

/** A visible dash locates the line, but may already be in or beyond a thin wall. */
object LaunchResolver {
    fun resolve(scene:Scene, guide:Ray, anchor:V?):Ray? {
        val origin=guide.origin
        val d=guide.direction.unit()
        val scale=scene.width/706.0
        if(anchor!=null){
            val delta=origin-anchor
            val along=delta.dot(d)
            if(along in 0.0..(155*scale) && abs(delta.cross(d))<=95*scale){
                val projected=origin-d*along
                if(inFreeSpace(scene,projected)){
                    // Only move the start if a real entering face separates the actor
                    // from the first dash. Never inflate edges or move across the line.
                    for(edge in scene.edges){
                        val det=d.cross(edge.delta)
                        if(det>=-1e-10)continue
                        val q=edge.a-projected
                        val t=q.cross(edge.delta)/det
                        val u=q.cross(d)/det
                        if(t>1e-5 && t<=along+1e-5 && u in -1e-7..1.0000001)
                            return Ray(projected,d)
                    }
                }
            }
        }
        return guide.takeIf{inFreeSpace(scene,origin)}
    }

    // Grid contours enclose free space, including disconnected regions and islands.
    private fun inFreeSpace(scene:Scene,p:V):Boolean {
        var inside=false
        for(edge in scene.edges){
            val a=edge.a
            val b=edge.b
            if((a.y>p.y)!=(b.y>p.y) && p.x<a.x+(p.y-a.y)*(b.x-a.x)/(b.y-a.y))inside=!inside
        }
        return inside
    }
}
