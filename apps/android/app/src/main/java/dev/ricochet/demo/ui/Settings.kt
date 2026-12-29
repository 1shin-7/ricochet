@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)

package dev.ricochet.demo.ui

import dev.ricochet.demo.localized
import dev.ricochet.session.MAX_REFLECTIONS

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.ricochet.demo.Options
import dev.ricochet.analysis.AimPolicy
import dev.ricochet.analysis.BouncePriority
import dev.ricochet.demo.R
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.*
import kotlin.math.*
import androidx.compose.foundation.text.input.*
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.material3.TextField

@Composable
private fun IntegerField(label:String,unit:String,value:Int,range:IntRange,enabled:Boolean=true,set:(Int)->Unit){
    val state=rememberTextFieldState(value.toString())
    var editing by remember{mutableStateOf(false)}
    val input=state.text.toString().toIntOrNull()
    val valid=input!=null && input in range
    val focus=LocalFocusManager.current
    LaunchedEffect(value){if(state.text.toString()!=value.toString())state.setTextAndPlaceCursorAtEnd(value.toString())}
    TextField(
        state=state,
        modifier=Modifier.widthIn(max=248.dp).onFocusChanged{
            if(editing && !it.isFocused){
                val v=state.text.toString().toIntOrNull()
                if(v!=null && v in range){
                    if(v!=value)set(v)
                }else state.setTextAndPlaceCursorAtEnd(value.toString())
            }
            editing=it.isFocused
        },
        label={Text(label)},suffix={Text(unit)},enabled=enabled,isError=!valid,
        colors=TextFieldDefaults.tonalColors(),shape=TextFieldDefaults.roundedShape,
        labelPosition=TextFieldLabelPosition.Inside(),
        lineLimits=TextFieldLineLimits.SingleLine,
        inputTransformation=InputTransformation.maxLength(range.last.toString().length).then{
            if(asCharSequence().any{it !in '0'..'9'})revertAllChanges()
        },
        supportingText=if(valid)null else {{Text("${range.first}–${range.last}")}},
        keyboardOptions=KeyboardOptions(keyboardType=KeyboardType.Number,imeAction=ImeAction.Done),
        onKeyboardAction={focus.clearFocus()})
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
                    val shape=fixedShapes(index,pages.size)
                    if(wide)SegmentedListItem(onClick={domain=entry},shapes=shape,colors=groupColors(),
                        modifier=Modifier.semantics{selected=domain==entry},
                        trailingContent={if(domain==entry)Icon(painterResource(R.drawable.ic_check),null)}){
                        Text(entry.title)
                    }else SegmentedListItem(onClick={open(Route(entry))},shapes=shape,colors=groupColors()){Text(entry.title)}
                }
            }
        }
        if(wide || page!=Page.Settings)Sheet(Modifier.weight(1f)){
            if(wide)Text(domain.title,style=MaterialTheme.typography.headlineSmall)
            key(domain){
                Column(verticalArrangement=Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
                    when(domain){
                        Page.Prediction->{
                            SettingItem(0,5){
                                RangeSetting(localized(R.string.bounce_limit),localized(R.string.bounce_limit_value, o.reflections),o.reflections.toFloat(),0f..MAX_REFLECTIONS.toFloat(),MAX_REFLECTIONS-1){
                                    change(o.copy(reflections=it.roundToInt()))
                                }
                            }
                            SwitchRow(localized(R.string.aim_guidance),o.advice,1,5){change(o.copy(advice=it))}
                            SwitchRow(localized(R.string.moving_platform_release_zone),o.positions,2,5){change(o.copy(positions=it))}
                            SettingItem(3,5){
                                Text(localized(R.string.target_selection),style=MaterialTheme.typography.titleMedium)
                                Segments(listOf(localized(R.string.widest_margin),localized(R.string.nearest)),o.policy.ordinal,o.advice){
                                    change(o.copy(policy=AimPolicy.entries[it]))
                                }
                            }
                            SettingItem(4,5){
                                Text(localized(R.string.bounce_preference),style=MaterialTheme.typography.titleMedium)
                                Segments(listOf(localized(R.string.fewer),localized(R.string.more),localized(R.string.maximum)),o.priority.ordinal,
                                    o.advice && o.reflections>0){
                                    change(o.copy(priority=BouncePriority.entries[it]))
                                }
                            }
                        }
                        Page.Overlay->{
                            SettingItem(0,7){
                                RangeSetting(localized(R.string.line_width),"%.1f px".format(o.width),o.width,1f..6f,9){change(o.copy(width=it))}
                            }
                            SettingItem(1,7){
                                RangeSetting(localized(R.string.opacity),"${(o.opacity*100).roundToInt()}%",o.opacity,.2f.. .8f,11){
                                    change(o.copy(opacity=it))
                                }
                            }
                            SwitchRow(localized(R.string.collision_outlines),o.walls,2,7){change(o.copy(walls=it))}
                            SwitchRow(localized(R.string.bounce_points),o.nodes,3,7){change(o.copy(nodes=it))}
                            SwitchRow(localized(R.string.adaptive_contrast),o.adaptive,4,7){change(o.copy(adaptive=it))}
                            SwitchRow(localized(R.string.show_trajectory_at_release),o.shots,5,7){change(o.copy(shots=it))}
                            SwitchRow(localized(R.string.hide_prediction_during_flight),o.hideWhenFiring,6,7){change(o.copy(hideWhenFiring=it))}
                        }
                        Page.Recording->{
                            SettingItem(0,2){
                                Text(localized(R.string.target_frame_rate_fps),style=MaterialTheme.typography.titleMedium)
                                val rates=listOf(30,60,90,120)
                                Segments(rates.map{it.toString()},rates.indexOf(o.fps),!recording){
                                    change(o.copy(fps=rates[it]))
                                }
                            }
                            SettingItem(1,2){
                                IntegerField(localized(R.string.hevc_bitrate),"Mbps",o.mbps,2..24,!recording){change(o.copy(mbps=it))}
                            }
                        }
                        Page.Storage->{
                            SettingItem(0,2){Stat(storage(bytes),localized(R.string.recording_storage))}
                            SettingItem(1,2){
                                IntegerField(localized(R.string.free_space_reserve),"MiB",o.reserveMb,128..8192,!recording){change(o.copy(reserveMb=it))}
                            }
                        }
                        else->Unit
                    }
                    val reset=when(domain){
                        Page.Prediction->o.copy(reflections=defaults.reflections,advice=defaults.advice,positions=defaults.positions,policy=defaults.policy,priority=defaults.priority)
                        Page.Overlay->o.copy(width=defaults.width,opacity=defaults.opacity,walls=defaults.walls,
                            nodes=defaults.nodes,adaptive=defaults.adaptive,shots=defaults.shots,hideWhenFiring=defaults.hideWhenFiring)
                        Page.Recording->o.copy(fps=defaults.fps,mbps=defaults.mbps)
                        Page.Storage->o.copy(reserveMb=defaults.reserveMb)
                        else->o
                    }
                    if(reset!=o){
                        val editable=!recording || (domain!=Page.Recording && domain!=Page.Storage)
                        IconButton({change(reset)},enabled=editable,modifier=Modifier.align(Alignment.End)){
                            Icon(painterResource(R.drawable.ic_reset),localized(R.string.reset_section, domain.title))
                        }
                    }
                }
            }
        }
    }
}
