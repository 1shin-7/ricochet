@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)

package dev.ricochet.demo.ui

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
        Button({importer.launch(arrayOf("image/*","video/*"))},Modifier.fillMaxWidth()){Text("导入截图或视频")}
        Text("实录关卡",style=MaterialTheme.typography.titleLarge)
        Column(verticalArrangement=Arrangement.spacedBy(ListItemDefaults.SegmentedGap)){
            clips.forEachIndexed{index,clip->
                SegmentedListItem(onClick={open(Route(Page.Clip,clip.file))},
                    shapes=fixedShapes(index,clips.size),colors=groupColors(),
                    trailingContent={Text(clip.length)}){
                    Text(clip.title)
                }
            }
        }
        Text("静态关卡",style=MaterialTheme.typography.titleLarge)
        Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.spacedBy(12.dp)){
            for(i in 1..3)ElevatedCard({open(Route(Page.Sample,i.toString()))},Modifier.weight(1f)){
                val bitmap by produceState<Bitmap?>(null,i){
                    value=withContext(Dispatchers.IO){
                        context.assets.open("level$i.jpg").use{BitmapFactory.decodeStream(it,null,BitmapFactory.Options().apply{inSampleSize=2})}
                    }
                }
                bitmap?.let{ Image(it.asImageBitmap(),"关卡 $i",Modifier.fillMaxWidth().aspectRatio(it.width.toFloat()/it.height)) }
                Text("关卡 $i",Modifier.padding(12.dp))
            }
        }
    }
}

@Composable
fun SampleScreen(initial:Int,o:Options){
    var level by rememberSaveable{mutableIntStateOf(initial)}
    val context=LocalContext.current
    val bitmap by produceState<Bitmap?>(null,level) {
        value=withContext(Dispatchers.IO){context.assets.open("level$level.jpg").use{BitmapFactory.decodeStream(it)}}
    }
    Sheet {
        Segments(listOf("关卡 1","关卡 2","关卡 3"),level-1){level=it+1}
        bitmap?.let{InteractiveFrame(it,o)}
    }
}

@Composable
fun Imported(uri:Uri,o:Options){
    val context=LocalContext.current
    if(remember(uri){context.contentResolver.getType(uri)?.startsWith("video/")==true}){
        ClipScreen(null,uri,o)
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
        if(error)Text("无法读取媒体",color=MaterialTheme.colorScheme.error)
        else bitmap?.let{InteractiveFrame(it,o)} ?: CircularProgressIndicator()
    }
}

fun Bitmap.scaled():Bitmap {
    val f=min(1.0,706.0/min(width,height))
    return Bitmap.createScaledBitmap(this,(width*f).roundToInt(),(height*f).roundToInt(),true)
}

private data class Sample(val frame:Frame,val scene:Scene,val ray:Ray?,val origin:V,
                          val flight:Flight,val suggestion:Suggestion?)
@Composable
internal fun InteractiveFrame(bitmap:Bitmap,o:Options,prediction:Prediction?=null){
    val sample by produceState<Sample?>(null,bitmap,o,prediction) {
        value=null
        value=withContext(Dispatchers.Default){
            val f=bitmap.frame()
            val decision=prediction?.decision
            val scene=prediction?.scene ?: GridScene.build(f) ?: Vision.scene(f)
            val evidence=AimEvidence()
            val guide=decision?.aim ?: Vision.aim(f,evidence)
            val player=decision?.platform
            val other=decision?.companionBody
            val anchor=decision?.anchor ?: evidence.anchor ?: player?.let{V(it.center.x,it.top-it.size.y*2.4)}
                ?: playerCenter(f)
            val origin=if(guide!=null && anchor!=null)aimPivot(guide,anchor)
                else anchor ?: guide?.origin ?: V(f.width*.5,f.height*.32)
            val targets=decision?.targets ?: StandingEnemies.find(f)
            val suggestion=if(anchor==null || !o.advice)null else
                WindowAdvisor.suggest(AimRequest(scene,origin,player,other,targets,o.reflections,o.policy))
            Sample(f,decision?.renderScene(scene) ?: scene,guide,origin,Flight(scene,player,other,targets),suggestion)
        }
    }
    val s=sample ?: return FrameImage(bitmap,null,null,null,o)
    val origin=s.origin
    val initial=s.ray?.direction?.let{atan2(it.y,it.x).toFloat()} ?: 0f
    var angle by rememberSaveable(initial){mutableFloatStateOf(initial)}
    val trace=remember(s,angle,o.reflections){
        s.flight.solve(Ray(origin,V(cos(angle.toDouble()),sin(angle.toDouble()))),o.reflections)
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
    FrameImage(bitmap,s.scene,trace,style,o,drag,suggestion=s.suggestion)
    s.suggestion?.let{advice->
        val a=atan2(advice.ray.direction.y,advice.ray.direction.x)
        TextButton({angle=a.toFloat()}){Text("采用建议方向 %.1f°".format(Math.toDegrees(a)))}
    }
    RangeSetting("方向","${Math.toDegrees(angle.toDouble()).roundToInt()}°",angle,-PI.toFloat()..PI.toFloat()){angle=it}
    Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceBetween){
        val end=trace.points.last()
        Stat("${end.x.roundToInt()}, ${end.y.roundToInt()}","落点")
        Stat(trace.hits.size.toString(),"反射")
        TextButton({angle=initial}){Text("重置方向")}
    }
}

@Composable
fun FrameImage(bitmap:Bitmap,scene:Scene?,trace:Trace?,style:PathStyle?,o:Options,
               modifier:Modifier=Modifier,showVideo:Boolean=true,suggestion:Suggestion?=null) {
    Box(Modifier.fillMaxWidth(),contentAlignment=Alignment.Center){
        Box(Modifier.heightIn(max=420.dp).aspectRatio(bitmap.width.toFloat()/bitmap.height).then(modifier)){
            if(showVideo)Image(bitmap.asImageBitmap(),"关卡画面",Modifier.matchParentSize())
            else Box(Modifier.matchParentSize().background(MaterialTheme.colorScheme.surfaceContainer))
            if(scene!=null)PathLayer(scene,trace,style,o,Modifier.matchParentSize(),suggestion)
        }
    }
}

@Composable
fun PathLayer(scene:Scene?,trace:Trace?,style:PathStyle?,o:Options,modifier:Modifier,suggestion:Suggestion?=null){
    val outline=MaterialTheme.colorScheme.tertiary
    Canvas(modifier){
        if(scene==null)return@Canvas
        fun at(p:V)=Offset((p.x*size.width/scene.width).toFloat(),(p.y*size.height/scene.height).toFloat())
        if(o.walls)for(e in scene.edges)drawLine(outline,at(e.a),at(e.b),1.dp.toPx())
        if(trace!=null && style!=null){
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
        suggestion?.strokes(scene){a,b->
            drawLine(Color(Foreground.cyan.outline),at(a),at(b),3.5.dp.toPx(),StrokeCap.Round)
            drawLine(Color(Foreground.cyan.fill),at(a),at(b),2.dp.toPx(),StrokeCap.Round)
        }
    }
}
