package dev.ricochet.analysis

import dev.ricochet.core.*
import kotlin.math.*

data class Platform(
    val id: Long, val center: V, val size: V, val velocity: Double,
    val confidence: Double, val low: Double?, val high: Double?, val periodMs: Long?,
    val reversed: Boolean, val vy:Double=0.0,
    val lowY:Double?=null, val highY:Double?=null, val periodY:Long?=null
) {
    val top get() = center.y-size.y/2
    val mask get() = Bounds(center.x-size.x*.62, top-size.y*.46, center.x+size.x*.62, top+size.y*1.46)
    fun edges(): List<Edge> {
        val a=center-size*.5
        val b=center+size*.5
        val points=listOf(a,V(b.x,a.y),b,V(a.x,b.y))
        return points.indices.map { Edge(points[it],points[(it+1)%4]) }
    }

    // The first visible dash can already be inside the supporting brick.
    fun launch(ray: Ray): Ray {
        val o=ray.origin
        val d=ray.direction
        if(d.y<=.05 || o.y !in top..(top+size.y*1.4))return ray
        val distance=(o.y-top+1)/d.y
        val start=o-d*distance
        return if(distance<size.x*.75 && abs(start.x-center.x)<size.x*.5) Ray(start,d) else ray
    }
}

fun interface PlatformDetector {
    fun locate(frame:Frame, previous:V?):V?
}

/** Find an isolated four-tile strip supporting a player, independent of its grid phase. */
object BrickStrip : PlatformDetector {
    override fun locate(frame:Frame, previous:V?):V? {
        val w=frame.width
        val h=frame.height
        val tile=w*558.0/706/20
        fun orange(x:Int,y:Int):Boolean {
            val c=frame.pixels[y*w+x]
            val r=c shr 16 and 255
            val g=c shr 8 and 255
            val b=c and 255
            return r in 135..237 && g in 40..170 && b<112 && r-g>54 && r-b>90
        }
        val step=max(2,(tile/5).toInt())
        val search=previous?.y?.toInt()
        val minY=search?.minus(step*5) ?: (h*.13).toInt()
        val maxY=search?.plus(step*5) ?: (h*.76).toInt()
        val left=(w*.105).toInt()
        val right=w-left
        for(y in minY..maxY step step) {
            var start=-1
            var end=-1
            for(x in left..right step 2) {
                if(orange(x,y)) {
                    if(start<0)start=x
                    end=x
                }
                if(start<0 || (x-end<tile*.38 && x<right-1))continue
                val span=end-start
                val cx=(end+start)/2
                start=-1
                if(span.toDouble() !in tile*3.53..tile*4.25)continue
                fun solid(row:Int):Boolean {
                    var n=0
                    for(k in -3..3)if(orange(cx+(k*tile*.52).toInt(),row))n++
                    return n>=4
                }
                fun wide(row:Int):Boolean {
                    val pad=(tile*2.32).toInt()
                    return cx-pad>left && orange(cx-pad,row) && cx+pad<right && orange(cx+pad,row)
                }
                if(!solid(y))continue
                var t=y
                var b=y
                while(t>y-tile*1.3 && solid(t-1) && !wide(t-1))t--
                while(b<y+tile*1.3 && solid(b+1) && !wide(b+1))b++
                if((b-t).toDouble() !in tile*.67..tile*1.25)continue
                var green=0
                for(j in (t-tile*3).toInt() until t step 3)for(i in cx-tile.toInt()..cx+tile.toInt() step 3){
                    val c=frame.pixels[j*w+i]
                    val g=c shr 8 and 255
                    if(g in 42..165 && g>(c shr 16 and 255)*1.05 && g>(c and 255)+14) green++
                }
                if(green>=4)return V(cx.toDouble(),(t+b)/2.0)
            }
        }
        return null
    }
}

class PlatformTracker(private val detector:PlatformDetector=BrickStrip, private val idBase:Long=0) {
    private var track:Platform?=null
    private var first:V?=null
    private var last=0L
    private var lastScan=-100L
    private val horizontal=Axis()
    private val vertical=Axis()
    private var serial=idBase
    private class Axis {
        var direction=0
        var extreme=0.0
        var at=0L
        val turns=LongArray(2)
        var low:Double?=null
        var high:Double?=null
        var period:Long?=null
        fun begin(x:Double,now:Long){
            extreme=x;at=now;direction=0;turns.fill(0);low=null;high=null;period=null
        }
        fun advance(x:Double,now:Long,threshold:Double):Boolean {
            if(direction==0){
                if(abs(x-extreme)<threshold)return false
                direction=if(x>extreme)1 else -1
            }
            val turn=(x-extreme)*direction < -threshold
            if(turn){
                val side=if(direction>0)1 else 0
                if(side==0)low=extreme else high=extreme
                if(turns[side]>0)period=at-turns[side]
                turns[side]=at
                direction= -direction
            }
            if(turn || (x-extreme)*direction>0){ extreme=x;at=now }
            return turn
        }
    }

    fun reset() {
        track=null
        first=null
        lastScan=-100L
    }

    fun observe(frame:Frame, now:Long):Platform? {
        if(now-last>100 && track!=null)reset()
        val old=track
        if(old==null && now-lastScan<60)return null
        lastScan=now
        return accept(frame,now,detector.locate(frame,old?.center))
    }

    fun accept(frame:Frame,now:Long,p:V?):Platform? {
        if(now-last>120 && track!=null)reset()
        val old=track
        if(p==null){
            if(old==null || now-last !in 0L..90L || old.confidence<.8)return null
            // Do not feed an extrapolation back as a measurement or learn turns from it.
            val predicted=old.center+V(old.velocity,old.vy)*((now-last)*.001)
            return old.copy(center=predicted,confidence=.5,reversed=false)
        }
        val tile=frame.width*558.0/706/20
        val dt=(now-last).coerceAtLeast(1)
        val initial=first
        if(initial==null || old==null || (p-old.center).length()>tile*(.45+dt*.027)) {
            reset()
            first=p
            last=now
            horizontal.begin(p.x,now)
            vertical.begin(p.y,now)
            track=Platform(++serial,p,V(tile*4,tile),0.0,.3,null,null,null,false)
            return null
        }
        last=now
        val tx=horizontal.advance(p.x,now,tile*.19)
        val ty=vertical.advance(p.y,now,tile*.19)
        if(horizontal.direction==0 && vertical.direction==0){
            track=old.copy(center=p)
            return null
        }
        val center=V(if(horizontal.direction==0)initial.x else p.x,
            if(vertical.direction==0)initial.y else p.y)
        val delta=(center-old.center)*(1000.0/dt)
        fun speed(v:Double,prior:Double,turn:Boolean)=if(turn || old.confidence<.8)v else prior*.66+v*.34
        return old.copy(center=center,velocity=speed(delta.x,old.velocity,tx),vy=speed(delta.y,old.vy,ty),
            low=horizontal.low,high=horizontal.high,periodMs=horizontal.period,
            lowY=vertical.low,highY=vertical.high,periodY=vertical.period,
            confidence=.95,reversed=tx||ty).also { track=it }
    }
}

/** Independent collision policy for observed rigid bodies. */
fun interface BodySolver {
    fun solve(scene: Scene, body: Platform?, ray: Ray, reflections: Int): Trace
}

object Instantaneous : BodySolver {
    override fun solve(scene:Scene,body:Platform?,ray:Ray,reflections:Int):Trace {
        if(body==null)return Ricochet.trace(scene,ray,reflections)
        return Ricochet.trace(scene.copy(edges=scene.edges+body.edges()),body.launch(ray),reflections)
    }
}
