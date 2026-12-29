package dev.ricochet.demo.ui

import android.graphics.Bitmap
import androidx.compose.runtime.*
import dev.ricochet.demo.playback.*
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.conflate

internal data class Preview(val index:Int,val bitmap:Bitmap)

/** Preheat only while paused. One cold seek can run at a time; intermediate requests coalesce. */
@Composable
internal fun scrubPreview(source:Any,last:Int,index:Int,dragging:Boolean,playing:Boolean,
                          exact:Boolean,read:PreviewStream):Preview? {
    val cache=remember(source){PreviewCache()}
    var preview by remember(source){mutableStateOf<Preview?>(null)}
    val wanted by rememberUpdatedState(index)
    val stream by rememberUpdatedState(read)
    val idle=exact && !playing && !dragging && last>=0
    LaunchedEffect(cache,idle,last){
        if(idle)try{
            withContext(Dispatchers.Default){cache.warm(last,stream)}
        }catch(e:CancellationException){throw e}
        catch(_:Exception){ /* The foreground reader reports source errors. */ }
    }
    val need=!playing && !exact && last>=0
    LaunchedEffect(cache,need,dragging,last){
        if(!need){preview=null;return@LaunchedEffect}
        snapshotFlow{wanted}.conflate().collect{i->
            if(i !in 0..last)return@collect
            try{
                val bitmap=cache.ready(i) ?: withContext(Dispatchers.Default){
                    cache.load(i) ?: if(!dragging)null else {
                        var frame:Bitmap?=null
                        stream(i,i){n,f->frame=cache.show(n,f)}
                        frame
                    }
                }
                // Keep presenting completed seeks during continuous motion. Once released,
                // only the requested frame may replace the last displayed image.
                if(bitmap!=null && (i==wanted || dragging && cache.ready(wanted)==null))
                    preview=Preview(i,bitmap)
            }catch(e:CancellationException){throw e}
            catch(_:Exception){ /* Full resolution decoding retries upon release. */ }
        }
    }
    if(!need)return null
    return cache.ready(index)?.let{Preview(index,it)} ?: preview
}
