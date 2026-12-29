package dev.ricochet.analysis

import dev.ricochet.core.*
import dev.ricochet.framework.SurfaceCommands

/** All geometry, including clipping the arrows, is resolved before the surface callback. */
data class Segment(val a:V,val b:V,val ink:Int,val width:Float)

fun guideMarks(scene:Scene,immediate:Suggestion?,window:ReleaseWindow?,width:Float):List<Segment> {
    if(immediate==null && window==null)return emptyList()
    return buildList {
        val dark=Foreground.cyan.outline
        fun stroke(a:V,b:V,color:Int,w:Float) {
            add(Segment(a,b,dark,w+2f))
            add(Segment(a,b,color,w))
        }
        if(window==null)immediate?.strokes(scene){a,b->stroke(a,b,Foreground.cyan.fill,width+1f)}
        if(window!=null){
            val ink=if(window.ready)0xff66ff8b.toInt() else 0xffffbd47.toInt()
            val corner=window.center-window.size*.5
            val across=V(window.size.x,0.0)
            val down=V(0.0,window.size.y)
            val line=(ink and 0xffffff) or 0xb0000000.toInt()
            for(p in listOf(corner,corner+down))stroke(p,p+across,line,1.8f)
            for(p in listOf(corner,corner+across))stroke(p,p+down,line,1.8f)
            stroke(window.start,window.end,ink,width+3f)
            val ray=window.advice.ray
            val d=ray.direction.unit()
            fun span(at:Double,slope:Double,max:Int)=when{
                slope>1e-9 -> (max-at)/slope
                slope< -1e-9 -> -at/slope
                else -> Double.POSITIVE_INFINITY
            }
            val length=minOf(span(ray.origin.x,d.x,scene.width),span(ray.origin.y,d.y,scene.height))
            if(length.isFinite() && length>0.0){
                val n=kotlin.math.ceil(length/22).toInt().coerceIn(1,512)
                for(i in 0 until n){
                    val a=ray.origin+d*(length*(i+.34)/n)
                    val b=ray.origin+d*(length*(i+1)/n)
                    stroke(a,b,ink,width+1.5f)
                }
            }
        }
    }
}

data class TrajectoryPlan(val scene:Scene,val path:Trace?,val style:PathStyle?,
    val width:Float,val walls:Boolean,val nodes:Boolean,val guides:List<Segment>,val shot:Trace?=null)

object TrajectoryRenderer {
    fun render(plan:TrajectoryPlan,surface:SurfaceCommands)=with(plan){
        fun line(a:V,b:V,ink:Int,w:Float)=surface.line(a.x,a.y,b.x,b.y,ink,w)
        if(walls)for(e in scene.edges)line(e.a,e.b,0xffa47bff.toInt(),1.2f)
        if(path!=null){
            for(seg in style?.segments.orEmpty()){
                if(seg.index==0)continue
                line(seg.a,seg.b,seg.ink.outline,width+2.4f)
                line(seg.a,seg.b,seg.ink.fill,width)
            }
            if(nodes)for((i,h) in path.hits.withIndex()){
                val color=style?.nodes?.getOrNull(i) ?: Foreground.light
                surface.circle(h.point.x,h.point.y,3.8f,color.outline,1.5f)
                surface.circle(h.point.x,h.point.y,2.7f,color.fill,1f)
            }
            val end=path.points.last()
            val color=style?.end ?: Foreground.light
            val r=maxOf(6.5f,width*2)
            surface.circle(end.x,end.y,r+2,color.outline)
            surface.circle(end.x,end.y,r,color.fill)
        }
        shot?.let { frozen->
            for(i in 1 until frozen.points.size){
                val a=frozen.points[i-1]; val b=frozen.points[i]
                line(a,b,0xff14222c.toInt(),width+2f)
                line(a,b,0xffff96dc.toInt(),width)
            }
            val p=frozen.points.last()
            surface.circle(p.x,p.y,5f,0xffff96dc.toInt())
        }
        for(s in guides)line(s.a,s.b,s.ink,s.width)
    }
}
