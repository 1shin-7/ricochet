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
    Kind.CAPTURE->"捕获"
    Kind.ENCODED->"视频编码"
    Kind.ANALYSIS->"分析"
    Kind.ADVICE->"瞄准建议"
    Kind.MODEL->"碰撞模型"
    Kind.TURN->"平台折返"
    Kind.SHOT->"开火"
    Kind.TRANSITION->"转场"
    Kind.LOST->"丢失瞄准"
    Kind.JUMP->"落点突变"
    Kind.MAP_REQUEST->"地图重建"
    Kind.MAP_RESULT->"地图结果"
    Kind.FALLBACK_REQUEST->"回退搜索"
    Kind.FALLBACK_RESULT->"回退结果"
    Kind.GAP->"帧间隔异常"
    Kind.FAILURE->"异常"
    Kind.SNAPSHOT->"无损快照"
    Kind.PUBLISH->"发布"
    Kind.DRAW->"绘制"
    Kind.RESET->"清空追踪"
    Kind.SUPERSEDED->"跳过"
    Kind.GRID->"格点观测"
    Kind.LAUNCH->"发射点校正"
    Kind.FIRST_HIT->"首撞切换"
    Kind.CORNER->"边角判定"
    else->name
}

@Composable
fun Review(item:Recording,key:Route,options:Options,open:(Route)->Unit) {
    var error by remember{mutableStateOf<String?>(null)}
    val data by produceState<Timeline?>(null,item.id){
        try{value=withContext(Dispatchers.IO){Timeline(item.dir,NativeTrace.replay())}}
        catch(e:Exception){error=e.message ?: "读取失败"}
    }
    val timeline=data
    when {
        error!=null -> Text(error.orEmpty(),color=MaterialTheme.colorScheme.error)
        timeline==null -> Box(Modifier.fillMaxSize(),contentAlignment=Alignment.Center){CircularProgressIndicator()}
        key.page==Page.Event -> EventDetail(timeline,key.frame,open)
        timeline.samples.isEmpty() -> Sheet{
            Text("没有完整视频片段")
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
        catch(e:Exception){playing=false;failure=e.message ?: "视频解码失败"}
    }
    val s=samples[index].stamp
    val displayed=shown?.index ?: preview?.index ?: picture?.index
    val events=shown?.events.orEmpty()
    val e=events.firstOrNull{it.kind==Kind.ANALYSIS}
    val draw=events.lastOrNull{it.kind==Kind.DRAW}
    Sheet {
        if(!t.intact || !t.closed || t.issues>0)Text("存在未封装数据或帧间隔异常",color=MaterialTheme.colorScheme.error)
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
        Segments(listOf("原视频","已记录","重分析"),mode){
            if(mode!=it){dragging=false;playing=false;picture=null;mode=it}
        }
        if(mode!=0)SwitchRow("叠加到原视频",overlayVideo){overlayVideo=it}
        PrimaryTabRow(selectedTabIndex=tab){
            listOf("轨迹","场景","事件").forEachIndexed{i,name->Tab(tab==i,{tab=i},text={Text(name)})}
        }
        when(tab) {
            0->{
                val trace=if(mode==0)e?.decision?.trace else shown?.trace
                val end=trace?.points?.lastOrNull()
                Text(if(shown==null)"" else if(end==null)"此帧无预测" else "落点  ${end.x.roundToInt()}, ${end.y.roundToInt()}    ·    ${trace.hits.size} 次反射")
                if(draw!=null && draw.stamp.receivedNs>0)Text("接收到绘制  %.2f ms".format(
                    (draw.emittedNs-draw.stamp.receivedNs)/1e6))
                if(e?.decision?.trace!=null){
                    val error=remember(t,e){t.replay.compare(e)}
                    Text("求解重放最大偏差  $error px")
                }
                shown?.decision?.suggestion?.let{advice->
                    val d=advice.ray.direction
                    Text("建议 %.2f° · 容错 %.2f° · %d 次反射".format(Math.toDegrees(atan2(d.y,d.x)),advice.span,advice.bounces))
                }
            }
            1->{
                val edges=if(mode==0)e?.let{t.rendered(it)}?.edges else shown?.model?.edges
                if(shown!=null)Text("模型 ${shown.modelId}    ·    ${edges?.size ?: 0} 条碰撞边")
                shown?.decision?.let{decision->
                    for(p in listOfNotNull(decision.platform,decision.companionBody)){
                        Text("平台 #${p.id}  (${p.center.x.roundToInt()}, ${p.center.y.roundToInt()})  " +
                            "(${p.velocity.roundToInt()}, ${p.vy.roundToInt()}) px/s")
                    }
                }
            }
            else->{
                TextButton({playing=false;open(Route(Page.Event,t.dir.name,s.id))}){Text("查看本帧 ${events.size} 个事件")}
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
    Segments(listOf("全部","开火","地图","异常"),filter){filter=it}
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
        if(sample?.id!=id)item{Text("此源帧没有对应的视频画面")}
        itemsIndexed(log){_,e->
            Panel {
                Text(e.kind.label,style=MaterialTheme.typography.titleMedium)
                Text("帧 ${e.stamp.id} · ${e.stamp.us} µs · 耗时 ${e.durationUs} µs")
                if(e.kind==Kind.ENCODED) Text("片段 ${e.model} · PTS ${e.source} µs")
                else if(e.source!=id && e.source>0)
                    TextButton({open(Route(Page.Event,t.dir.name,e.source))}){Text("来源帧 #${e.source}")}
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
        catch(e:Exception){failure=e.message ?: "重新分析失败"}
    }
    LazyColumn(Modifier.fillMaxSize(),contentPadding=PaddingValues(16.dp),verticalArrangement=Arrangement.spacedBy(ListItemDefaults.SegmentedGap)){
        item {
            Panel(true){
                Text("$count / ${t.samples.size} 帧",style=MaterialTheme.typography.headlineSmall)
                LinearProgressIndicator(progress={count.toFloat()/t.samples.size},modifier=Modifier.fillMaxWidth())
                Text("原始预测 $checked · 落点偏差超过 1 px 或可见性变化 ${results.size}")
                failure?.let{Text(it,color=MaterialTheme.colorScheme.error)}
            }
        }
        itemsIndexed(results){i,difference->
            SegmentedListItem(shapes=fixedShapes(i,results.size),colors=groupColors(),trailingContent={Text(
                difference.error?.let{"%.2f px".format(it)} ?: "可见性变化")},
                onClick={open(Route(Page.Playback,t.dir.name,difference.id))}){Text(clock(difference.us))}
        }
    }
}
