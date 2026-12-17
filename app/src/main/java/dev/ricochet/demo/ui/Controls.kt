@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)

package dev.ricochet.demo.ui

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import dev.ricochet.demo.R
import androidx.compose.ui.unit.dp
import dev.ricochet.demo.*
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.ui.semantics.*
import androidx.compose.ui.res.painterResource
import java.util.Locale

fun clock(us:Long)=String.format(Locale.ROOT,"%02d:%02d.%03d",us/60_000_000,us/1_000_000%60,us/1000%1000)
fun storage(bytes:Long)=String.format(Locale.ROOT,"%.1f MB",bytes/1e6)

@Composable
fun Sheet(modifier:Modifier=Modifier,content:@Composable ColumnScope.()->Unit) {
    Box(modifier.fillMaxSize(),contentAlignment=Alignment.TopCenter) {
        Column(Modifier.widthIn(max=680.dp).fillMaxWidth().verticalScroll(rememberScrollState())
            .padding(horizontal=20.dp,vertical=12.dp),verticalArrangement=Arrangement.spacedBy(16.dp),content=content)
    }
}

@Composable
fun Panel(primary:Boolean=false,content:@Composable ColumnScope.()->Unit) {
    val c=MaterialTheme.colorScheme
    Surface(Modifier.fillMaxWidth(),shape=MaterialTheme.shapes.extraLarge,
        color=if(primary)c.primaryContainer else c.surfaceContainer) {
        Column(Modifier.padding(20.dp),verticalArrangement=Arrangement.spacedBy(14.dp),content=content)
    }
}

@Composable
fun SwitchRow(label:String,checked:Boolean,index:Int=0,count:Int=1,change:(Boolean)->Unit){
    SegmentedListItem(
        checked=checked,
        onCheckedChange=change,
        shapes=ListItemDefaults.segmentedShapes(index,count),
        modifier=Modifier.semantics{role=Role.Switch},
        trailingContent={
            Switch(
                checked=checked,
                onCheckedChange=null,
                thumbContent={
                    Icon(painterResource(if(checked)R.drawable.ic_check else R.drawable.ic_close),
                        contentDescription=null,modifier=Modifier.size(SwitchDefaults.IconSize))
                }
            )
        }
    ){Text(label)}
}

@Composable
fun Stat(value:String,label:String) {
    Column {
        Text(value,style=MaterialTheme.typography.headlineSmall)
        Text(label,style=MaterialTheme.typography.labelMedium)
    }
}

@Composable
fun Assistant(o:Options,live:LiveState,permission:Boolean,change:(Options)->Unit,start:()->Unit,stop:()->Unit) {
    Sheet {
        Panel(true) {
            Row(verticalAlignment=Alignment.CenterVertically,horizontalArrangement=Arrangement.spacedBy(12.dp)) {
                Mark(0)
                Text(if(live.running)live.message else if(!permission)"需要悬浮窗权限" else live.message,
                    style=MaterialTheme.typography.headlineSmall)
            }
            if(live.running)Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceBetween){
                Stat("%.1f".format(live.trackingHz),"追踪 Hz")
                Stat(live.reflections.toString(),"反射次数")
                Stat(live.edges.toString(),"碰撞边")
            }
            Button(onClick=if(live.running)stop else start,modifier=Modifier.fillMaxWidth(),
                shapes=ButtonDefaults.shapes(),contentPadding=ButtonDefaults.contentPaddingFor(ButtonDefaults.MediumContainerHeight)){
                Text(when{ live.running->"停止助手";permission->"启动助手";else->"允许悬浮窗" })
            }
        }
        Panel {
            SwitchRow("创建录屏转储",o.dump){change(o.copy(dump=it))}
            if(o.dump || live.format.isNotEmpty()){
                HorizontalDivider()
                Text(live.format.ifBlank{"目标 ${o.fps} fps · ${o.mbps} Mbps"},style=MaterialTheme.typography.titleMedium)
                if(live.running){
                    Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceBetween){
                        Stat("%.1f".format(live.captureHz),"捕获 Hz")
                        Stat("%.1f".format(live.encodeHz),"编码 fps")
                    }
                    Text(clock(live.recordedUs)+"  ·  "+storage(live.bytes))
                }
            }
            live.failure?.let{Text(it,color=MaterialTheme.colorScheme.error)}
        }
    }
}

@Composable
fun Segments(labels:List<String>,current:Int,enabled:Boolean=true,change:(Int)->Unit) {
    FlowRow(Modifier.fillMaxWidth().selectableGroup(),
        horizontalArrangement=Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween),
        verticalArrangement=Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween)){
        labels.forEachIndexed{i,label->
            ToggleButton(
                checked=current==i, onCheckedChange={change(i)}, enabled=enabled,
                shapes=when(i){
                    0->ButtonGroupDefaults.connectedLeadingButtonShapes()
                    labels.lastIndex->ButtonGroupDefaults.connectedTrailingButtonShapes()
                    else->ButtonGroupDefaults.connectedMiddleButtonShapes()
                },
                modifier=Modifier.weight(1f).semantics{role=Role.RadioButton}
            ){ Text(label) }
        }
    }
}

@Composable
fun RangeSetting(label:String,text:String,value:Float,range:ClosedFloatingPointRange<Float>,set:(Float)->Unit) {
    Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceBetween){Text(label);Text(text)}
    val slider=remember(range){SliderState(value,trackRange=range)}
    LaunchedEffect(value){if(slider.value!=value)slider.value=value}
    Slider(state=slider,onValueChange={slider.value=it;set(it)},modifier=Modifier.semantics{contentDescription=label})
}
