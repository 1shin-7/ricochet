package dev.ricochet.demo.ui

import dev.ricochet.demo.localized

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.ricochet.analysis.*
import dev.ricochet.core.*
import dev.ricochet.demo.Options
import dev.ricochet.demo.R
import dev.ricochet.session.*
import kotlin.math.*

@Composable
internal fun CourseScreen(course:Course,o:Options) {
    val engine=remember(course){NativeSession(course=course.index,live=true)}
    DisposableEffect(engine){onDispose { engine.close() }}
    val config=AnalysisConfig(o.reflections,o.adaptive,o.activePolicy,o.priority,o.positions)
    var trial by remember(engine){mutableStateOf(engine.laboratory(config))}
    val total=remember(engine){trial.targets.size}
    var playing by remember(engine){mutableStateOf(course.periodUs>0)}
    fun apply(op:Int,us:Long=0,x:Double=0.0,y:Double=0.0) {
        trial=engine.laboratory(config,op,us,x,y)
    }
    fun fire(){
        if(!trial.flying && !trial.complete){apply(5);playing=trial.flying}
    }
    fun reset(){
        apply(6)
        playing=course.periodUs>0
    }
    LaunchedEffect(playing,engine,config){
        apply(0)
        if(!playing){
            if(o.advice) repeat(4){withFrameNanos{};apply(0)}
            return@LaunchedEffect
        }
        var last=withFrameNanos{it}
        while(playing){
            withFrameNanos{now->
                val flying=trial.flying
                apply(1,((now-last)/1000L).coerceIn(0L,100_000L))
                last=now
                if(trial.complete || trial.us>=trial.durationUs ||
                    course.periodUs==0L && flying && !trial.flying)playing=false
            }
        }
    }
    val ready=!trial.flying && !trial.complete
    val d=trial.decision
    val direction=checkNotNull(d.aim).direction
    val degrees=Math.toDegrees(atan2(direction.y,direction.x))
    val suggested=d.release?.advice ?: d.suggestion
    val trace=d.trace.takeUnless{trial.complete || trial.flying && o.hideWhenFiring}
    val board:@Composable ()->Unit={
        CourseCanvas(course,trial,direction,trace,d.suggestion,d.release,o,{p->apply(4,x=p.x,y=p.y)},::fire)
    }
    val controls:@Composable ()->Unit={
        Row(Modifier.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically,
            horizontalArrangement=Arrangement.SpaceBetween){
            Text(if(trial.complete)localized(R.string.all_targets_hit) else localized(R.string.remaining, trial.targets.size, total),
                style=MaterialTheme.typography.titleMedium)
            val impactError=trial.error
            val info=when{
                impactError!=null && !trial.flying -> localized(R.string.impact_error_px, impactError)
                trial.flying -> localized(R.string.in_flight)
                d.release?.ready==true -> localized(R.string.release_now)
                else -> localized(R.string.bounce_count, trace?.hits?.size ?: 0)
            }
            Text(info,style=MaterialTheme.typography.labelLarge)
        }
        RangeSetting(localized(R.string.time),clock(trial.us),trial.us.toFloat(),0f..trial.durationUs.toFloat()){
            playing=false
            apply(2,it.toLong())
        }
        RangeSetting(localized(R.string.angle),"%.1f°".format(degrees),degrees.toFloat(),-180f..180f){apply(3,x=it.toDouble())}
        Row(Modifier.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically,
            horizontalArrangement=Arrangement.spacedBy(8.dp)){
            IconButton(onClick=::reset){Glyph(R.drawable.ic_reset,localized(R.string.reset_level))}
            FilledTonalIconButton({
                if(trial.complete || trial.us>=trial.durationUs)apply(2,0)
                playing=!playing
            }){
                when{
                    playing->Glyph(R.drawable.ic_pause,localized(R.string.pause))
                    trial.complete || trial.us>=trial.durationUs->Glyph(R.drawable.ic_replay,localized(R.string.restart))
                    else->Glyph(R.drawable.ic_play,localized(R.string.play))
                }
            }
            if(o.advice)FilledTonalIconButton({apply(7)},enabled=ready && suggested!=null){
                Glyph(R.drawable.ic_aim,localized(R.string.use_suggested_aim))
            }
            Button(onClick=::fire,modifier=Modifier.weight(1f),enabled=ready,
                contentPadding=PaddingValues(horizontal=8.dp,vertical=12.dp)){Text(localized(R.string.fire))}
        }
    }
    BoxWithConstraints(Modifier.fillMaxSize().padding(horizontal=16.dp,vertical=8.dp)){
        if(maxWidth>=560.dp || maxWidth>maxHeight){
            Row(Modifier.fillMaxSize(),verticalAlignment=Alignment.CenterVertically,
                horizontalArrangement=Arrangement.spacedBy(18.dp)){
                Box(Modifier.weight(1f).fillMaxHeight(),contentAlignment=Alignment.Center){board()}
                Column(Modifier.widthIn(max=360.dp).weight(1.25f).verticalScroll(rememberScrollState())){controls()}
            }
        }else{
            Column(Modifier.fillMaxSize(),verticalArrangement=Arrangement.spacedBy(8.dp)){
                Box(Modifier.fillMaxWidth().weight(1f),contentAlignment=Alignment.Center){board()}
                Column(Modifier.heightIn(max=this@BoxWithConstraints.maxHeight*.55f).verticalScroll(rememberScrollState())){controls()}
            }
        }
    }
}
