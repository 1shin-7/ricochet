package dev.ricochet.demo

import android.graphics.*
import android.view.View
import dev.ricochet.core.*
import dev.ricochet.analysis.*
import kotlin.math.*

internal class PathOverlay(context:android.content.Context):View(context){
    var data:RenderData?=null;var options=Options();private val paint=Paint(Paint.ANTI_ALIAS_FLAG)
    override fun onDraw(c:Canvas){super.onDraw(c);if(Session.dashboardVisible)return;val d=data?:return;val scene=d.scene
        // Never stretch a mismatched capture onto the device (app-only or multi-window capture).
        if(abs(width.toFloat()/height-scene.width.toFloat()/scene.height)>.035f)return
        val scale=width.toFloat()/scene.width; c.save();c.scale(scale,scale);c.translate(0f,(height/scale-scene.height)/2)
        fun line(a:V,b:V){c.drawLine(a.x.toFloat(),a.y.toFloat(),b.x.toFloat(),b.y.toFloat(),paint)}
        paint.strokeCap=Paint.Cap.ROUND;paint.style=Paint.Style.STROKE
        if(options.walls){paint.color=Color.rgb(164,123,255);paint.strokeWidth=1.2f;for(e in scene.edges)line(e.a,e.b)}
        val t=d.trace;val style=d.style
        if(t!=null){
            val chunks=style?.segments?:emptyList()
            for(seg in chunks){if(seg.index==0)continue // preserve the original yellow guide
                paint.style=Paint.Style.STROKE;paint.color=seg.ink.outline;paint.strokeWidth=options.width+2.4f;line(seg.a,seg.b)
                paint.color=seg.ink.fill;paint.strokeWidth=options.width;line(seg.a,seg.b)}
            if(options.nodes)for((i,h) in t.hits.withIndex()){
                val ink=style?.nodes?.getOrNull(i)?:Foreground.light
                paint.style=Paint.Style.STROKE;paint.strokeWidth=1.5f;paint.color=ink.outline;c.drawCircle(h.point.x.toFloat(),h.point.y.toFloat(),3.8f,paint)
                paint.strokeWidth=1f;paint.color=ink.fill;c.drawCircle(h.point.x.toFloat(),h.point.y.toFloat(),2.7f,paint)
            }
            val end=t.points.last();val ink=style?.end?:Foreground.light;val radius=max(6.5f,options.width*2.0f)
            paint.style=Paint.Style.FILL;paint.color=ink.outline;c.drawCircle(end.x.toFloat(),end.y.toFloat(),radius+2f,paint)
            paint.color=ink.fill;c.drawCircle(end.x.toFloat(),end.y.toFloat(),radius,paint)
        }
        d.suggestion?.let{advice->
            paint.style=Paint.Style.STROKE
            paint.alpha=255
            advice.strokes(scene){a,b->
                paint.color=Foreground.cyan.outline;paint.strokeWidth=options.width+3f;line(a,b)
                paint.color=Foreground.cyan.fill;paint.strokeWidth=options.width+1f;line(a,b)
            }
        }
        c.restore()
        if(d.sink!==EventSink.NONE){
            val end=System.nanoTime()
            d.sink.accept(Event(d.stamp,Kind.DRAW,durationUs=(end-d.stamp.receivedNs)/1000,emittedNs=end))
        }
    }
}
