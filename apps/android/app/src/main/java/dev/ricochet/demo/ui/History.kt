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
import android.graphics.BitmapFactory
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.OutlinedTextField
import androidx.compose.foundation.text.input.*
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.painterResource
import dev.ricochet.demo.R
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntOffset
import dev.ricochet.demo.storage.*
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.update
import java.io.File

private enum class DumpAction(private val labelRes:Int,private val successRes:Int,val icon:Int) {
    Rename(R.string.rename,R.string.renamed,R.drawable.ic_edit),
    Export(R.string.export,R.string.exported,R.drawable.ic_export),
    Delete(R.string.delete,R.string.deleted,R.drawable.ic_delete);

    val label get()=localized(labelRes)
    val success get()=localized(successRes)
}

@Composable
fun History(page:Page,wide:Boolean,items:List<Recording>,selected:Recording?,store:DumpStore,
            open:(Route)->Unit,back:()->Unit) {
    val scope=rememberCoroutineScope()
    val resolver=LocalContext.current.contentResolver
    val search=rememberTextFieldState()
    val searchBar=rememberSearchBarState()
    val focus=LocalFocusManager.current
    var action by rememberSaveable{mutableStateOf<DumpAction?>(null)}
    var target by rememberSaveable{mutableStateOf("")}
    var feedback by rememberSaveable{mutableStateOf("")}
    var pending by remember{mutableStateOf(false)}
    val record=items.find{it.id==target}
    fun perform(done:DumpAction,task:suspend ()->Unit) {
        pending=true
        scope.launch{
            try{
                withContext(Dispatchers.IO){task()}
                feedback=done.success
                Session.revision.update{it+1}
                if(done==DumpAction.Delete && selected?.id==target)back()
                action=null
            }catch(e:Exception){feedback=e.message ?: localized(R.string.operation_failed)}
            finally{pending=false}
        }
    }
    val export=rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/zip")){uri->
        if(uri!=null && record!=null)perform(DumpAction.Export){
            checkNotNull(resolver.openOutputStream(uri)).use {store.export(record,it)}
        }
    }
    val command:(Recording,DumpAction)->Unit={item,name->
        if(!pending){
            target=item.id
            feedback=""
            if(name==DumpAction.Export)export.launch("Ricochet-${item.created}.zip") else action=name
        }
    }
    Column(Modifier.fillMaxSize()){
        if(pending)LinearProgressIndicator(Modifier.fillMaxWidth())
        if(feedback.isNotBlank() && action==null)Text(feedback,Modifier.padding(horizontal=20.dp))
        Row(Modifier.weight(1f)){
            if(page==Page.Dumps || wide)Column(if(wide && selected!=null)Modifier.weight(1f) else Modifier.fillMaxWidth()){
                val query=search.text.toString()
                // Results stay in this list. The collapsed SearchBar host disables the IME.
                Surface(
                    modifier=Modifier.fillMaxWidth().padding(horizontal=16.dp,vertical=8.dp),
                    shape=SearchBarDefaults.inputFieldShape,
                    color=SearchBarDefaults.colors().containerColor
                ){
                    SearchBarDefaults.InputField(
                        textFieldState=search,
                        searchBarState=searchBar,
                        onSearch={focus.clearFocus();scope.launch{searchBar.animateToCollapsed()}},
                        modifier=Modifier.fillMaxWidth(),
                        placeholder={Text(localized(R.string.search_recordings))},
                        leadingIcon={Icon(painterResource(R.drawable.ic_search),null)},
                        trailingIcon={
                            if(query.isNotEmpty())IconButton({search.clearText()}){
                                Icon(painterResource(R.drawable.ic_close),localized(R.string.clear_search))
                            }
                        }
                    )
                }
                val filtered=items.filter{it.title.contains(query,true) || it.status.contains(query)}
                if(filtered.isEmpty())Text(if(items.isEmpty())localized(R.string.no_recordings_yet) else localized(R.string.no_matching_recordings),Modifier.padding(20.dp))
                var expanded by rememberSaveable{mutableStateOf("")}
                LazyColumn(contentPadding=PaddingValues(horizontal=16.dp,vertical=8.dp),
                    verticalArrangement=Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
                    itemsIndexed(filtered,key={_,v->v.id}){i,item->
                        SwipeRow(item,i,filtered.size,expanded,{expanded=it},{open(Route(Page.Detail,item.id))},command)
                    }
                }
            }
            if(page==Page.Detail) {
                if(selected==null) Text(localized(R.string.recording_not_found),Modifier.padding(24.dp))
                else Sheet(Modifier.weight(1.25f)){
                    Panel(true){
                        Text(selected.title,style=MaterialTheme.typography.headlineSmall)
                        Text("${selected.status} · ${clock(selected.durationUs)} · ${storage(selected.bytes)}")
                        Text(selected.format)
                        if(selected.failure.isNotEmpty())Text(selected.failure,color=MaterialTheme.colorScheme.error)
                        if(!selected.active){
                            Row(Modifier.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically){
                                Button({open(Route(Page.Playback,selected.id))},Modifier.weight(1f)){
                                    Glyph(R.drawable.ic_play,null)
                                    Spacer(Modifier.width(8.dp))
                                    Text(localized(R.string.replay_and_events))
                                }
                                FilledTonalIconButton({open(Route(Page.Reanalysis,selected.id))}){
                                    Glyph(R.drawable.ic_analyze,localized(R.string.reanalyze_all_frames))
                                }
                            }
                        }
                    }
                    if(!selected.active)ActionStrip(0,1,Modifier.fillMaxWidth().height(60.dp)){
                        command(selected,it)
                    }
                }
            }
        }
    }
    if(record!=null && action!=null) {
        val name=key(record.id){rememberTextFieldState(record.title)}
        val deleting=action==DumpAction.Delete
        AlertDialog(onDismissRequest={if(!pending)action=null},title={Text(if(deleting)localized(R.string.confirm_delete_title, record.title) else localized(R.string.rename))},
            text={
                Column {
                    if(deleting)Text(localized(R.string.confirm_delete_body))
                    else OutlinedTextField(
                        state=name, label={Text(localized(R.string.name))},
                        shape=OutlinedTextFieldDefaults.roundedShape,
                        colors=OutlinedTextFieldDefaults.tonalColors(),
                        labelPosition=TextFieldLabelPosition.Inside(),
                        lineLimits=TextFieldLineLimits.SingleLine,
                        inputTransformation=InputTransformation.maxLength(96),
                        isError=name.text.isBlank(),
                        modifier=Modifier.fillMaxWidth()
                    )
                    if(feedback.isNotEmpty())Text(feedback,color=MaterialTheme.colorScheme.error)
                }
            },confirmButton={
                if(deleting)Button({perform(DumpAction.Delete){store.delete(record)}},enabled=!pending,
                    colors=ButtonDefaults.buttonColors(containerColor=MaterialTheme.colorScheme.error,
                        contentColor=MaterialTheme.colorScheme.onError)){Text(localized(R.string.delete))}
                else Button({
                    val title=name.text.toString()
                    perform(DumpAction.Rename){store.rename(record,title)}
                },enabled=name.text.isNotBlank()&&!pending){Text(localized(R.string.ok))}
            },dismissButton={TextButton({action=null},enabled=!pending){Text(localized(R.string.cancel))}})
    }
}

@Composable
private fun ActionStrip(index:Int,count:Int,modifier:Modifier,act:(DumpAction)->Unit) {
    val palette=MaterialTheme.colorScheme
    Row(modifier,horizontalArrangement=Arrangement.spacedBy(ListItemDefaults.SegmentedGap)){
        for(action in DumpAction.entries){
            val first=action==DumpAction.entries.first()
            val last=action==DumpAction.entries.last()
            val danger=action==DumpAction.Delete
            val shape=RoundedCornerShape(
                topStart=if(first && index==0)16.dp else 4.dp,
                bottomStart=if(first && index==count-1)16.dp else 4.dp,
                topEnd=if(last && index==0)16.dp else 4.dp,
                bottomEnd=if(last && index==count-1)16.dp else 4.dp)
            val container=when(action){
                DumpAction.Rename -> palette.secondaryContainer
                DumpAction.Export -> palette.tertiaryContainer
                DumpAction.Delete -> palette.errorContainer
            }
            Surface(Modifier.weight(1f).fillMaxHeight(),shape=shape,color=container,
                contentColor=if(danger)palette.onErrorContainer else contentColorFor(container)){
                Box(Modifier.fillMaxSize().clickable(role=Role.Button){act(action)},contentAlignment=Alignment.Center){
                    Glyph(action.icon,action.label)
                }
            }
        }
    }
}

@Composable
private fun SwipeRow(item:Recording,index:Int,count:Int,expanded:String,reveal:(String)->Unit,open:()->Unit,command:(Recording,DumpAction)->Unit) {
    val revealWidth=184.dp
    val distance=with(LocalDensity.current){revealWidth.toPx()}
    val state=remember(item.id,distance){AnchoredDraggableState(false,DraggableAnchors{false at 0f;true at -distance})}
    LaunchedEffect(state.settledValue){
        if(state.settledValue)reveal(item.id) else if(expanded==item.id)reveal("")
    }
    LaunchedEffect(expanded){if(expanded!=item.id && state.settledValue)state.animateTo(false)}
    var menu by remember{mutableStateOf(false)}
    fun act(action:DumpAction){menu=false;reveal("");command(item,action)}
    Box(Modifier.fillMaxWidth().clipToBounds(),contentAlignment=Alignment.CenterEnd) {
        val showing by remember(state){derivedStateOf{state.requireOffset() < -1f}}
        if(showing)Box(Modifier.matchParentSize(),contentAlignment=Alignment.CenterEnd){
            ActionStrip(index,count,Modifier.width(revealWidth).fillMaxHeight()
                .padding(start=ListItemDefaults.SegmentedGap),::act)
        }
        Box(Modifier.fillMaxWidth().offset{IntOffset(state.requireOffset().roundToInt(),0)}
            .anchoredDraggable(state,Orientation.Horizontal,enabled=!item.active)
            .background(MaterialTheme.colorScheme.surface)){
            SegmentedListItem(shapes=fixedShapes(index,count),colors=groupColors(),
                supportingContent={Text("${item.status} · ${clock(item.durationUs)} · ${storage(item.bytes)}")},
                trailingContent={
                    if(!item.active)Box {
                        IconButton({menu=true}){Mark(4,localized(R.string.more_actions))}
                        DropdownMenu(menu,{menu=false}){
                            for(action in DumpAction.entries)DropdownMenuItem({Text(action.label)}, {act(action)},
                                leadingIcon={Glyph(action.icon,null)})
                        }
                    }
                },
                leadingContent={Thumbnail(item.dir)},modifier=Modifier.fillMaxWidth(),onClick={
                    if(state.settledValue)reveal("") else open()
                }){Text(item.title,maxLines=2)}
        }
    }
}

@Composable
private fun Thumbnail(dir:File){
    val thumb by produceState<android.graphics.Bitmap?>(null,dir){
        value=withContext(Dispatchers.IO){BitmapFactory.decodeFile(dir.resolve("thumbnail.webp").path)}
    }
    val bitmap=thumb
    if(bitmap!=null)Image(bitmap.asImageBitmap(),null,Modifier.size(48.dp).clip(MaterialTheme.shapes.medium),
        contentScale=androidx.compose.ui.layout.ContentScale.Crop)
    else Mark(2)
}
