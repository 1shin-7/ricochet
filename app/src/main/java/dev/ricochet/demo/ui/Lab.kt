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
import android.media.MediaMetadataRetriever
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
        Text("内置关卡",style=MaterialTheme.typography.titleLarge)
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
    var position by rememberSaveable{mutableLongStateOf(0)}
    var duration by remember{mutableLongStateOf(0)}
    var error by remember{mutableStateOf(false)}
    val bitmap by produceState<Bitmap?>(null,uri,position) {
        try {
            delay(65)
            value=withContext(Dispatchers.IO) {
                val source=if(context.contentResolver.getType(uri)?.startsWith("video/")==true) {
                    val reader=MediaMetadataRetriever()
                    try {
                        reader.setDataSource(context,uri)
                        duration=(reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: 0)*1000
                        reader.getFrameAtTime(position,MediaMetadataRetriever.OPTION_CLOSEST)
                    }finally{reader.release()}
                }else context.contentResolver.openInputStream(uri)?.use{BitmapFactory.decodeStream(it)}
                requireNotNull(source).scaled()
            }
            error=false
        }catch(e:CancellationException){throw e}
        catch(_:Exception){error=true}
    }
    Sheet {
        if(duration>0)RangeSetting("视频位置",clock(position),position.toFloat(),0f..duration.toFloat()){position=it.toLong()}
        if(error)Text("无法读取媒体",color=MaterialTheme.colorScheme.error)
        else bitmap?.let{InteractiveFrame(it,o)} ?: CircularProgressIndicator()
    }
}

fun Bitmap.scaled():Bitmap {
    val f=min(1.0,706.0/min(width,height))
    return Bitmap.createScaledBitmap(this,(width*f).roundToInt(),(height*f).roundToInt(),true)
}

private data class Sample(val frame:Frame,val scene:Scene,val ray:Ray?)
@Composable
private fun InteractiveFrame(bitmap:Bitmap,o:Options){
    val sample by produceState<Sample?>(null,bitmap) {
        value=null
        value=withContext(Dispatchers.Default){
            val f=bitmap.frame()
            val scene=GridScene.build(f)
            val evidence=AimEvidence()
            val guide=Vision.aim(f,evidence)
            val ray=if(scene!=null && guide!=null)LaunchResolver.resolve(scene,guide,evidence.anchor) else guide
            Sample(f,scene ?: Vision.scene(f),ray)
        }
    }
    val s=sample ?: return
    val origin=s.ray?.origin ?: V(s.frame.width*.5,s.frame.height*.32)
    val initial=s.ray?.direction?.let{atan2(it.y,it.x).toFloat()} ?: 0f
    var angle by rememberSaveable(initial){mutableFloatStateOf(initial)}
    val trace=remember(s,angle,o.reflections){
        Ricochet.trace(s.scene,Ray(origin,V(cos(angle.toDouble()),sin(angle.toDouble()))),o.reflections)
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
    FrameImage(bitmap,s.scene,trace,style,o,drag)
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
               modifier:Modifier=Modifier,showVideo:Boolean=true) {
    Box(Modifier.fillMaxWidth(),contentAlignment=Alignment.Center){
        Box(Modifier.heightIn(max=420.dp).aspectRatio(bitmap.width.toFloat()/bitmap.height).then(modifier)){
            if(showVideo)Image(bitmap.asImageBitmap(),"关卡画面",Modifier.matchParentSize())
            else Box(Modifier.matchParentSize().background(MaterialTheme.colorScheme.surfaceContainer))
            if(scene!=null)PathLayer(scene,trace,style,o,Modifier.matchParentSize())
        }
    }
}

@Composable
fun PathLayer(scene:Scene?,trace:Trace?,style:PathStyle?,o:Options,modifier:Modifier){
    val outline=MaterialTheme.colorScheme.tertiary
    Canvas(modifier){
        if(scene==null)return@Canvas
        fun at(p:V)=Offset((p.x*size.width/scene.width).toFloat(),(p.y*size.height/scene.height).toFloat())
        if(o.walls)for(e in scene.edges)drawLine(outline,at(e.a),at(e.b),1.dp.toPx())
        if(trace==null || style==null)return@Canvas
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
}
