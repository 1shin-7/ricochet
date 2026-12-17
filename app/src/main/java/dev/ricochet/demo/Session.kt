package dev.ricochet.demo

import android.content.Context
import android.graphics.Bitmap
import dev.ricochet.core.*
import dev.ricochet.analysis.*
import kotlinx.coroutines.flow.MutableStateFlow

data class Options(
    val reflections:Int=6, val width:Float=2.5f, val opacity:Float=.7f,
    val walls:Boolean=false, val nodes:Boolean=true, val adaptive:Boolean=true,
    val dump:Boolean=false, val fps:Int=90, val mbps:Int=6, val reserveMb:Int=512,
    val advice:Boolean=true, val policy:AimPolicy=AimPolicy.TOLERANCE
){
    val activePolicy get()=policy.takeIf{advice}
}
data class LiveState(
    val running:Boolean=false, val message:String="就绪", val edges:Int=0,
    val reflections:Int=0, val trackingHz:Double=0.0, val captureHz:Double=0.0,
    val encodeHz:Double=0.0, val format:String="", val recordedUs:Long=0,
    val bytes:Long=0, val failure:String?=null
)

object Session {
    @Volatile var dashboardVisible=false
    val options=MutableStateFlow(Options())
    val state=MutableStateFlow(LiveState())
    val revision=MutableStateFlow(0L)
    fun load(context:Context) {
        val p=context.getSharedPreferences("settings",0)
        options.value=Options(p.getInt("reflections",6).coerceIn(0,24),
            p.getFloat("width",2.5f).coerceIn(1f,6f),p.getFloat("opacity",.7f).coerceIn(.2f,.8f),
            p.getBoolean("walls",false),p.getBoolean("nodes",true),p.getBoolean("adaptive",true),
            p.getBoolean("dump",false),p.getInt("fps",90).coerceIn(30,120),
            p.getInt("mbps",6).coerceIn(2,24),p.getInt("reserve",512).coerceIn(128,8192),
            p.getBoolean("advice",true),AimPolicy.entries.firstOrNull{it.name==p.getString("policy",null)}
                ?: AimPolicy.TOLERANCE)
    }
    fun save(context:Context,o:Options) {
        options.value=o
        context.getSharedPreferences("settings",0).edit()
            .putInt("reflections",o.reflections).putFloat("width",o.width)
            .putFloat("opacity",o.opacity).putBoolean("walls",o.walls)
            .putBoolean("nodes",o.nodes).putBoolean("adaptive",o.adaptive)
            .putBoolean("dump",o.dump).putInt("fps",o.fps)
            .putInt("mbps",o.mbps).putInt("reserve",o.reserveMb)
            .putBoolean("advice",o.advice).putString("policy",o.policy.name).apply()
    }
}

fun Bitmap.frame():Frame {
    val data=IntArray(width*height)
    getPixels(data,0,width,0,0,width,height)
    return Frame(width,height,data)
}
data class RenderData(
    val scene:Scene,val trace:Trace?,val style:PathStyle?,val stamp:Stamp,val sink:EventSink,
    val suggestion:Suggestion?
)
