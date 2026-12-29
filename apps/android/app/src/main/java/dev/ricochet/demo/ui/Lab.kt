@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)

package dev.ricochet.demo.ui

import dev.ricochet.demo.R
import dev.ricochet.session.*

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import dev.ricochet.demo.*
import kotlin.math.*
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import dev.ricochet.core.*
import dev.ricochet.analysis.*
import kotlinx.coroutines.*

@Composable
fun Lab(open:(Route)->Unit) {
    val context=LocalContext.current
    val importer=rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()){uri->
        if(uri!=null){
            runCatching{context.contentResolver.takePersistableUriPermission(uri,Intent.FLAG_GRANT_READ_URI_PERMISSION)}
            open(Route(Page.Import,uri.toString()))
        }
    }
    Sheet {
        val sections=Courses.all.partition{it.periodUs>0}
        for((title,levels) in listOf(localized(R.string.moving_levels) to sections.first,localized(R.string.static_levels) to sections.second)){
            Text(title,style=MaterialTheme.typography.titleLarge)
            Column(verticalArrangement=Arrangement.spacedBy(ListItemDefaults.SegmentedGap)){
                levels.forEachIndexed{index,course->
                    SegmentedListItem(
                        onClick={open(Route(Page.Sample,course.key))},
                        shapes=fixedShapes(index,levels.size),colors=groupColors(),
                        leadingContent={CourseThumbnail(course)},
                        trailingContent={Glyph(R.drawable.ic_play,null)}
                    ){Text(course.localizedName)}
                }
            }
        }
        FilledTonalButton({importer.launch(arrayOf("image/*","video/*"))},Modifier.fillMaxWidth()){
            Glyph(R.drawable.ic_import_file,null)
            Spacer(Modifier.width(8.dp))
            Text(localized(R.string.import_image_or_video))
        }
    }
}

@Composable
fun Imported(uri:Uri,o:Options){
    val context=LocalContext.current
    if(remember(uri){context.contentResolver.getType(uri)?.startsWith("video/")==true}){
        ClipScreen(uri,o)
        return
    }
    var error by remember{mutableStateOf(false)}
    val bitmap by produceState<Bitmap?>(null,uri) {
        try {
            delay(65)
            value=withContext(Dispatchers.IO) {
                val source=context.contentResolver.openInputStream(uri)?.use{BitmapFactory.decodeStream(it)}
                requireNotNull(source).scaled()
            }
            error=false
        }catch(e:CancellationException){throw e}
        catch(_:Exception){error=true}
    }
    Sheet {
        if(error)Text(localized(R.string.could_not_read_media),color=MaterialTheme.colorScheme.error)
        else bitmap?.let{InteractiveFrame(it,o)} ?: CircularProgressIndicator()
    }
}

fun Bitmap.scaled():Bitmap {
    val f=min(1.0,EventRicochet.analysisShortSide.toDouble()/min(width,height))
    return Bitmap.createScaledBitmap(this,(width*f).roundToInt(),(height*f).roundToInt(),true)
}

private data class Sample(val frame:Frame,val scene:Scene,val d:Decision,val origin:V){
    val ray get()=d.aim
    val suggestion get()=d.suggestion
}
@Composable
internal fun InteractiveFrame(bitmap:Bitmap,o:Options,prediction:Prediction?=null){
    val sample by produceState<Sample?>(null,bitmap,o,prediction){
        value=withContext(Dispatchers.Default){
            val f=bitmap.frame()
            val p=prediction ?: NativeSession().use{engine->
                val config=AnalysisConfig(o.reflections,o.adaptive,o.activePolicy,o.priority,o.positions)
                var result:Prediction?=null
                for(i in 1L..4){
                    result=engine.process(f,Stamp(i,i*33_333),config)
                    if(result!=null)break
                }
                result
            } ?: return@withContext null
            val d=p.decision
            val origin=d.anchor ?: d.aim?.origin ?: d.platform?.let{it.center-V(0.0,it.size.y*2.65)}
                ?: V(f.width*.5,f.height*.32)
            Sample(f,p.scene,d,origin)
        }
    }
    val s=sample ?: return FrameImage(bitmap,null,null,null,o)
    val origin=s.origin
    val initial=s.ray?.direction?.let{atan2(it.y,it.x).toFloat()} ?: 0f
    var angle by rememberSaveable(initial){mutableFloatStateOf(initial)}
    val trace=remember(s,angle,o.reflections){
        NativeTrace.solve(s.scene,s.d.platform,s.d.companionBody,s.d.targets,Ray(origin,V(cos(angle.toDouble()),sin(angle.toDouble()))),o.reflections)
    }
    val style=remember(trace,o.adaptive){Foreground.style(s.frame,trace,o.adaptive)}
    val drag=Modifier.pointerInput(s){
        detectTapGestures{p->angle=atan2(p.y/size.height*s.frame.height-origin.y,p.x/size.width*s.frame.width-origin.x).toFloat()}
    }.pointerInput(s){
        detectDragGestures{change,_->
            change.consume()
            angle=atan2(change.position.y/size.height*s.frame.height-origin.y,change.position.x/size.width*s.frame.width-origin.x).toFloat()
        }
    }
    FrameImage(bitmap,s.d.renderScene(s.scene),trace,style,o,drag,suggestion=s.suggestion,release=s.d.release,shot=s.d.shot)
    s.suggestion?.let{advice->
        val a=atan2(advice.ray.direction.y,advice.ray.direction.x)
        FilledTonalButton({angle=a.toFloat()}){
            Glyph(R.drawable.ic_aim,localized(R.string.use_suggested_aim))
            Spacer(Modifier.width(8.dp))
            Text(localized(R.string.aim_bounces, Math.toDegrees(a),advice.bounces))
        }
    }
    RangeSetting(localized(R.string.angle),"${Math.toDegrees(angle.toDouble()).roundToInt()}°",angle,-PI.toFloat()..PI.toFloat()){angle=it}
    Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceBetween){
        val end=trace.points.last()
        Stat("${end.x.roundToInt()}, ${end.y.roundToInt()}",localized(R.string.impact))
        Stat(trace.hits.size.toString(),localized(R.string.bounce))
        IconButton({angle=initial}){Glyph(R.drawable.ic_reset,localized(R.string.reset_aim))}
    }
}

@Composable
fun FrameImage(bitmap:Bitmap,scene:Scene?,trace:Trace?,style:PathStyle?,o:Options,
               modifier:Modifier=Modifier,showVideo:Boolean=true,suggestion:Suggestion?=null,release:ReleaseWindow?=null,shot:Trace?=null) {
    Box(Modifier.fillMaxWidth().height(420.dp),contentAlignment=Alignment.Center){
        Box(Modifier.heightIn(max=420.dp).aspectRatio(bitmap.width.toFloat()/bitmap.height).then(modifier)){
            if(showVideo)Image(bitmap.asImageBitmap(),localized(R.string.level_view),Modifier.matchParentSize())
            else Box(Modifier.matchParentSize().background(MaterialTheme.colorScheme.surfaceContainer))
            if(scene!=null)PathLayer(scene,trace,style,o,Modifier.matchParentSize(),suggestion,release,shot)
        }
    }
}

@Composable
fun PathLayer(scene:Scene?,trace:Trace?,style:PathStyle?,o:Options,modifier:Modifier,suggestion:Suggestion?=null,release:ReleaseWindow?=null,shot:Trace?=null){
    val outline=MaterialTheme.colorScheme.tertiary
    val guides=remember(scene,suggestion,release,o.width){
        if(scene==null)emptyList() else guideMarks(scene,suggestion,release,o.width)
    }
    Canvas(modifier){
        if(scene==null)return@Canvas
        fun at(p:V)=Offset((p.x*size.width/scene.width).toFloat(),(p.y*size.height/scene.height).toFloat())
        if(o.walls)for(e in scene.edges)drawLine(outline,at(e.a),at(e.b),1.dp.toPx())
        if(trace!=null && style!=null && !(shot!=null && o.hideWhenFiring)){
        for(seg in style.segments){
            drawLine(Color(seg.ink.outline).copy(alpha=o.opacity),at(seg.a),at(seg.b),(o.width+2.4f).dp.toPx(),StrokeCap.Round)
            drawLine(Color(seg.ink.fill).copy(alpha=o.opacity),at(seg.a),at(seg.b),o.width.dp.toPx(),StrokeCap.Round)
        }
        if(o.nodes)trace.hits.forEachIndexed{i,h->
            drawCircle(Color(style.nodes[i].outline),3.8.dp.toPx(),at(h.point),style=Stroke(1.5.dp.toPx()))
            drawCircle(Color(style.nodes[i].fill),2.7.dp.toPx(),at(h.point),style=Stroke(1.dp.toPx()))
        }
        drawCircle(Color(style.end.outline),7.dp.toPx(),at(trace.points.last()))
        drawCircle(Color(style.end.fill),5.dp.toPx(),at(trace.points.last()))
        }
        if(o.shots && shot!=null){
            for(i in 1 until shot.points.size){
                val a=at(shot.points[i-1]);val b=at(shot.points[i])
                drawLine(Color(0xff14222c),a,b,(o.width+2f).dp.toPx(),StrokeCap.Round)
                drawLine(Color(0xffff96dc),a,b,o.width.dp.toPx(),StrokeCap.Round)
            }
            drawCircle(Color(0xffff96dc),5.dp.toPx(),at(shot.points.last()))
        }
        for(s in guides)drawLine(Color(s.ink),at(s.a),at(s.b),s.width.dp.toPx(),StrokeCap.Round)
    }
}
