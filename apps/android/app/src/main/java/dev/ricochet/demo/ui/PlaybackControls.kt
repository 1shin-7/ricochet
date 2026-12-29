package dev.ricochet.demo.ui

import dev.ricochet.demo.localized

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import dev.ricochet.demo.R

@Composable
internal fun Glyph(id:Int,label:String?) {
    Icon(painterResource(id),label,Modifier.size(24.dp))
}

@Composable
internal fun PlaybackControls(index:Int,last:Int,playing:Boolean,seek:(Int)->Unit,
                              play:(Boolean)->Unit,extra:@Composable RowScope.()->Unit={}) {
    Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.Center,
        verticalAlignment=Alignment.CenterVertically){
        FilledTonalIconButton({seek(index-1)},enabled=index>0){
            Glyph(R.drawable.ic_previous,localized(R.string.previous_frame))
        }
        FilledIconButton({
            if(!playing && index==last)seek(0)
            play(!playing)
        },modifier=Modifier.padding(horizontal=12.dp).size(56.dp)){
            when{
                playing -> Glyph(R.drawable.ic_pause,localized(R.string.pause))
                index==last -> Glyph(R.drawable.ic_replay,localized(R.string.restart))
                else -> Glyph(R.drawable.ic_play,localized(R.string.play))
            }
        }
        FilledTonalIconButton({seek(index+1)},enabled=index<last){
            Glyph(R.drawable.ic_next,localized(R.string.next_frame))
        }
        extra()
    }
}
