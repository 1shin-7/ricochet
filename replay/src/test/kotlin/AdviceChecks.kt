import dev.ricochet.analysis.*
import dev.ricochet.core.*
import dev.ricochet.dump.*
import java.io.File
import java.util.concurrent.Executor
import kotlin.math.abs

fun adviceChecks(dir:File){
    val empty=Scene(706,1536,emptyList())
    val launch=V(250.0,450.0)
    val far=Target(V(250.0,720.0),40.0)
    val near=Target(V(385.0,450.0),8.0)
    val request=AimRequest(empty,launch,null,null,listOf(near,far),0,AimPolicy.TOLERANCE)
    val wide=checkNotNull(WindowAdvisor.suggest(request))
    val close=checkNotNull(WindowAdvisor.suggest(request.copy(policy=AimPolicy.NEAREST)))
    check(wide.target==far.center && close.target==near.center && wide.span>close.span)
    check(close.ray.direction.x>.999 && wide.ray.direction.y>.999)
    val blocked=empty.copy(edges=listOf(Edge(V(345.0,550.0),V(345.0,350.0))))
    check(WindowAdvisor.suggest(request.copy(scene=blocked,targets=listOf(near)))==null)
    val line=Ray(launch,V(1.0,0.0))
    val first=Flight(empty,null,null,listOf(near,near.copy(center=V(500.0,450.0)))).solve(line,5)
    check(abs(first.points.last().x-377)<1e-5 && first.hits.isEmpty())
    val moving=near.copy(velocity=V(0.0,220.0))
    val intercept=checkNotNull(WindowAdvisor.suggest(request.copy(targets=listOf(moving))))
    check(intercept.ray.direction.y in .17.. .21)
    val body=Platform(5,V(460.0,450.0),V(100.0,24.0),-118.0,.9,null,null,null,false)
    val hit=Flight(empty,null,body,emptyList()).solve(line,0)
    check(abs(hit.points.last().x-(250+160/1.1))<1e-5)
    val jobs=mutableListOf<Runnable>()
    val g=Guidance(Executor{jobs.add(it)},WindowAdvisor,EventSink.NONE)
    check(g.update(Stamp(1,0),1,request)==null)
    g.clear()
    jobs.removeFirst().run()
    check(g.update(Stamp(2,30_000),2,request)==null)
    jobs.removeFirst().run()
    check(g.update(Stamp(3,40_000),2,request)?.ray?.direction?.y!!>.99)
    check(g.update(Stamp(4,50_000),2,request.copy(targets=listOf(near)))==null)
    val at=Stamp(4,50_000)
    val decision=Decision(line,line,null,hit,0,3,launch,null,1,1,companionBody=body,
        suggestion=wide,timed=true)
    Journal(dir.apply{mkdirs()}).use{
        it.accept(Event(at,Kind.MODEL,model=7,scene=empty))
        it.accept(Event(at,Kind.ANALYSIS,model=7,decision=decision))
    }
    val replay=Replay()
    var count=0
    check(Records.read(dir){e->
        replay.register(e)
        if(e.kind==Kind.ANALYSIS){
            count++
            check(replay.compare(e)==0.0 && e.decision!!.suggestion!!.ray.direction.y>.99)
        }
    })
    check(count==1)
    println("Angle seam, priority, obstruction, first target, intercept, swept carrier, stale sweep and replay passed")
}
