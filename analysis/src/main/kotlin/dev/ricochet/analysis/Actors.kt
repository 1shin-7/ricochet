package dev.ricochet.analysis

import dev.ricochet.core.*
import kotlin.math.*

data class Target(val center:V,val radius:Double,val velocity:V=V(0.0,0.0))
fun interface TargetDetector { fun find(frame:Frame):List<Target> }

/** Fallback for a paused frame without an aiming guide. */
fun playerCenter(f:Frame):V? {
    val tile=f.width*558.0/706/20
    val bins=mutableMapOf<Pair<Int,Int>,Int>()
    for(y in (f.height*.12).toInt()..(f.height*.8).toInt() step 3)
        for(x in (f.width*.10).toInt()..(f.width*.90).toInt() step 3){
            val c=f.pixels[y*f.width+x]
            val g=c shr 8 and 255
            if(g !in 45..158 || g<=(c shr 16 and 255)*1.13 || g<=(c and 255)+18)continue
            val key=(x/tile).toInt() to (y/tile).toInt()
            bins[key]=(bins[key] ?: 0)+1
        }
    val best=bins.maxByOrNull{it.value} ?: return null
    if(best.value<6)return null
    return V((best.key.first+.5)*tile,(best.key.second+.5)*tile)
}

/** A standing enemy has a lime crest above a red coat, separated by the face.
 * After a hit the two patches move side by side, even while the sprite remains. */
object StandingEnemies : TargetDetector {
    private class Cluster(var x:Double,var y:Double,var count:Int=1)
    override fun find(frame:Frame):List<Target> {
        val tile=frame.width*558.0/706/20
        val step=max(1,(tile/7).roundToInt())
        val groups=ArrayList<Cluster>()
        val w=frame.width
        val h=frame.height
        for(y in (h*.115).toInt()..(h*.76).toInt() step step){
            for(x in (w*.10).toInt()..(w*.90).toInt() step step){
                val c=frame.pixels[y*w+x]
                val g=c shr 8 and 255
                if(g !in 119..232)continue
                val r=c shr 16 and 255
                val b=c and 255
                if(r !in (g-54)..(g+9) || b*100>g*70 || r-b<30)continue
                val a=groups.firstOrNull{abs(it.x-x)<tile && abs(it.y-y)<tile}
                if(a==null)groups.add(Cluster(x.toDouble(),y.toDouble()))
                else { a.count++;a.x+=(x-a.x)/a.count;a.y+=(y-a.y)/a.count }
            }
        }
        val result=mutableListOf<Target>()
        for(a in groups){
            if(a.count<9)continue
            var coat=0
            var face=0
            for(y in (a.y+tile*1.1).toInt()..min(h-1,(a.y+tile*4.15).toInt()) step step)
                for(x in (a.x-tile*1.4).toInt().coerceAtLeast(0)..min(w-1,(a.x+tile*1.4).toInt()) step step){
                    val c=frame.pixels[y*w+x]
                    val r=c shr 16 and 255
                    val g=c shr 8 and 255
                    val b=c and 255
                    if(y>a.y+tile*2.35 && r in 78..220 && g*2<r && b>g*.65 && b<r*.75)coat++
                    if(y<a.y+tile*2.8 && r>157 && g in 120 until r && b<g && r-b in 28..111)face++
                }
            if(coat>=11 && face>=10){
                val center=V(a.x,a.y+tile*2.5)
                if(result.none{(center-it.center).length()<tile*2})result.add(Target(center,tile*.88))
            }
        }
        return result
    }
}

/** The second carrier is located by the standing rider, including when flush with a wall. */
object EnemyStrip {
    fun locate(f:Frame,targets:List<Target>):V? {
        val tile=f.width*558.0/706/20
        for(t in targets){
            val x=t.center.x
            val expected=t.center.y+2.62*tile
            fun orange(dx:Double,y:Int):Boolean{
                val col=(x+dx*tile).roundToInt()
                // A neighbouring outer wall is not part of the strip.
                if(col !in (f.width*.105).roundToInt() until (f.width*.895).roundToInt() ||
                    y !in 0 until f.height)return false
                val c=f.pixels[y*f.width+col]
                val r=c shr 16 and 255
                val g=c shr 8 and 255
                return r>150 && g in 55..150 && r-g>53 && r-(c and 255)>89
            }
            fun strip(y:Int)=(-3..3).count{orange(it*.5,y)}>=4 &&
                !orange(-2.33,y) && !orange(2.33,y)
            val first=(expected-tile*.85).roundToInt()
            val last=(expected+tile*.85).roundToInt()
            val start=(first..last).firstOrNull(::strip) ?: continue
            val end=(last downTo start).first(::strip)+1
            if(end-start in (tile*.63).toInt()..(tile*1.12).roundToInt())
                return V(x,(start+end)*.5)
        }
        return null
    }
}
