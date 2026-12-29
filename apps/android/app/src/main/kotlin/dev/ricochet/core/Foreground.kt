package dev.ricochet.core
import kotlin.math.*
data class Ink(val fill:Int,val outline:Int)
data class StyledSegment(val index:Int,val a:V,val b:V,val ink:Ink)
data class PathStyle(val segments:List<StyledSegment>,val nodes:List<Ink>,val end:Ink)
object Foreground {
    val light=Ink(0xfffafafa.toInt(),0xff151515.toInt())
    val dark=Ink(0xff151515.toInt(),0xfffafafa.toInt())
    val cyan=Ink(0xff28eff1.toInt(),0xff151515.toInt())
    private fun luminance(c:Int)=((c ushr 16 and 255)*54+(c ushr 8 and 255)*183+(c and 255)*19)/256
    private fun ink(w:Int,h:Int,sample:(Int,Int)->Int,p:V,adaptive:Boolean):Ink{
        if(!adaptive)return cyan
        // Sample off the rendered path to avoid self-reinforcing contrast changes.
        val v=IntArray(8);var i=0
        for(y in -1..1)for(x in -1..1)if(x!=0||y!=0){
            val xx=(p.x+x*11).roundToInt().coerceIn(0,w-1)
            val yy=(p.y+y*11).roundToInt().coerceIn(0,h-1)
            v[i++]=luminance(sample(xx,yy))
        }
        v.sort();return if((v[3]+v[4])/2>=135)dark else light
    }
    fun style(f:Frame,t:Trace,adaptive:Boolean)=style(f.width,f.height,t,adaptive){x,y->f.pixels[y*f.width+x]}
    fun style(w:Int,h:Int,t:Trace,adaptive:Boolean,sample:(Int,Int)->Int):PathStyle{
        fun color(p:V)=ink(w,h,sample,p,adaptive)
        val segs=ArrayList<StyledSegment>()
        for(i in 0 until t.points.lastIndex){val a=t.points[i];val delta=t.points[i+1]-a;val count=ceil(delta.length()/80).toInt().coerceIn(1,64)
            for(k in 0 until count){val p=a+delta*(k.toDouble()/count);val q=a+delta*((k+1.0)/count);val ink=color((p+q)*.5);segs.add(StyledSegment(i,p,q,ink))}}
        return PathStyle(segs,t.hits.map{color(it.point)},color(t.points.last()))
    }
}
