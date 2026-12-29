package dev.ricochet.demo.ui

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
            Glyph(R.drawable.ic_previous,"上一帧")
        }
        FilledIconButton({
            if(!playing && index==last)seek(0)
            play(!playing)
        },modifier=Modifier.padding(horizontal=12.dp).size(56.dp)){
            when{
                playing -> Glyph(R.drawable.ic_pause,"暂停")
                index==last -> Glyph(R.drawable.ic_replay,"重播")
                else -> Glyph(R.drawable.ic_play,"播放")
            }
        }
        FilledTonalIconButton({seek(index+1)},enabled=index<last){
            Glyph(R.drawable.ic_next,"下一帧")
        }
        extra()
    }
}
