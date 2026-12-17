package dev.ricochet.analysis

import dev.ricochet.core.*
import kotlin.math.*

/** Solve time of contact in each body's translating frame. Reflections use the
 * world-space face normal; neither platform velocity nor gravity changes speed. */
class Flight(private val scene:Scene,private val player:Platform?,private val other:Platform?,
             private val targets:List<Target>) : FlightField {
    // Approximate speed from successive impact times, in analysis pixels per second.
    private val speed=1180.0*scene.width/706.0
    private val surfaces=listOfNotNull(player,other).map{body->
        val v=V(body.velocity,body.vy)
        val dt=if(body.low!=null && body.high!=null && abs(v.x)>1)
            ((if(v.x>0)body.high else body.low)-body.center.x)/v.x else Double.POSITIVE_INFINITY
        Surface(body.edges(),v,dt.coerceAtLeast(0.0))
    }
    private data class Surface(val edges:List<Edge>,val velocity:V,val turn:Double)

    fun solve(ray:Ray,limit:Int):Trace =
        Ricochet.trace(scene,player?.launch(ray) ?: ray,limit,field=this)

    override fun nearest(origin:V,direction:V,travelled:Double,limit:Double):Contact? {
        val time=travelled/speed
        var best=limit
        var result:Contact?=null
        for(s in surfaces){
            // A learned horizontal reversal splits the swept segment into two intervals.
            for(pass in 0..1){
                if(pass==1 && time+best/speed<=s.turn)break
                if(pass==0 && time>=s.turn)continue
                val velocity=if(pass==0)s.velocity else V(-s.velocity.x,s.velocity.y)
                val displacement=if(pass==0)velocity*time else
                    s.velocity*s.turn+velocity*(time-s.turn)
                val relative=direction-velocity*(1.0/speed)
                for(edge in s.edges){
                    val det=relative.cross(edge.delta)
                    if(det>=-1e-10)continue
                    val q=edge.a+displacement-origin
                    val d=q.cross(edge.delta)/det
                    if(d<=1e-5 || d>=best)continue
                    val arrival=time+d/speed
                    if((arrival>s.turn)!=(pass==1))continue
                    val u=q.cross(relative)/det
                    if(u !in -1e-7..1.0000001)continue
                    best=d
                    result=Contact(d,edge.normal*(-1.0))
                }
            }
        }
        for(i in targets.indices){
            val t=targets[i]
            val offset=origin-t.center-t.velocity*time
            val relative=direction-t.velocity*(1.0/speed)
            val a=relative.dot(relative)
            val b=offset.dot(relative)
            val c=offset.dot(offset)-t.radius*t.radius
            val discriminant=b*b-a*c
            if(discriminant<0 || a<1e-9)continue
            val d=(-b-sqrt(discriminant))/a
            if(d<=1e-5 || d>=best)continue
            val arrival=time+d/speed
            if(t.velocity.length()>1.0){
                val next=t.center+t.velocity*arrival
                if(arrival>.65 || next.x !in scene.width*.12..scene.width*.88 ||
                    next.y !in scene.height*.12..scene.height*.81)continue
            }
            best=d
            result=Contact(d,null,i)
        }
        return result
    }
}

fun Decision.renderScene(scene:Scene):Scene {
    if(platform==null && companionBody==null)return scene
    return scene.copy(edges=scene.edges+platform?.edges().orEmpty()+companionBody?.edges().orEmpty())
}
