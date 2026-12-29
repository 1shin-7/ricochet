@file:OptIn(ExperimentalMaterial3ExpressiveApi::class)
package dev.ricochet.demo.ui

import dev.ricochet.demo.localized
import dev.ricochet.demo.R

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
import dev.ricochet.session.NativeSession
import dev.ricochet.demo.Options
import dev.ricochet.demo.playback.ClipReader
import dev.ricochet.demo.playback.PreviewCache
import dev.ricochet.dump.VideoSample
import kotlinx.coroutines.*
import kotlin.math.roundToInt

private data class ClipFrame(val image:Bitmap,val prediction:Prediction?,val index:Int)

@Composable
internal fun ClipScreen(uri:Uri,o:Options){
    val context=LocalContext.current
    val reader=remember(uri){ClipReader(context,uri)}
    var samples by remember(reader){mutableStateOf(emptyList<VideoSample>())}
    var playing by remember{mutableStateOf(false)}
    var position by rememberSaveable(uri){mutableIntStateOf(0)}
    var picture by remember(reader){mutableStateOf<ClipFrame?>(null)}
    var error by remember{mutableStateOf<String?>(null)}
    LaunchedEffect(reader){
        try {
            samples=withContext(Dispatchers.IO){reader.index()}
            position=position.coerceIn(samples.indices)
        }catch(e:CancellationException){throw e}
        catch(_:Exception){error=localized(R.string.could_not_read_video)}
    }
    var dragging by remember(reader){mutableStateOf(false)}
    val preview=scrubPreview(reader,samples.lastIndex,position,dragging,playing,picture?.index==position){from,to,emit->
        ClipReader(context,uri,PreviewCache.SHORT_EDGE).stream(samples,from,to,{true},emit)
    }
    LaunchedEffect(reader,samples,playing,dragging,if(playing || dragging)-1 else position,o){
        if(samples.isEmpty() || dragging)return@LaunchedEffect
        val running=playing
        val start=position
        val origin=samples[start].stamp.us
        var first=start
        while(first>0 && samples[first-1].stamp.us>=origin-500_000L)first--
        error=null
        try {
            withContext(Dispatchers.Default){
                NativeSession().use { engine->
                var previous=-100_000L
                var base=0L
                reader.stream(samples,first,if(running)samples.lastIndex else start,
                    {i->i==start || i==samples.lastIndex || samples[i].stamp.us-previous>=30_000L}){i,f->
                    val at=samples[i].stamp
                    previous=at.us
                    val result=engine.analyze(f,at,o.reflections,o.adaptive,
                        o.activePolicy,o.priority,o.positions)
                    if(i>=start){
                        val bitmap=Bitmap.createBitmap(f.pixels,f.width,f.height,Bitmap.Config.ARGB_8888)
                        if(base==0L)base=System.nanoTime()
                        val wait=(at.us-origin-(System.nanoTime()-base)/1000)/1000
                        if(wait>0)delay(wait)
                        withContext(Dispatchers.Main){
                            if(!dragging && playing==running && (running || position==start)){
                                picture=ClipFrame(bitmap,result,i)
                                position=i
                            }
                        }
                    }
                }
                }
            }
            if(running)playing=false
        }catch(e:CancellationException){throw e}
        catch(_:Exception){error=localized(R.string.video_decoding_failed);playing=false}
    }
    Sheet {
        error?.let{Text(it,color=MaterialTheme.colorScheme.error)}
        if(samples.isNotEmpty()){
            val i=position.coerceIn(samples.indices)
            if(samples.size>1){
                val displayed=preview?.index ?: picture?.index
                RangeSetting(clock(samples[i].stamp.us),localized(R.string.frame_progress, displayed?.plus(1) ?: "—", samples.size),
                    i.toFloat(),0f..samples.lastIndex.toFloat(),finish={dragging=false}){
                    playing=false
                    dragging=true
                    position=it.roundToInt().coerceIn(samples.indices)
                }
            }
            PlaybackControls(i,samples.lastIndex,playing,{
                playing=false
                dragging=false
                position=it
            },{playing=it})
        }
        val p=picture
        if(p==null || p.index!=position){
            Box(Modifier.fillMaxWidth().height(420.dp),contentAlignment=Alignment.Center){
                (preview?.bitmap ?: p?.image)?.let{FrameImage(it,null,null,null,o)}
            }
        }else if(playing){
            val pred=p.prediction
            FrameImage(p.image,pred?.let{it.decision.renderScene(it.scene)},pred?.decision?.trace,
                pred?.style,o,suggestion=pred?.decision?.suggestion,release=pred?.decision?.release,shot=pred?.shot)
        }else key(p.index){InteractiveFrame(p.image,o,p.prediction)}
    }
}
