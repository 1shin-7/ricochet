@file:OptIn(ExperimentalMaterial3ExpressiveApi::class)
package dev.ricochet.demo.ui

import android.graphics.Bitmap
import android.net.Uri
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import dev.ricochet.analysis.*
import dev.ricochet.demo.Options
import dev.ricochet.demo.playback.ClipReader
import dev.ricochet.dump.VideoSample
import kotlinx.coroutines.*
import kotlin.math.roundToInt

internal data class Clip(val file:String,val title:String,val length:String)
internal val clips=listOf(
    Clip("shuttle.mp4","水平往返浮台","10.8 s"),
    Clip("duo.mp4","双浮台转向","3.4 s"),
    Clip("slopes.mp4","多层斜面","6.0 s"),
    Clip("shelf.mp4","平台遮挡","5.9 s")
)
private data class ClipFrame(val image:Bitmap,val prediction:Prediction?,val index:Int)

@Composable
internal fun ClipScreen(clip:Clip?,uri:Uri?,o:Options){
    val context=LocalContext.current
    val reader=remember(clip,uri){ClipReader(context,clip?.file,uri)}
    var samples by remember(reader){mutableStateOf(emptyList<VideoSample>())}
    var playing by remember{mutableStateOf(false)}
    var position by rememberSaveable(clip,uri){mutableIntStateOf(0)}
    var picture by remember(reader){mutableStateOf<ClipFrame?>(null)}
    var error by remember{mutableStateOf<String?>(null)}
    LaunchedEffect(reader){
        try {
            samples=withContext(Dispatchers.IO){reader.index()}
            position=position.coerceIn(samples.indices)
        }catch(e:CancellationException){throw e}
        catch(_:Exception){error="无法读取视频"}
    }
    LaunchedEffect(reader,samples,playing,if(playing)-1 else position,o){
        if(samples.isEmpty())return@LaunchedEffect
        val running=playing
        val start=position
        val origin=samples[start].stamp.us
        var first=start
        while(first>0 && samples[first-1].stamp.us>=origin-500_000L)first--
        error=null
        try {
            if(!running)delay(45)
            withContext(Dispatchers.Default){
                val engine=FrameAnalyzer()
                var previous=-100_000L
                var base=0L
                reader.stream(samples,first,if(running)samples.lastIndex else start,
                    {i->i==start || i==samples.lastIndex || samples[i].stamp.us-previous>=30_000L}){i,f->
                    val at=samples[i].stamp
                    previous=at.us
                    val result=engine.analyze(f,at,o.reflections,o.adaptive,
                        if(running && i>=start)o.activePolicy else null)
                    if(i>=start){
                        val bitmap=Bitmap.createBitmap(f.pixels,f.width,f.height,Bitmap.Config.ARGB_8888)
                        if(base==0L)base=System.nanoTime()
                        val wait=(at.us-origin-(System.nanoTime()-base)/1000)/1000
                        if(wait>0)delay(wait)
                        withContext(Dispatchers.Main){
                            picture=ClipFrame(bitmap,result,i)
                            position=i
                        }
                    }
                }
            }
            if(running)playing=false
        }catch(e:CancellationException){throw e}
        catch(_:Exception){error="视频解码失败";playing=false}
    }
    Sheet {
        clip?.let{Text(it.title,style=MaterialTheme.typography.titleLarge)}
        error?.let{Text(it,color=MaterialTheme.colorScheme.error)}
        if(samples.isNotEmpty()){
            val i=position.coerceIn(samples.indices)
            if(samples.size>1){
                RangeSetting(clock(samples[i].stamp.us),"第 ${i+1} / ${samples.size} 帧",
                    i.toFloat(),0f..samples.lastIndex.toFloat()){playing=false;position=it.roundToInt()}
            }
            Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceBetween){
                TextButton({playing=false;position=i-1},enabled=i>0){Text("上一帧")}
                FilledTonalButton({
                    if(!playing && i==samples.lastIndex)position=0
                    playing=!playing
                }){Text(if(playing)"暂停" else if(i==samples.lastIndex)"重播" else "播放")}
                TextButton({playing=false;position=i+1},enabled=i<samples.lastIndex){Text("下一帧")}
            }
        }
        val p=picture
        if(p==null || p.index!=position){
            if(error==null)Box(Modifier.fillMaxWidth().height(420.dp),contentAlignment=Alignment.Center){
                CircularProgressIndicator()
            }
        }else if(playing){
            val pred=p.prediction
            FrameImage(p.image,pred?.let{it.decision.renderScene(it.scene)},pred?.decision?.trace,
                pred?.style,o,suggestion=pred?.decision?.suggestion)
        }else key(p.index){InteractiveFrame(p.image,o,p.prediction)}
    }
}
