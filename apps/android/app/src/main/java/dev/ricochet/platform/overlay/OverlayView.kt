package dev.ricochet.platform.overlay

import android.content.Context
import android.graphics.*
import android.view.View
import dev.ricochet.framework.SurfaceCommands
import kotlin.math.abs

interface SurfaceLayer {
    val sourceWidth:Int
    val sourceHeight:Int
    fun draw(surface:SurfaceCommands)
}

class OverlayView(context:Context,private val hidden:()->Boolean):View(context),SurfaceCommands {
    constructor(context:Context):this(context,{false})
    var data:SurfaceLayer?=null
    private val paint=Paint(Paint.ANTI_ALIAS_FLAG).apply{strokeCap=Paint.Cap.ROUND}
    private var target:Canvas?=null

    override fun line(x:Double,y:Double,toX:Double,toY:Double,color:Int,width:Float) {
        paint.style=Paint.Style.STROKE
        paint.color=color
        paint.strokeWidth=width
        target?.drawLine(x.toFloat(),y.toFloat(),toX.toFloat(),toY.toFloat(),paint)
    }
    override fun circle(x:Double,y:Double,radius:Float,color:Int,stroke:Float) {
        paint.style=if(stroke==0f)Paint.Style.FILL else Paint.Style.STROKE
        paint.color=color
        paint.strokeWidth=stroke
        target?.drawCircle(x.toFloat(),y.toFloat(),radius,paint)
    }
    override fun onDraw(canvas:Canvas){
        super.onDraw(canvas)
        val layer=data ?: return
        if(hidden() || height<=0 || width<=0)return
        if(abs(width.toFloat()/height-layer.sourceWidth.toFloat()/layer.sourceHeight)>.035f)return
        val scale=width.toFloat()/layer.sourceWidth
        val save=canvas.save()
        try {
            canvas.scale(scale,scale)
            canvas.translate(0f,(height/scale-layer.sourceHeight)/2)
            target=canvas
            layer.draw(this)
        }finally{
            target=null
            canvas.restoreToCount(save)
        }
    }
}
