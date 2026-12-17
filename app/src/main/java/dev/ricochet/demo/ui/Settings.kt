@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)

package dev.ricochet.demo.ui

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.ricochet.demo.Options
import kotlin.math.*
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.material3.OutlinedTextField

@Composable
private fun IntegerField(label:String,value:Int,range:IntRange,enabled:Boolean=true,set:(Int)->Unit){
    var text by rememberSaveable{mutableStateOf(value.toString())}
    LaunchedEffect(value){if(text.toIntOrNull()!=value)text=value.toString()}
    val valid=text.toIntOrNull()?.let{it in range}==true
    val focus=LocalFocusManager.current
    OutlinedTextField(text,{ entered ->
        text=entered.filter(Char::isDigit).take(5)
        text.toIntOrNull()?.takeIf{it in range && it!=value}?.let(set)
    },modifier=Modifier.fillMaxWidth().onFocusChanged{if(!it.isFocused && !valid)text=value.toString()},
        enabled=enabled,label={Text(label)},singleLine=true,isError=!valid,
        supportingText=if(valid)null else {{Text("${range.first}–${range.last}")}},
        keyboardOptions=KeyboardOptions(keyboardType=KeyboardType.Number,imeAction=ImeAction.Done),
        keyboardActions=KeyboardActions(onDone={focus.clearFocus()}))
}

@Composable
fun SettingsPage(page:Page,wide:Boolean,o:Options,recording:Boolean,bytes:Long,change:(Options)->Unit,open:(Route)->Unit){
    val defaults=remember{Options()}
    val pages=listOf(Page.Prediction,Page.Overlay,Page.Recording,Page.Storage)
    val active=if(page==Page.Settings)Page.Prediction else page
    var domain by rememberSaveable(page){mutableStateOf(active)}
    Row(Modifier.fillMaxSize()) {
        if(page==Page.Settings || wide) {
            Column((if(wide)Modifier.width(230.dp) else Modifier.fillMaxWidth())
                .verticalScroll(rememberScrollState()).padding(16.dp),
                verticalArrangement=Arrangement.spacedBy(ListItemDefaults.SegmentedGap)){
                pages.forEachIndexed { index,entry->
                    val shape=ListItemDefaults.segmentedShapes(index,pages.size)
                    if(wide)SegmentedListItem(selected=domain==entry,onClick={domain=entry},shapes=shape){
                        Text(entry.title)
                    }else SegmentedListItem(onClick={open(Route(entry))},shapes=shape){Text(entry.title)}
                }
            }
        }
        if(wide || page!=Page.Settings)Sheet(Modifier.weight(1f)){
            if(wide)Text(domain.title,style=MaterialTheme.typography.headlineSmall)
            key(domain){
                Panel {
                    when(domain){
                        Page.Prediction->IntegerField("最大反射次数",o.reflections,0..24){change(o.copy(reflections=it))}
                        Page.Overlay->{
                            RangeSetting("线宽","%.1f px".format(o.width),o.width,1f..6f){change(o.copy(width=it))}
                            RangeSetting("不透明度","${(o.opacity*100).roundToInt()}%",o.opacity,.2f.. .8f){change(o.copy(opacity=it))}
                            Column(verticalArrangement=Arrangement.spacedBy(ListItemDefaults.SegmentedGap)){
                                SwitchRow("碰撞轮廓",o.walls,0,3){change(o.copy(walls=it))}
                                SwitchRow("反射点",o.nodes,1,3){change(o.copy(nodes=it))}
                                SwitchRow("自适应前景色",o.adaptive,2,3){change(o.copy(adaptive=it))}
                            }
                        }
                        Page.Recording->{
                            Text("目标帧率 (fps)",style=MaterialTheme.typography.titleMedium)
                            val rates=listOf(30,60,90,120)
                            Segments(rates.map{it.toString()},rates.indexOf(o.fps),!recording){
                                change(o.copy(fps=rates[it]))
                            }
                            IntegerField("HEVC 码率 (Mbps)",o.mbps,2..24,!recording){change(o.copy(mbps=it))}
                        }
                        Page.Storage->{
                            Stat(storage(bytes),"转储总占用")
                            IntegerField("预留空间 (MiB)",o.reserveMb,128..8192,!recording){change(o.copy(reserveMb=it))}
                        }
                        else->Unit
                    }
                    val reset=when(domain){
                        Page.Prediction->o.copy(reflections=defaults.reflections)
                        Page.Overlay->o.copy(width=defaults.width,opacity=defaults.opacity,walls=defaults.walls,
                            nodes=defaults.nodes,adaptive=defaults.adaptive)
                        Page.Recording->o.copy(fps=defaults.fps,mbps=defaults.mbps)
                        Page.Storage->o.copy(reserveMb=defaults.reserveMb)
                        else->o
                    }
                    if(reset!=o){
                        val editable=!recording || (domain!=Page.Recording && domain!=Page.Storage)
                        TextButton({change(reset)},enabled=editable,modifier=Modifier.align(Alignment.End)){
                            Text("恢复${domain.title}默认值")
                        }
                    }
                }
            }
        }
    }
}
