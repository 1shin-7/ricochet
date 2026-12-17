package dev.ricochet.core
import kotlin.math.*
import java.util.ArrayDeque

object ConstrainedFit {
    private data class Line(val n:V,val c:Double)
    fun fit(input:List<V>,samples:List<V>,step:Double):List<V>{
        if(input.size<3)return input
        val poly=input.toMutableList()
        // Remove redundant vertices before snapping; adjacent collinear supporting lines
        // otherwise have no unique intersection and would invalidate the entire contour.
        var changed=true
        while(changed&&poly.size>3){changed=false
            for(i in poly.indices){val a=poly[(i+poly.size-1)%poly.size];val b=poly[i];val c=poly[(i+1)%poly.size]
                val u=(b-a).unit();val v=(c-b).unit();val delta=c-a
                if(u.dot(v)>.94&&delta.length()>0&&abs((b-a).cross(delta.unit()))<=step*2.5){poly.removeAt(i);changed=true;break}
            }
        }
        val lines=poly.indices.map{i->
            val a=poly[i];val b=poly[(i+1)%poly.size];val delta=b-a;val len=delta.length();if(len<1e-6)return poly
            val theta=atan2(delta.y,delta.x);val snap=round(theta/(PI/4))*PI/4
            val use=abs(theta-snap)<=PI/18&&len>=3*step
            val d=if(use)V(cos(snap),sin(snap))else delta.unit();val n=V(-d.y,d.x);val raw=delta.unit()
            val offsets=if(use)samples.asSequence().filter{p->val t=(p-a).dot(raw);t in (len*.12)..(len*.88)&&abs((p-a).cross(raw))<=step*2}.map{it.dot(n)}.sorted().toList()else emptyList()
            Line(n,if(offsets.size>=3)offsets[offsets.size/2]else ((a+b)*.5).dot(n))
        }
        val fitted=poly.indices.map{i->val a=lines[(i+lines.size-1)%lines.size];val b=lines[i];val det=a.n.cross(b.n);if(abs(det)<1e-6)return input
            val p=V((a.c*b.n.y-a.n.y*b.c)/det,(a.n.x*b.c-a.c*b.n.x)/det);if((p-poly[i]).length()>step*3.5)return input;p}
        if(fitted.indices.any{i->(fitted[(i+1)%fitted.size]-fitted[i]).dot(poly[(i+1)%poly.size]-poly[i])<=0})return input
        return fitted
    }
}
class SceneFusion(private val capacity:Int=3){
    init{require(capacity in 1..9)}
    private val history=ArrayDeque<BooleanArray>();private var w=0;private var h=0
    var generation=0L;private set
    fun reset(){history.clear();generation++}
    fun merge(width:Int,height:Int,mask:BooleanArray):BooleanArray{
        require(mask.size==width*height)
        if(w!=width||h!=height){reset();w=width;h=height}
        val prev=history.lastOrNull();if(prev!=null&&mask.indices.count{mask[it]!=prev[it]}>mask.size*.12)reset()
        history.addLast(mask.copyOf());while(history.size>capacity)history.removeFirst()
        if(history.size<3)return mask
        return BooleanArray(mask.size){i->history.count{it[i]}>history.size/2}
    }
}
data class LatchedShot(val timeMs:Long,val ray:Ray,val trace:Trace)
class ShotLatch(private val lifetimeMs:Long=2400,private val maxAimAgeMs:Long=250){
    private var previousAmmo:Int?=null;private var previousAim:Ray?=null;private var aimTime=0L
    private val active=ArrayDeque<LatchedShot>()
    fun reset(){previousAmmo=null;previousAim=null;active.clear()}
    fun update(now:Long,ammo:Int?,aim:Ray?,scene:Scene,reflections:Int):List<LatchedShot>{
        while(active.isNotEmpty()&&now-active.first().timeMs>lifetimeMs)active.removeFirst()
        if(ammo!=null){val old=previousAmmo
            if(old!=null&&ammo>old){active.clear();previousAim=null}
            if(old!=null&&ammo==old-1){val ray=previousAim;if(ray!=null&&now-aimTime in 0..maxAimAgeMs)active.addLast(LatchedShot(now,ray,Ricochet.trace(scene,ray,reflections)))}
            previousAmmo=ammo
        }
        if(aim!=null){previousAim=aim;aimTime=now}
        return active.toList()
    }
}
fun ammoCount(f:Frame):Int?{
    if(f.height.toDouble()/f.width !in 2.05..2.3)return null
    var count=0;var seen=0
    for(i in 0..5){val cx=(468+35*i)*f.width/706.0;val cy=1461*f.height/1536.0;val rx=12*f.width/706.0;val ry=22*f.height/1536.0
        var gold=0;var dark=0;var total=0
        for(y in (cy-ry).toInt()..(cy+ry).toInt())for(x in (cx-rx).toInt()..(cx+rx).toInt()){
            if(x !in 0 until f.width||y !in 0 until f.height)continue
            val c=f.pixels[y*f.width+x];val r=c ushr 16 and 255;val g=c ushr 8 and 255;val b=c and 255;total++
            if(r>175&&g>105&&r>b*1.5&&g>b*1.2)gold++
            if(r<70&&g<75&&b<95)dark++
        }
        if(gold>total*.12){count++;seen++}else if(dark>total*.15)seen++
    };return if(seen==6)count else null
}
