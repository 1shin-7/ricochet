package dev.ricochet.demo.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.ricochet.analysis.Suggestion
import dev.ricochet.analysis.guideMarks
import dev.ricochet.analysis.ReleaseWindow
import dev.ricochet.core.*
import dev.ricochet.demo.Options
import dev.ricochet.session.*

private const val WIDTH=606f
private const val HEIGHT=1108f
private const val X=50f
private const val Y=158f
private val rock=Color(0xff395473)
private val rim=Color(0xff9fb9d0)
private val cyan=Color(0xff54f4dd)
private val shell=Color(0xffffd27d)
private val ink=Color(0xff0a1426)
private val sky=Brush.verticalGradient(listOf(Color(0xff192c48),Color(0xff0f1c30)),0f,HEIGHT)
private fun V.xy()=Offset(x.toFloat()-X,y.toFloat()-Y)

/** Cache the material triangles as one path, independent of time and aim. */
private fun terrain(board:ByteArray)=Path().apply {
    val tile=27.9f
    addRect(Rect(0f,0f,74f-X,HEIGHT))
    addRect(Rect(WIDTH-24f,0f,WIDTH,HEIGHT))
    addRect(Rect(24f,HEIGHT-24f,WIDTH-24f,HEIGHT))
    for(y in 0 until 42)for(x in 0 until 20){
        val bits=board[y*20+x].toInt()
        if(bits==0)continue
        val left=74f+x*tile-X
        val top=70.2f+y*tile-Y
        if(bits==15){
            addRect(Rect(left,top,left+tile,top+tile))
        }else{
            val points=arrayOf(Offset(left,top),Offset(left+tile,top),Offset(left+tile,top+tile),Offset(left,top+tile))
            for(i in points.indices)if(bits and (1 shl i)!=0){
                val next=points[(i+1)%4]
                moveTo(left+tile/2,top+tile/2)
                lineTo(points[i].x,points[i].y)
                lineTo(next.x,next.y)
                close()
            }
        }
    }
}

private fun DrawScope.paintBoard(frame:LabState,path:Path,heading:V,outline:Boolean,mini:Boolean){
    drawRect(sky,size=Size(WIDTH,HEIGHT))
    if(!mini){
        for(i in 1..19)for(j in 1..37){
            drawCircle(Color(0x395f8ab5),1.35f,Offset(24f+i*27.9f,24f+j*27.9f))
        }
    }
    drawPath(path,rock)
    for(e in frame.scene.edges){
        drawLine(if(outline)cyan else rim,e.a.xy(),e.b.xy(),if(outline)3.5f else 2f)
    }
    for(body in listOfNotNull(frame.player,frame.other)){
        val tl=(body.center-body.size*.5).xy()
        val width=body.size.x.toFloat()
        val height=body.size.y.toFloat()
        drawRoundRect(Color(0xffeb8748),tl,Size(width,height),CornerRadius(4f))
        drawLine(shell,tl+Offset(3f,1.5f),tl+Offset(width-3f,1.5f),3f)
        for(i in 1..3)drawCircle(ink.copy(alpha=.5f),3f,tl+Offset(width*i/4,height/2))
    }
    for(t in frame.targets){
        val c=t.center.xy()
        val r=t.radius.toFloat()
        drawCircle(ink,r+4f,c)
        drawCircle(Color(0xffff707e),r,c)
        drawCircle(Color(0xffffe4de),r*.62f,c,style=Stroke(4.5f))
        drawCircle(ink,6f,c)
    }
    val p=frame.origin.xy()
    drawCircle(ink,28f,p)
    drawCircle(cyan,23f,p)
    drawLine(ink,p,(frame.origin+heading*40.0).xy(),15f,StrokeCap.Round)
    drawLine(cyan,p,(frame.origin+heading*40.0).xy(),9f,StrokeCap.Round)
    drawCircle(ink,12f,p)
    drawCircle(Color.White,5f,p)
}

private fun DrawScope.paintPath(trace:Trace,o:Options,alpha:Float){
    val w=(o.width*2f).coerceAtLeast(2.5f)
    for(i in 1 until trace.points.size){
        val a=trace.points[i-1].xy()
        val b=trace.points[i].xy()
        drawLine(ink.copy(alpha=alpha),a,b,w+4f,StrokeCap.Round)
        drawLine(shell.copy(alpha=alpha),a,b,w,StrokeCap.Round)
    }
    if(o.nodes)for(hit in trace.hits){
        drawCircle(ink,8f,hit.point.xy())
        drawCircle(shell,8f,hit.point.xy(),style=Stroke(3f))
    }
    val end=trace.points.last().xy()
    drawCircle(ink,16f,end)
    drawCircle(shell,12f,end)
}

@Composable
internal fun CourseThumbnail(course:Course){
    val frame=remember(course){
        NativeSession(course=course.index).use{it.laboratory(AnalysisConfig(0))}
    }
    val path=remember(course){terrain(frame.cells)}
    Canvas(Modifier.width(42.dp).aspectRatio(WIDTH/HEIGHT).clip(RoundedCornerShape(6.dp))){
        scale(size.width/WIDTH,size.height/HEIGHT,Offset.Zero){
            paintBoard(frame,path,V(1.0,0.0),false,true)
        }
    }
}

@Composable
internal fun CourseCanvas(course:Course,trial:LabState,direction:V,trace:Trace?,advice:Suggestion?,release:ReleaseWindow?,o:Options,
                          onAim:(V)->Unit,onFire:()->Unit){
    val frame=trial
    val path=remember(trial.cells){terrain(trial.cells)}
    val origin by rememberUpdatedState(frame.origin)
    val aim by rememberUpdatedState(onAim)
    val fire by rememberUpdatedState(onFire)
    fun point(p:Offset,w:Int,h:Int){
        val contact=V((p.x*WIDTH/w+X).toDouble(),(p.y*HEIGHT/h+Y).toDouble())
        if((contact-origin).length()>4)aim(contact)
    }
    val enabled=!trial.flying && !trial.complete
    val marks=remember(course,advice,release){guideMarks(trial.scene,advice,release,4f)}
    val gestures=if(!enabled)Modifier else Modifier.pointerInput(course){
        detectTapGestures{point(it,size.width,size.height)}
    }.pointerInput(course){
        detectDragGestures(
            onDragStart={point(it,size.width,size.height)},
            onDragEnd={fire()},
            onDrag={change,_->change.consume();point(change.position,size.width,size.height)}
        )
    }
    Canvas(Modifier.aspectRatio(WIDTH/HEIGHT).clip(RoundedCornerShape(18.dp))
        .semantics{contentDescription=course.localizedName}.then(gestures)){
        scale(size.width/WIDTH,size.height/HEIGHT,Offset.Zero){
            paintBoard(frame,path,direction,o.walls,false)
            trace?.let{paintPath(it,o,if(!trial.flying)o.opacity else o.opacity*.6f)}
            if(enabled)for(s in marks)drawLine(Color(s.ink),s.a.xy(),s.b.xy(),s.width*1.45f,StrokeCap.Round)
            if(trial.flying && o.shots)trial.frozen?.let{shot->
                for(i in 1 until shot.points.size)
                    drawLine(Color(0xffff96dc),shot.points[i-1].xy(),shot.points[i].xy(),o.width*2f)
            }
            val p=trial.projectile
            if(p!=null){
                val trail=trial.trail.takeWhile{it.us<=trial.us}.map{it.point}+p
                for(i in 1 until trail.size)drawLine(Color.White,trail[i-1].xy(),trail[i].xy(),4f)
                drawCircle(shell.copy(alpha=.35f),24f,p.xy())
                drawCircle(Color.White,11f,p.xy())
            }else trial.trail.lastOrNull()?.let{last->
                if(trial.us-last.us in 0..550_000 || trial.complete)
                    drawCircle(if(trial.victim!=null)cyan else Color.White,20f,last.point.xy(),style=Stroke(5f))
            }
        }
    }
}
