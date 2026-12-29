package dev.ricochet.analysis

import dev.ricochet.core.*
import kotlin.math.*

fun Suggestion.strokes(scene:Scene,draw:(V,V)->Unit){
        val d=ray.direction
        val n=V(-d.y,d.x)
        val length=minOf(scene.width*.17,(target-ray.origin).length())
        val head=min(scene.width*.018,length*.27)
        val tip=ray.origin+d*length
        for(i in 0..3)draw(ray.origin+d*(length*(.10+i*.22)),ray.origin+d*(length*(.23+i*.22)))
        draw(tip,tip-d*head+n*(head*.66))
        draw(tip,tip-d*head-n*(head*.66))
    }
