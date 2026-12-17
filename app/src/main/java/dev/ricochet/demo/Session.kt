package dev.ricochet.demo

import android.content.Context
import android.graphics.Bitmap
import dev.ricochet.core.Frame
import dev.ricochet.core.Scene
import dev.ricochet.core.Trace
import kotlinx.coroutines.flow.MutableStateFlow

data class Options(val reflections:Int=6,val width:Float=2.5f,val opacity:Float=.7f,val walls:Boolean=false,val nodes:Boolean=true,val adaptive:Boolean=true)
data class LiveState(val running:Boolean=false,val message:String="Ready",val edges:Int=0,val reflections:Int=0,val trackingHz:Double=0.0)
object Session {
    @Volatile var dashboardVisible=false
    val options=MutableStateFlow(Options())
    val state=MutableStateFlow(LiveState())
    fun load(context:Context){val p=context.getSharedPreferences("settings",0);options.value=Options(p.getInt("reflections",6).coerceIn(0,24),p.getFloat("width",2.5f).coerceIn(1f,6f),p.getFloat("opacity",.7f).coerceIn(.2f,.8f),p.getBoolean("walls",false),p.getBoolean("nodes",true),p.getBoolean("adaptive",true))}
    fun save(context:Context,o:Options){options.value=o;context.getSharedPreferences("settings",0).edit().putInt("reflections",o.reflections).putFloat("width",o.width).putFloat("opacity",o.opacity).putBoolean("walls",o.walls).putBoolean("nodes",o.nodes).putBoolean("adaptive",o.adaptive).apply()}
}
fun Bitmap.frame():Frame {val data=IntArray(width*height);getPixels(data,0,width,0,0,width,height);return Frame(width,height,data)}
data class RenderData(val scene:Scene,val trace:Trace?,val style:dev.ricochet.core.PathStyle?=null)
