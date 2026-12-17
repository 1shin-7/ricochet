package dev.ricochet.analysis

import dev.ricochet.core.*
import kotlin.math.*

data class Platform(
    val id: Long, val center: V, val size: V, val velocity: Double,
    val confidence: Double, val low: Double?, val high: Double?, val periodMs: Long?,
    val reversed: Boolean
) {
    val top get() = center.y-size.y/2
    val mask get() = Bounds(center.x-size.x*.62, top-size.y*5, center.x+size.x*.62, top+size.y*1.45)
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
        val minY=search?.minus(step*2) ?: (h*.13).toInt()
        val maxY=search?.plus(step*2) ?: (h*.76).toInt()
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
                if(start<0 || (x-end<tile*.56 && x<right-1))continue
                val span=end-start
                val cx=(end+start)/2
                start=-1
                if(span.toDouble() !in tile*3.53..tile*4.25)continue
                fun solid(row:Int):Boolean {
                    var n=0
                    for(k in -3..3)if(orange(cx+(k*tile*.52).toInt(),row))n++
                    return n>=4
                }
                if(!solid(y))continue
                var t=y
                var b=y
                while(t>y-tile*1.3 && solid(t-1))t--
                while(b<y+tile*1.3 && solid(b+1))b++
                if((b-t).toDouble() !in tile*.78..tile*1.25 || solid(b+step))continue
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

class PlatformTracker(private val detector:PlatformDetector=BrickStrip) {
    private var track:Platform?=null
    private var first:V?=null
    private var last=0L
    private var lastScan=-100L
    private var direction=0
    private var extreme=0.0
    private var extremeAt=0L
    private val turns=LongArray(2)
    private var serial=0L

    fun reset() {
        track=null
        first=null
        lastScan=-100L
        direction=0
        turns.fill(0)
    }

    fun observe(frame:Frame, now:Long):Platform? {
        if(now-last>100 && track!=null)reset()
        val old=track
        if(old==null && now-lastScan<60)return null
        lastScan=now
        val p=detector.locate(frame,old?.center)
        if(p==null)return old?.takeIf { now-last<=48 && it.confidence>=.8 }?.copy(confidence=.5,reversed=false)
        val tile=frame.width*558.0/706/20
        val dt=(now-last).coerceAtLeast(1)
        val initial=first
        if(initial==null || old==null || abs(p.y-initial.y)>tile*.33 ||
            abs(p.x-old.center.x)>tile*(.45+dt*.027)) {
            reset()
            first=p
            last=now
            extreme=p.x
            extremeAt=now
            track=Platform(++serial,p,V(tile*4,tile),0.0,.3,null,null,null,false)
            return null
        }
        last=now
        val delta=p.x-old.center.x
        if(direction==0 && abs(p.x-initial.x)<tile*.19){
            track=old.copy(center=p)
            return null
        }
        if(direction==0) direction=if(p.x>initial.x)1 else -1
        val reversed=(p.x-extreme)*direction < -tile*.19
        var next=old
        if(reversed) {
            val side=if(direction>0)1 else 0
            val previous=turns[side]
            next=old.copy(low=if(side==0)extreme else old.low, high=if(side==1)extreme else old.high,
                periodMs=if(previous>0)extremeAt-previous else old.periodMs)
            turns[side]=extremeAt
            direction = -direction
        }
        if(reversed || (p.x-extreme)*direction>0) {
            extreme=p.x
            extremeAt=now
        }
        val speed=delta*1000/dt
        val velocity=if(reversed || old.confidence<.8)speed else old.velocity*.66+speed*.34
        return next.copy(center=V(p.x,initial.y),velocity=velocity,confidence=.95,reversed=reversed).also { track=it }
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
