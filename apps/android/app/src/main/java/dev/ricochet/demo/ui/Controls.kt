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
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.unit.LayoutDirection
import kotlin.math.abs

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
        onClick={change(!checked)},
        colors=groupColors(),
        shapes=fixedShapes(index,count),
        modifier=Modifier.semantics{role=Role.Switch;toggleableState=ToggleableState(checked)},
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
                Text(if(live.running)live.message else if(!permission)localized(R.string.allow_display_over_other_apps) else live.message,
                    style=MaterialTheme.typography.headlineSmall)
            }
            if(live.running)Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceBetween){
                Stat("%.1f".format(live.trackingHz),localized(R.string.tracking_hz))
                Stat(live.reflections.toString(),localized(R.string.bounces))
                Stat(live.edges.toString(),localized(R.string.edges))
            }
            Button(onClick=if(live.running)stop else start,modifier=Modifier.fillMaxWidth(),
                shapes=ButtonDefaults.shapes(),contentPadding=ButtonDefaults.contentPaddingFor(ButtonDefaults.MediumContainerHeight)){
                Text(when{ live.running->localized(R.string.stop_assistant);permission->localized(R.string.start_assistant);else->localized(R.string.allow_overlay) })
            }
        }
        Panel {
            SwitchRow(localized(R.string.record_screen_and_logs),o.dump){change(o.copy(dump=it))}
            if(o.dump || live.format.isNotEmpty()){
                HorizontalDivider()
                Text(live.format.ifBlank{localized(R.string.target_fps_mbps, o.fps, o.mbps)},style=MaterialTheme.typography.titleMedium)
                if(live.running){
                    Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceBetween){
                        Stat("%.1f".format(live.captureHz),localized(R.string.capture_hz))
                        Stat("%.1f".format(live.encodeHz),localized(R.string.encoded_fps))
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
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val vertical=labels.any{it.length>=6} &&
            maxWidth < (268*androidx.compose.ui.platform.LocalDensity.current.fontScale).dp
        if(vertical){
            Column(Modifier.selectableGroup(),verticalArrangement=Arrangement.spacedBy(ListItemDefaults.SegmentedGap)){
                labels.forEachIndexed{i,label->
                    SegmentedListItem(onClick={change(i)},enabled=enabled,shapes=fixedShapes(i,labels.size),
                        colors=ListItemDefaults.segmentedColors(containerColor=MaterialTheme.colorScheme.surfaceContainerHighest),
                        modifier=Modifier.semantics{selected=current==i;role=Role.RadioButton},
                        leadingContent={RadioButton(selected=current==i,enabled=enabled,onClick=null)}){Text(label)}
                }
            }
        }else ConnectedOptions(labels,current,enabled,change)
    }
}

@Composable
private fun ConnectedOptions(labels:List<String>,current:Int,enabled:Boolean,change:(Int)->Unit){
    Row(Modifier.fillMaxWidth().selectableGroup(),
        horizontalArrangement=Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween)){
        labels.forEachIndexed{i,label->
            ToggleButton(
                checked=current==i, onCheckedChange={change(i)}, enabled=enabled,
                shapes=when(i){
                    0->ButtonGroupDefaults.connectedLeadingButtonShapes()
                    labels.lastIndex->ButtonGroupDefaults.connectedTrailingButtonShapes()
                    else->ButtonGroupDefaults.connectedMiddleButtonShapes()
                },
                contentPadding=PaddingValues(horizontal=6.dp,vertical=8.dp),
                modifier=Modifier.weight(if(label.length>=6)1.4f else 1f).semantics{role=Role.RadioButton}
            ){ Text(label) }
        }
    }
}

@Composable
fun groupColors()=ListItemDefaults.segmentedColors(
    containerColor=MaterialTheme.colorScheme.surfaceContainerHigh)

@Composable
fun fixedShapes(index:Int,count:Int):ListItemShapes {
    val base=ListItemDefaults.segmentedShapes(index,count)
    return base.copy(selectedShape=base.shape,pressedShape=base.shape,focusedShape=base.shape,
        hoveredShape=base.shape,draggedShape=base.shape)
}

@Composable
fun SettingItem(index:Int,count:Int,content:@Composable ColumnScope.()->Unit){
    SegmentedListItem(shapes=fixedShapes(index,count),colors=groupColors()){
        Column(Modifier.fillMaxWidth(),verticalArrangement=Arrangement.spacedBy(8.dp),content=content)
    }
}

@Composable
fun RangeSetting(label:String,text:String,value:Float,range:ClosedFloatingPointRange<Float>,
                 steps:Int=0,finish:(()->Unit)?=null,set:(Float)->Unit) {
    Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceBetween){Text(label);Text(text)}
    val slider=remember(range,steps){SliderState(value,steps=steps,trackRange=range)}
    LaunchedEffect(value){if(slider.value!=value)slider.value=value}
    val colors=SliderDefaults.colors()
    Slider(state=slider,onValueChange={slider.value=it;set(it)},onValueChangeFinished=finish,
        modifier=Modifier.semantics{contentDescription=label},
        track={state->
            // Timeline and angle marks are visual guides and must not quantize input.
            val dots=if(steps!=0)Modifier else Modifier.drawWithContent {
                drawContent()
                val progress=(state.value-range.start)/(range.endInclusive-range.start)
                val intervals=(size.width/18.dp.toPx()).toInt().coerceIn(4,24)
                for(i in 1 until intervals){
                    val fraction=i.toFloat()/intervals
                    if(abs(fraction-progress)*size.width<10.dp.toPx())continue
                    val x=if(layoutDirection==LayoutDirection.Rtl)1-fraction else fraction
                    drawCircle(if(fraction<progress)colors.activeTickColor else colors.inactiveTickColor,
                        2.dp.toPx(),Offset(size.width*x,size.height/2))
                }
            }
            SliderDefaults.Track(sliderState=state,modifier=dots,colors=colors)
        })
}
