@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)

package dev.ricochet.demo.ui

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import dev.ricochet.demo.*
import dev.ricochet.demo.R
import kotlin.math.*
import androidx.compose.foundation.text.selection.SelectionContainer
import android.graphics.Bitmap
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.ui.text.font.FontFamily
import dev.ricochet.analysis.*
import dev.ricochet.core.*
import dev.ricochet.demo.playback.*
import dev.ricochet.dump.Timeline
import dev.ricochet.session.NativeSession
import dev.ricochet.session.NativeTrace
import androidx.compose.ui.geometry.Offset
import dev.ricochet.demo.storage.Recording
import kotlinx.coroutines.*

private val Kind.label:String get()=when(this){
    Kind.CAPTURE->localized(R.string.capture)
    Kind.ENCODED->localized(R.string.video_encoding)
    Kind.ANALYSIS->localized(R.string.analysis)
    Kind.ADVICE->localized(R.string.aim_guidance)
    Kind.MODEL->localized(R.string.collision_model)
    Kind.TURN->localized(R.string.platform_reversal)
    Kind.SHOT->localized(R.string.fire)
    Kind.TRANSITION->localized(R.string.transition)
    Kind.LOST->localized(R.string.aim_lost)
    Kind.JUMP->localized(R.string.impact_point_changed)
    Kind.MAP_REQUEST->localized(R.string.map_rebuild)
    Kind.MAP_RESULT->localized(R.string.map_result)
    Kind.FALLBACK_REQUEST->localized(R.string.fallback_search)
    Kind.FALLBACK_RESULT->localized(R.string.fallback_result)
    Kind.GAP->localized(R.string.irregular_frame_interval)
    Kind.FAILURE->localized(R.string.error)
    Kind.SNAPSHOT->localized(R.string.lossless_snapshot)
    Kind.PUBLISH->localized(R.string.publish)
    Kind.DRAW->localized(R.string.draw)
    Kind.RESET->localized(R.string.reset_tracking)
    Kind.SUPERSEDED->localized(R.string.skip)
    Kind.GRID->localized(R.string.grid_observation)
    Kind.LAUNCH->localized(R.string.origin_correction)
    Kind.FIRST_HIT->localized(R.string.first_collision_changed)
    Kind.CORNER->localized(R.string.corner_detection)
    else->name
}

@Composable
fun Review(item:Recording,key:Route,options:Options,open:(Route)->Unit) {
    var error by remember{mutableStateOf<String?>(null)}
    val data by produceState<Timeline?>(null,item.id){
        try{value=withContext(Dispatchers.IO){Timeline(item.dir,NativeTrace.replay())}}
        catch(e:Exception){error=e.message ?: localized(R.string.could_not_read_recording)}
    }
    val timeline=data
    when {
        error!=null -> Text(error.orEmpty(),color=MaterialTheme.colorScheme.error)
        timeline==null -> Box(Modifier.fillMaxSize(),contentAlignment=Alignment.Center){CircularProgressIndicator()}
        key.page==Page.Event -> EventDetail(timeline,key.frame,open)
        timeline.samples.isEmpty() -> Sheet{
            Text(localized(R.string.no_complete_video_segments))
            Highlights(timeline){open(Route(Page.Event,item.id,it))}
        }
        key.page==Page.Reanalysis -> Reanalyze(timeline,options,open)
        else -> Player(timeline,key.frame,options,open)
    }
}

private data class Picture(val bitmap:Bitmap,val events:List<Event>,val model:Scene?,
                           val trace:Trace?,val style:PathStyle?,val index:Int,
                           val modelId:Long,val decision:Decision?)

@Composable
private fun Player(t:Timeline,frameId:Long,o:Options,open:(Route)->Unit){
    val samples=t.samples
    var index by rememberSaveable(t.dir.name){mutableIntStateOf(t.nearest(frameId))}
    var playing by remember{mutableStateOf(false)}
    var speed by rememberSaveable{mutableIntStateOf(1)}
    var tab by rememberSaveable{mutableIntStateOf(0)}
    var mode by rememberSaveable{mutableIntStateOf(0)}
    var overlayVideo by rememberSaveable(t.dir.name){mutableStateOf(false)}
    var picture by remember{mutableStateOf<Picture?>(null)}
    var failure by remember{mutableStateOf<String?>(null)}
    val rates=listOf(.25,1.0,2.0)
    var dragging by remember(t){mutableStateOf(false)}
    fun seek(n:Int){dragging=false;playing=false;index=n.coerceIn(samples.indices)}
    val shown=picture?.takeIf{it.index==index}
    val preview=scrubPreview(t,samples.lastIndex,index,dragging,playing,shown!=null){from,to,emit->
        VideoReader(t,PreviewCache.SHORT_EDGE).stream(from,to,emit=emit)
    }
    LaunchedEffect(playing,dragging,if(playing || dragging)-1 else index,speed,mode,o){
        if(dragging)return@LaunchedEffect
        val first=index
        val running=playing
        val multiplier=rates[speed]
        val which=mode
        failure=null
        try {
            withContext(Dispatchers.Default) {
                var lastShown=-1_000_000L
                var start=0L
                val origin=samples[first].stamp.us
                NativeSession().use { engine->
                val from=if(which==2)t.atTime((origin-500_000L).coerceAtLeast(0)) else first
                VideoReader(t).stream(from,if(running)samples.lastIndex else first,{i->
                    which==2 || i==samples.lastIndex || samples[i].stamp.us-lastShown>=32_000*multiplier
                }){i,f->
                    val stamp=samples[i].stamp
                    val events=t.events(stamp)
                    val analysis=events.firstOrNull{it.kind==Kind.ANALYSIS}
                    val fresh=if(which==2)engine.analyze(f,stamp,analysis?.decision?.limit ?: o.reflections,o.adaptive,o.activePolicy,o.priority,o.positions) else null
                    if(i>=first && (i==first || i==samples.lastIndex || stamp.us-lastShown>=32_000*multiplier)){
                        val model=when(which){
                            0->null
                            1->analysis?.let{t.rendered(it)}
                            else->fresh?.let{it.decision.renderScene(it.scene)}
                        }
                        val d=when(which){0->null;1->analysis?.decision;else->fresh?.decision}
                        val image=Bitmap.createBitmap(f.pixels,f.width,f.height,Bitmap.Config.ARGB_8888)
                        val path=d?.presented ?: d?.trace
                        val ink=fresh?.style ?: d?.presented?.let{Foreground.style(f,it,o.adaptive)} ?: d?.restoreStyle(f)
                        val view=Picture(image,events,model,path,ink,i,
                            if(which==2)fresh?.model ?: 0L else analysis?.model ?: 0L,
                            if(which==2)fresh?.decision else analysis?.decision)
                        if(start==0L)start=System.nanoTime()
                        val wait=((stamp.us-origin)/multiplier/1000-(System.nanoTime()-start)/1e6).toLong()
                        if(wait>0)delay(wait)
                        withContext(Dispatchers.Main){
                            if(!dragging && mode==which && playing==running && (running || first==index)){
                                picture=view
                                index=i
                            }
                        }
                        lastShown=stamp.us
                    }
                }
                }
            }
            playing=false
        }catch(e:CancellationException){throw e}
        catch(e:Exception){playing=false;failure=e.message ?: localized(R.string.video_decoding_failed)}
    }
    val s=samples[index].stamp
    val displayed=shown?.index ?: preview?.index ?: picture?.index
    val events=shown?.events.orEmpty()
    val e=events.firstOrNull{it.kind==Kind.ANALYSIS}
    val draw=events.lastOrNull{it.kind==Kind.DRAW}
    Sheet {
        if(!t.intact || !t.closed || t.issues>0)Text(localized(R.string.incomplete_recording_or_irregular_frame_timing),color=MaterialTheme.colorScheme.error)
        Box(Modifier.fillMaxWidth().height(420.dp),contentAlignment=Alignment.Center){
            when{
                shown!=null -> FrameImage(shown.bitmap,shown.model,shown.trace,shown.style,
                    o.copy(walls=!overlayVideo || tab==1),showVideo=mode==0 || overlayVideo || shown.model==null,
                    suggestion=shown.decision?.suggestion,release=shown.decision?.release,
                    shot=shown.decision?.shot ?: events.firstOrNull{it.kind==Kind.SHOT}?.decision?.trace)
                preview!=null -> FrameImage(preview.bitmap,null,null,null,o)
                else -> picture?.let{FrameImage(it.bitmap,null,null,null,o)}
            }
        }
        failure?.let{Text(it,color=MaterialTheme.colorScheme.error)}
        val duration=samples.last().stamp.us.coerceAtLeast(1)
        Column {
            RangeSetting(clock(s.us),"#${displayed?.let{samples[it].stamp.id} ?: "—"} · ${clock(duration)}",s.us.toFloat(),
                0f..duration.toFloat(),finish={dragging=false}){
                playing=false
                dragging=true
                index=t.atTime(it.toLong())
            }
            EventTicks(t,duration)
        }
        PlaybackControls(index,samples.lastIndex,playing,::seek,{playing=it}){
            FilledTonalButton({speed=(speed+1)%rates.size},Modifier.padding(start=12.dp),
                contentPadding=PaddingValues(horizontal=12.dp)){Text("${rates[speed]}×")}
        }
        Segments(listOf(localized(R.string.original),localized(R.string.recorded),localized(R.string.reanalyzed)),mode){
            if(mode!=it){dragging=false;playing=false;picture=null;mode=it}
        }
        if(mode!=0)SwitchRow(localized(R.string.overlay_on_video),overlayVideo){overlayVideo=it}
        PrimaryTabRow(selectedTabIndex=tab){
            listOf(localized(R.string.trajectory),localized(R.string.scene),localized(R.string.events)).forEachIndexed{i,name->Tab(tab==i,{tab=i},text={Text(name)})}
        }
        when(tab) {
            0->{
                val trace=if(mode==0)e?.decision?.trace else shown?.trace
                val end=trace?.points?.lastOrNull()
                Text(if(shown==null)"" else if(end==null)localized(R.string.no_prediction_for_this_frame) else localized(R.string.impact_bounces, end.x.roundToInt(), end.y.roundToInt(), trace.hits.size))
                if(draw!=null && draw.stamp.receivedNs>0)Text(localized(R.string.capture_to_draw_ms,
                    (draw.emittedNs-draw.stamp.receivedNs)/1e6))
                if(e?.decision?.trace!=null){
                    val error=remember(t,e){t.replay.compare(e)}
                    if(error!=null) Text(localized(R.string.maximum_replay_error_px, error))
                }
                shown?.decision?.suggestion?.let{advice->
                    val d=advice.ray.direction
                    Text(localized(R.string.aim_margin_bounces, Math.toDegrees(atan2(d.y,d.x)),advice.span,advice.bounces))
                }
            }
            1->{
                val edges=if(mode==0)e?.let{t.rendered(it)}?.edges else shown?.model?.edges
                if(shown!=null)Text(localized(R.string.model_edges, shown.modelId, edges?.size ?: 0))
                shown?.decision?.let{decision->
                    for(p in listOfNotNull(decision.platform,decision.companionBody)){
                        Text(localized(R.string.platform, p.id, p.center.x.roundToInt(), p.center.y.roundToInt()) +
                            "(${p.velocity.roundToInt()}, ${p.vy.roundToInt()}) px/s")
                    }
                }
            }
            else->{
                TextButton({playing=false;open(Route(Page.Event,t.dir.name,s.id))}){Text(localized(R.string.view_events, events.size))}
                Highlights(t){id->
                    playing=false
                    val near=t.nearest(id)
                    if(samples[near].stamp.id==id)seek(near) else open(Route(Page.Event,t.dir.name,id))
                }
            }
        }
    }
}

@Composable
private fun EventTicks(t:Timeline,duration:Long){
    val colors=MaterialTheme.colorScheme
    Canvas(Modifier.fillMaxWidth().height(8.dp).padding(horizontal=8.dp)){
        for(marker in t.highlights){
            val color=when(marker.kind){
                Kind.SHOT->colors.primary
                Kind.GAP,Kind.FAILURE,Kind.LOST,Kind.JUMP->colors.error
                Kind.TRANSITION,Kind.MODEL->colors.tertiary
                else->continue
            }
            val x=size.width*(marker.us.toFloat()/duration).coerceIn(0f,1f)
            drawLine(color,Offset(x,0f),Offset(x,size.height),2.dp.toPx())
        }
    }
}

@Composable
private fun Highlights(t:Timeline,select:(Long)->Unit){
    var filter by rememberSaveable{mutableIntStateOf(0)}
    Segments(listOf(localized(R.string.all),localized(R.string.fire),localized(R.string.map),localized(R.string.error)),filter){filter=it}
    val items=remember(filter,t){t.highlights.filter{when(filter){
        1->it.kind==Kind.SHOT
        2->it.kind in setOf(Kind.MODEL,Kind.MAP_REQUEST,Kind.TRANSITION)
        3->it.kind in setOf(Kind.FAILURE,Kind.GAP,Kind.LOST,Kind.JUMP,Kind.FIRST_HIT,Kind.CORNER)
        else->true
    }}}
    LazyColumn(Modifier.heightIn(max=340.dp),verticalArrangement=Arrangement.spacedBy(ListItemDefaults.SegmentedGap)){
        itemsIndexed(items){i,marker->
            SegmentedListItem(shapes=fixedShapes(i,items.size),colors=groupColors(),supportingContent={Text(marker.text)},
                trailingContent={Text(clock(marker.us))},onClick={select(marker.frame)}){Text(marker.kind.label)}
        }
    }
}

@Composable
private fun EventDetail(t:Timeline,id:Long,open:(Route)->Unit) {
    val sample=t.samples.getOrNull(t.nearest(id))?.stamp
    val log by produceState<List<Event>>(emptyList(),id){value=withContext(Dispatchers.IO){t.events(id)}}
    val at=log.firstOrNull()?.stamp ?: sample?.takeIf{it.id==id}
    LazyColumn(Modifier.fillMaxSize(),contentPadding=PaddingValues(20.dp),verticalArrangement=Arrangement.spacedBy(12.dp)){
        item{Text("#$id   ${at?.let{clock(it.us)}.orEmpty()}",style=MaterialTheme.typography.headlineSmall)}
        if(sample?.id!=id)item{Text(localized(R.string.no_video_for_this_source_frame))}
        itemsIndexed(log){_,e->
            Panel {
                Text(e.kind.label,style=MaterialTheme.typography.titleMedium)
                Text(localized(R.string.frame_timing, e.stamp.id, e.stamp.us, e.durationUs))
                if(e.kind==Kind.ENCODED) Text(localized(R.string.segment_pts, e.model, e.source))
                else if(e.source!=id && e.source>0)
                    TextButton({open(Route(Page.Event,t.dir.name,e.source))}){Text(localized(R.string.source_frame, e.source))}
                SelectionContainer {
                    Text("sourceNs=${e.stamp.sourceNs}\nreceivedNs=${e.stamp.receivedNs}\nemittedNs=${e.emittedNs}\nmodel=${e.model}\n${e.note}\n"+
                        (e.decision?.toString() ?: e.scene?.toString().orEmpty()),fontFamily=FontFamily.Monospace,
                        style=MaterialTheme.typography.bodySmall,modifier=Modifier.heightIn(max=280.dp).verticalScroll(rememberScrollState()))
                }
            }
        }
    }
}

private data class Difference(val id:Long,val us:Long,val error:Double?)
@Composable
private fun Reanalyze(t:Timeline,o:Options,open:(Route)->Unit) {
    var count by remember{mutableIntStateOf(0)}
    var checked by remember{mutableIntStateOf(0)}
    var failure by remember{mutableStateOf<String?>(null)}
    val results=remember{mutableStateListOf<Difference>()}
    LaunchedEffect(t){
        try{
            withContext(Dispatchers.Default){
                NativeSession().use { analyzer->
                VideoReader(t).stream(0,t.samples.lastIndex){i,f->
                    val s=t.samples[i].stamp
                    val original=t.events(s).firstOrNull{it.kind==Kind.ANALYSIS}
                    val result=analyzer.analyze(f,s,original?.decision?.limit ?: o.reflections,o.adaptive,o.activePolicy,o.priority,o.positions)
                    val a=original?.decision?.trace?.points?.lastOrNull()
                    val b=result?.decision?.trace?.points?.lastOrNull()
                    val diff=if(a!=null && b!=null)(a-b).length() else null
                    val changed=original!=null && ((a==null)!=(b==null) || (diff ?: 0.0)>1.0)
                    if(i%10==0 || i==t.samples.lastIndex || changed || a!=null)withContext(Dispatchers.Main){
                        count=i+1
                        if(a!=null)checked++
                        if(changed)results.add(Difference(s.id,s.us,diff))
                    }
                }
                }
            }
        }catch(e:CancellationException){throw e}
        catch(e:Exception){failure=e.message ?: localized(R.string.reanalysis_failed)}
    }
    LazyColumn(Modifier.fillMaxSize(),contentPadding=PaddingValues(16.dp),verticalArrangement=Arrangement.spacedBy(ListItemDefaults.SegmentedGap)){
        item {
            Panel(true){
                Text(localized(R.string.frames, count, t.samples.size),style=MaterialTheme.typography.headlineSmall)
                LinearProgressIndicator(progress={count.toFloat()/t.samples.size},modifier=Modifier.fillMaxWidth())
                Text(localized(R.string.reanalysis_counts, checked, results.size))
                failure?.let{Text(it,color=MaterialTheme.colorScheme.error)}
            }
        }
        itemsIndexed(results){i,difference->
            SegmentedListItem(shapes=fixedShapes(i,results.size),colors=groupColors(),trailingContent={Text(
                difference.error?.let{"%.2f px".format(it)} ?: localized(R.string.visibility_changed))},
                onClick={open(Route(Page.Playback,t.dir.name,difference.id))}){Text(clock(difference.us))}
        }
    }
}
