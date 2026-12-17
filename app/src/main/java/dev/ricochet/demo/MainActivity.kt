package dev.ricochet.demo

import android.Manifest
import android.content.Intent
import android.graphics.BitmapFactory
import android.media.projection.MediaProjectionConfig
import android.media.projection.MediaProjectionManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.ricochet.core.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.*

class MainActivity:ComponentActivity(){
    private var permission by mutableStateOf(false)
    private val overlayRequest=registerForActivityResult(ActivityResultContracts.StartActivityForResult()){permission=Settings.canDrawOverlays(this)}
    private val notificationRequest=registerForActivityResult(ActivityResultContracts.RequestPermission()) { requestCapture() }
    private val captureRequest=registerForActivityResult(ActivityResultContracts.StartActivityForResult()){r->
        if(r.resultCode==RESULT_OK && r.data!=null){val i=Intent(this,CaptureService::class.java).putExtra("code",r.resultCode).putExtra("data",r.data);startForegroundService(i);moveTaskToBack(true)}
        else Session.state.value=LiveState(false,"Capture cancelled")
    }
    private fun requestCapture(){val m=getSystemService(MediaProjectionManager::class.java);val i=if(Build.VERSION.SDK_INT>=34)m.createScreenCaptureIntent(MediaProjectionConfig.createConfigForDefaultDisplay())else m.createScreenCaptureIntent();captureRequest.launch(i)}
    private fun startCapture(){if(!Settings.canDrawOverlays(this)){overlayRequest.launch(Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION,Uri.parse("package:$packageName")));return};if(Build.VERSION.SDK_INT>=33&&checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)!=android.content.pm.PackageManager.PERMISSION_GRANTED)notificationRequest.launch(Manifest.permission.POST_NOTIFICATIONS)else requestCapture()}
    override fun onResume(){super.onResume();Session.dashboardVisible=true;permission=Settings.canDrawOverlays(this)}
    override fun onPause(){Session.dashboardVisible=false;super.onPause()}
    override fun onCreate(savedInstanceState:Bundle?){super.onCreate(savedInstanceState);enableEdgeToEdge();Session.load(this);permission=Settings.canDrawOverlays(this)
        setContent { RicochetTheme { val o by Session.options.collectAsState();val live by Session.state.collectAsState();Dashboard(o,live,permission,{Session.save(this,it)},{startCapture()},{stopService(Intent(this,CaptureService::class.java))}) } }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable private fun RicochetTheme(content:@Composable ()->Unit){
    val context=LocalContext.current;val dark=isSystemInDarkTheme()
    val colors=when{Build.VERSION.SDK_INT>=31&&dark->dynamicDarkColorScheme(context);Build.VERSION.SDK_INT>=31->dynamicLightColorScheme(context);dark->darkColorScheme();else->lightColorScheme()}
    MaterialExpressiveTheme(colorScheme=colors,motionScheme=MotionScheme.expressive(),content=content)
}

@OptIn(ExperimentalMaterial3Api::class,ExperimentalMaterial3ExpressiveApi::class)
@Composable private fun Dashboard(o:Options,live:LiveState,permission:Boolean,update:(Options)->Unit,start:()->Unit,stop:()->Unit){
    var selected by remember{mutableIntStateOf(0)}
    val c=MaterialTheme.colorScheme;val type=MaterialTheme.typography
    Scaffold(topBar={TopAppBar(title={Text("Ricochet")},actions={Text(if(live.running)"Live" else "Offline",color=if(live.running)c.primary else c.onSurfaceVariant,style=type.labelLarge,modifier=Modifier.padding(end=20.dp))})}){insets->
        BoxWithConstraints(Modifier.fillMaxSize().padding(insets)){
            val wide=maxWidth>=720.dp
            if(wide){Row(Modifier.fillMaxSize().padding(horizontal=24.dp),horizontalArrangement=Arrangement.spacedBy(24.dp)){
                Column(Modifier.weight(1f).verticalScroll(rememberScrollState()),verticalArrangement=Arrangement.spacedBy(16.dp)){SessionPanel(live,permission,start,stop); SettingsPanel(o,update);Spacer(Modifier.height(16.dp))}
                Column(Modifier.weight(1f).verticalScroll(rememberScrollState()),verticalArrangement=Arrangement.spacedBy(12.dp)){PreviewPanel(o,selected,{selected=it});Spacer(Modifier.height(16.dp))}
            }}else{Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal=16.dp),verticalArrangement=Arrangement.spacedBy(16.dp)){
                SessionPanel(live,permission,start,stop);PreviewPanel(o,selected,{selected=it});SettingsPanel(o,update);Spacer(Modifier.height(16.dp))
            }}
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable private fun SessionPanel(live:LiveState,permission:Boolean,start:()->Unit,stop:()->Unit){
    val c=MaterialTheme.colorScheme;val t=MaterialTheme.typography
    Surface(color=c.primaryContainer,shape=MaterialTheme.shapes.extraLarge,modifier=Modifier.fillMaxWidth()){
        Column(Modifier.padding(20.dp),verticalArrangement=Arrangement.spacedBy(12.dp)){
            Text(if(live.running)"Assistant active" else "Ready to aim",style=t.headlineMedium,color=c.onPrimaryContainer,fontWeight=FontWeight.SemiBold)
            Text(if(live.running)live.message else if(!permission)"Overlay permission required" else live.message,style=t.bodyMedium,color=c.onPrimaryContainer)
            if(live.running)Row(horizontalArrangement=Arrangement.spacedBy(24.dp)){Column{Text("${live.edges}",style=t.headlineSmall);Text("Collision edges",style=t.labelMedium)};Column{Text("${live.reflections}",style=t.headlineSmall);Text("Reflections",style=t.labelMedium)};Column{Text("${live.trackingHz.roundToInt()}",style=t.headlineSmall);Text("Tracking Hz",style=t.labelMedium)}}
            if(live.running)FilledTonalButton(onClick=stop,modifier=Modifier.fillMaxWidth().heightIn(min=56.dp),shapes=ButtonDefaults.shapes()){Text("Stop assistant")}
            else Button(onClick=start,modifier=Modifier.fillMaxWidth().heightIn(min=56.dp),shapes=ButtonDefaults.shapes()){Text(if(permission)"Start assistant" else "Allow overlay",style=t.titleMedium)}
        }
    }
}

private data class Sample(val image:android.graphics.Bitmap,val scene:Scene,val ray:Ray?,val frame:Frame)
@OptIn(ExperimentalMaterial3Api::class)
@Composable private fun PreviewPanel(o:Options,selected:Int,select:(Int)->Unit){
    val context=LocalContext.current;val t=MaterialTheme.typography;val c=MaterialTheme.colorScheme
    var sample by remember{mutableStateOf<Sample?>(null)}
    var angle by remember{mutableFloatStateOf(0f)}
    var origin by remember{mutableStateOf<V?>(null)}
    LaunchedEffect(selected){sample=null;origin=null;val s=withContext(Dispatchers.Default){val b=context.assets.open("level${selected+1}.jpg").use{BitmapFactory.decodeStream(it)};val f=b.frame();Sample(b,GridScene.build(f)?:Vision.scene(f),Vision.aim(f),f)};angle=s.ray?.direction?.let{atan2(it.y,it.x).toFloat()}?:0f;origin=s.ray?.origin;sample=s}
    Column(verticalArrangement=Arrangement.spacedBy(10.dp)){
        Text("Trajectory lab",style=t.titleLarge)
        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) { (0..2).forEach { i-> SegmentedButton(selected=selected==i,onClick={select(i)},shape=SegmentedButtonDefaults.itemShape(i,3)){Text("Level ${i+1}")} } }
        val s=sample
        if(s==null){Box(Modifier.fillMaxWidth().height(280.dp),contentAlignment=Alignment.Center){CircularProgressIndicator()}}else{
            val p=origin?:V(s.scene.width*.5,s.scene.height*.32)
            val trace=remember(s,p,angle,o.reflections){Ricochet.trace(s.scene,Ray(p,V(cos(angle.toDouble()),sin(angle.toDouble()))),o.reflections)}
            val style=remember(s,trace,o.adaptive){Foreground.style(s.frame,trace,o.adaptive)}
            Box(Modifier.fillMaxWidth(),contentAlignment=Alignment.Center){
                Box(Modifier.widthIn(max=340.dp).fillMaxWidth().aspectRatio(s.image.width.toFloat()/s.image.height).clip(MaterialTheme.shapes.large).background(c.surfaceContainerHigh)){
                    Image(s.image.asImageBitmap(),"Level ${selected+1} screenshot",Modifier.matchParentSize(),contentScale=ContentScale.FillBounds)
                    Canvas(Modifier.matchParentSize().semantics{contentDescription="Trajectory preview; adjust direction with the angle slider"}.pointerInput(s,p){detectTapGestures{pos->angle=atan2(pos.y/size.height*s.scene.height-p.y,pos.x/size.width*s.scene.width-p.x).toFloat()}}.pointerInput(s,p){detectDragGestures(onDragStart={pos->angle=atan2(pos.y/size.height*s.scene.height-p.y,pos.x/size.width*s.scene.width-p.x).toFloat()}){change,_->change.consume();angle=atan2(change.position.y/size.height*s.scene.height-p.y,change.position.x/size.width*s.scene.width-p.x).toFloat()}}){
                        fun at(v:V)=Offset((v.x/s.scene.width*size.width).toFloat(),(v.y/s.scene.height*size.height).toFloat())
                        if(o.walls)for(e in s.scene.edges)drawLine(Color(0xFFB99AFF),at(e.a),at(e.b),1.dp.toPx())
                        for(seg in style.segments){drawLine(Color(seg.ink.outline).copy(alpha=o.opacity),at(seg.a),at(seg.b),(o.width+2.4f).dp.toPx(),StrokeCap.Round);drawLine(Color(seg.ink.fill).copy(alpha=o.opacity),at(seg.a),at(seg.b),o.width.dp.toPx(),StrokeCap.Round)}
                        if(o.nodes)trace.hits.forEachIndexed{i,h->drawCircle(Color(style.nodes[i].outline),3.8.dp.toPx(),at(h.point),style=Stroke(1.5.dp.toPx()));drawCircle(Color(style.nodes[i].fill),2.7.dp.toPx(),at(h.point),style=Stroke(1.dp.toPx()))}
                        drawCircle(Color(style.end.outline),7.dp.toPx(),at(trace.points.last()));drawCircle(Color(style.end.fill),5.dp.toPx(),at(trace.points.last()))
                        drawCircle(Color.White,3.dp.toPx(),at(p))
                    }
                }
            }
            Row(verticalAlignment=Alignment.CenterVertically){Text("Direction",style=t.labelLarge);Spacer(Modifier.weight(1f));Text("${Math.toDegrees(angle.toDouble()).roundToInt()}°",style=t.labelLarge);TextButton(onClick={s.ray?.let{origin=it.origin;angle=atan2(it.direction.y,it.direction.x).toFloat()}}){Text("Reset")}}
            Slider(value=angle,onValueChange={angle=it},valueRange=-PI.toFloat()..PI.toFloat(),modifier=Modifier.semantics{contentDescription="Aim direction"})
            Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.spacedBy(8.dp)){Metric("Reflections","${trace.hits.size}",Modifier.weight(1f));Metric("End point","${trace.points.last().x.roundToInt()}, ${trace.points.last().y.roundToInt()}",Modifier.weight(1f))}
        }
    }
}
@Composable private fun Metric(label:String,value:String,modifier:Modifier=Modifier){Surface(modifier=modifier,color=MaterialTheme.colorScheme.surfaceContainer,shape=MaterialTheme.shapes.large){Column(Modifier.padding(14.dp)){Text(value,style=MaterialTheme.typography.titleLarge);Text(label,style=MaterialTheme.typography.labelMedium,color=MaterialTheme.colorScheme.onSurfaceVariant)}}}
@Composable private fun SettingsPanel(o:Options,update:(Options)->Unit){
    val t=MaterialTheme.typography;val c=MaterialTheme.colorScheme
    Column(verticalArrangement=Arrangement.spacedBy(8.dp)){
        Text("Overlay settings",style=t.titleLarge)
        Surface(shape=MaterialTheme.shapes.extraLarge,color=c.surfaceContainerLow){Column(Modifier.padding(16.dp),verticalArrangement=Arrangement.spacedBy(8.dp)){
            SettingSlider("Max reflections",o.reflections.toString(),o.reflections.toFloat(),0f..24f,23){update(o.copy(reflections=it.roundToInt()))}
            HorizontalDivider(color=c.outlineVariant)
            SettingSlider("Line width",String.format(java.util.Locale.ROOT,"%.1f",o.width),o.width,1f..6f){update(o.copy(width=it))}
            HorizontalDivider(color=c.outlineVariant)
            SettingSlider("Opacity","${(o.opacity*100).roundToInt()}%",o.opacity,0.2f..0.8f){update(o.copy(opacity=it))}
            HorizontalDivider(color=c.outlineVariant)
            Toggle("Collision outlines",o.walls){update(o.copy(walls=it))}
            Toggle("Reflection points",o.nodes){update(o.copy(nodes=it))}
            Toggle("Adaptive foreground",o.adaptive){update(o.copy(adaptive=it))}
        }}
        TextButton(onClick={update(Options())}){Text("Restore defaults")}
    }
}
@Composable private fun SettingSlider(name:String,value:String,x:Float,range:ClosedFloatingPointRange<Float>,steps:Int=0,change:(Float)->Unit){Column{Row(Modifier.fillMaxWidth()){Text(name,style=MaterialTheme.typography.bodyLarge);Spacer(Modifier.weight(1f));Text(value,style=MaterialTheme.typography.labelLarge)};Slider(x,change,valueRange=range,steps=steps,modifier=Modifier.semantics{contentDescription=name})}}
@Composable private fun Toggle(name:String,checked:Boolean,change:(Boolean)->Unit){Row(Modifier.fillMaxWidth().heightIn(min=48.dp),verticalAlignment=Alignment.CenterVertically){Text(name,style=MaterialTheme.typography.bodyLarge,modifier=Modifier.weight(1f));Switch(checked,change,modifier=Modifier.semantics{contentDescription=name})}}
