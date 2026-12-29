@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)

package dev.ricochet.demo.ui

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import dev.ricochet.demo.*
import dev.ricochet.demo.R
import dev.ricochet.session.Courses
import kotlin.math.*
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.navigation3.runtime.*
import androidx.navigation3.ui.NavDisplay
import dev.ricochet.demo.storage.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable

@Serializable
enum class Page(private val titleRes:Int) {
    Assistant(R.string.assistant), Lab(R.string.lab), Dumps(R.string.recordings), Settings(R.string.settings),
    Sample(R.string.trajectory_lab), Import(R.string.media_analysis), Detail(R.string.recording_details), Playback(R.string.replay),
    Event(R.string.event_details), Reanalysis(R.string.reanalysis),
    Prediction(R.string.prediction), Overlay(R.string.overlay), Recording(R.string.recording_quality), Storage(R.string.storage);

    val title: String get() = localized(titleRes)
}

@Serializable
data class Route(val page:Page,val id:String="",val frame:Long=0):NavKey

private val roots=listOf(Page.Assistant,Page.Lab,Page.Dumps,Page.Settings)

@Composable
fun Ricochet(options:Options,live:LiveState,permission:Boolean,change:(Options)->Unit,
             start:()->Unit,stop:()->Unit) {
    val context=LocalContext.current
    val store=remember{DumpStore(context)}
    val revision by Session.revision.collectAsState()
    val history by produceState<List<Recording>>(emptyList(),revision,live.running){
        value=withContext(Dispatchers.IO){store.list()}
    }
    var selected by rememberSaveable{mutableIntStateOf(0)}
    val tabState=rememberSaveableStateHolder()
    val stacks=listOf(rememberNavBackStack(Route(Page.Assistant)),rememberNavBackStack(Route(Page.Lab)),
        rememberNavBackStack(Route(Page.Dumps)),rememberNavBackStack(Route(Page.Settings)))
    val stack=stacks[selected]
    val current=stack.last() as Route
    val child=stack.size>1
    fun back() { if(stack.size>1)stack.removeAt(stack.lastIndex) else selected=0 }
    fun choose(i:Int) {
        if(i==selected)while(stack.size>1)stack.removeAt(stack.lastIndex)
        selected=i
    }
    BackHandler(enabled=!child && selected!=0){selected=0}
    BoxWithConstraints(Modifier.fillMaxSize()){
        val wide=maxWidth>=840.dp
        val medium=maxWidth>=600.dp && !wide
        val nav= !child || wide
        val open:(Route)->Unit={next->
            if(wide && next.page==Page.Detail && current.page==Page.Detail)stack.removeAt(stack.lastIndex)
            if(stack.lastOrNull()!=next)stack.add(next)
        }
        Scaffold(
            topBar={TopAppBar(title={Text(when(current.page){
                Page.Assistant->"Ricochet"
                Page.Sample->Courses.find(current.id).localizedName
                else->current.page.title
            })},
                navigationIcon={if(child)IconButton(onClick=::back){Mark(-1,localized(R.string.back))}},
                actions={if(live.running && selected!=0)TextButton(onClick={choose(0)}){
                    Text(if(live.format.isEmpty())localized(R.string.analyzing) else localized(R.string.recording))
                }})},
            bottomBar={if(nav && !wide)ShortNavigationBar(
                arrangement=if(medium)ShortNavigationBarArrangement.Centered else ShortNavigationBarArrangement.EqualWeight
            ){
                roots.forEachIndexed{i,page->ShortNavigationBarItem(selected==i,{choose(i)},
                    icon={Mark(i)},label={Text(page.title)},
                    iconPosition=if(medium)NavigationItemIconPosition.Start else NavigationItemIconPosition.Top)}
            }}
        ){padding->
            Row(Modifier.fillMaxSize().padding(padding)){
                if(nav && wide)WideNavigationRail(windowInsets=WindowInsets(0)){
                    roots.forEachIndexed{i,page->WideNavigationRailItem(selected==i,{choose(i)},
                        icon={Mark(i)},label={Text(page.title)},railExpanded=false)}
                }
                tabState.SaveableStateProvider(selected) {
                    NavDisplay(backStack=stack,onBack=::back,modifier=Modifier.weight(1f),
                        entryProvider=entryProvider {
                            entry<Route> { key->
                                val item=history.find{it.id==key.id}
                                when(val page=key.page){
                                    Page.Assistant->Assistant(options,live,permission,change,start,stop)
                                    Page.Lab->Lab(open)
                                    Page.Sample->CourseScreen(Courses.find(key.id),options)
                                    Page.Import->Imported(Uri.parse(key.id),options)
                                    Page.Settings,Page.Overlay,Page.Prediction,Page.Recording,Page.Storage->
                                        SettingsPage(page,wide,options,live.format.isNotEmpty(),history.sumOf{it.bytes},change,open)
                                    Page.Dumps,Page.Detail->History(page,wide,history,item,store,open,::back)
                                    else ->if(item!=null)Review(item,key,options,open)
                                        else Text(localized(R.string.recording_not_found),Modifier.padding(24.dp))
                                }
                            }
                        })
                }
            }
        }
    }
}

@Composable
fun Mark(icon:Int,label:String?=null) {
    val ink=LocalContentColor.current
    Canvas(Modifier.size(24.dp).then(if(label!=null)Modifier.semantics{contentDescription=label} else Modifier)){
        fun p(x:Int,y:Int)=Offset(size.width*x/24,size.height*y/24)
        val w=2.dp.toPx()
        fun line(x:Int,y:Int,a:Int,b:Int)=drawLine(ink,p(x,y),p(a,b),w,StrokeCap.Round)
        when(icon){
            -1->{line(3,12,21,12);line(3,12,11,4);line(3,12,11,20)}
            0->{line(3,18,10,5);line(10,5,19,16);drawCircle(ink,3.dp.toPx(),p(19,16))}
            1->{line(9,3,15,3);line(10,3,10,9);line(14,3,14,9);line(10,9,4,20);line(14,9,20,20);line(4,20,20,20);line(8,14,16,14)}
            2->{drawCircle(ink,9.dp.toPx(),style=Stroke(w));line(12,7,12,12);line(12,12,16,14)}
            3->{for(y in listOf(5,12,19)){line(3,y,21,y);drawCircle(ink,3.dp.toPx(),p(if(y==12)16 else 8,y))}}
            4->{for(x in listOf(5,12,19))drawCircle(ink,2.dp.toPx(),p(x,12))}
        }
    }
}
