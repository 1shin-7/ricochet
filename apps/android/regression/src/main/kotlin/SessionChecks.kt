import dev.ricochet.session.*
import dev.ricochet.replay.replayCapture
import dev.ricochet.analysis.*
import dev.ricochet.core.*
import dev.ricochet.dump.*
import java.io.File
import java.nio.ByteBuffer
import javax.imageio.ImageIO
import kotlin.math.abs

private fun nativeResourceFingerprint() {
    val memory=ByteBuffer.allocateDirect(34)
    val sentinel=0x5a.toByte()
    for(i in 0 until memory.capacity())memory.put(i,sentinel)
    val view=memory.position(1).limit(33).slice()
    memory.clear()
    check(Bridge.resources(view,31)<0)
    check((0 until memory.capacity()).all{memory[it]==sentinel})
    check(Bridge.resources(view,view.capacity())==32)
    check(memory[0]==sentinel && memory[33]==sentinel)
    val bytes=ByteArray(32)
    view.get(bytes)
    check(bytes.any{it!=sentinel} && bytes.any{it!=0.toByte()})
    val digest=Bridge.resourceDigest
    check(digest.hexToByteArray().contentEquals(bytes))
}

private fun nativePlayerAndTimeline(){
    val config=AnalysisConfig(5,true,AimPolicy.TOLERANCE)
    val course=Courses.all.single { it.key=="cross" }
    NativeSession(course=course.index).use { engine->
        val initial=engine.laboratory(config)
        val aimed=engine.laboratory(config,4,x=610.0,y=760.0)
        val next=engine.laboratory(config,1,300_000)
        check(next.cells===initial.cells && next.scene===initial.scene)
        check(abs(next.origin.x-aimed.origin.x)>10.0)
        for(s in listOf(aimed,next)){
            val r=checkNotNull(s.decision.aim)
            check(abs((V(610.0,760.0)-r.origin).cross(r.direction))<1e-5)
        }
        val fired=engine.laboratory(config,5)
        check(fired.flying && fired.frozen!=null)
        val moved=checkNotNull(engine.laboratory(config,1,40_000).projectile)
        check((moved-next.origin).length()>1)
        val before=engine.laboratory(config,2,100_000)
        check(!before.flying && before.trail.isEmpty())
    }
}

private fun paddedCaptureAndV4Replay(){
    val im=ImageIO.read(File("tests/data/lastwar/event_ricochet/windows/standard.png"))
    val w=im.width-2;val h=im.height-39;val stride=w*4+48
    val offset=13
    val bytes=ByteBuffer.allocateDirect(stride*h+offset)
    for(y in 0 until h){
        bytes.position(offset+y*stride)
        for(x in 0 until w)bytes.putInt((im.getRGB(x+1,y+38) shl 8) or 255)
    }
    bytes.flip().position(offset)
    val sink=mutableListOf<Event>()
    NativeSession(EventSink { sink+=it }).use{session->
        val config=AnalysisConfig(5,true,AimPolicy.TOLERANCE)
        val short=bytes.duplicate().apply { limit(limit()-4) }
        check(runCatching{session.frame(short,w,h,stride,4,Stamp(0,0),config)}.exceptionOrNull() is IllegalStateException)
        var last:Prediction?=null
        for(i in 1L..8)last=session.frame(bytes,w,h,stride,4,Stamp(i,i*16667),config)
        val d=checkNotNull(last?.decision)
        check(d.trace!!.points.size>1 && d.targets.size==2 && d.platform!=null)
        fun intercept(width:Int):V {
            val target=dev.ricochet.analysis.Target(V(750.0,600.0),22.0,V(-135.0,0.0))
            val ray=Ray(V(490.0,600.0),V(1.0,0.0))
            return NativeTrace.solve(checkNotNull(last).scene.copy(width=width,edges=emptyList()),
                null,null,listOf(target),ray,3).points.last()
        }
        val narrow=intercept(920)
        val wide=intercept(6400)
        check(narrow.x in 670.0..728.0 && (narrow-wide).length()<1e-6){"movingTargetIgnoresSideMargins $narrow, $wide"}
        check(sink.count{it.kind==Kind.MODEL}==1)
        val dir=File("apps/android/regression/build/checks/snapshot").apply{mkdirs()}
        Journal(dir).use { log->
            sink.forEach{log.accept(it)}
            log.accept(Event(Stamp(9,150000),Kind.SHOT,source=8,model=last.model,
                decision=d.copy(shot=d.trace,shotId=9,planId=12,touchPoint=V(350.0,320.0),presented=d.trace)))
            log.accept(Event(Stamp(10,166667),Kind.FINISH))
        }
        val result = replayCapture(dir) { event ->
            when (event.kind) {
                Kind.MODEL -> check(event.scene == last.scene)
                Kind.SHOT -> {
                    val shot = checkNotNull(event.decision)
                    check(shot.shot == d.trace && shot.presented == d.trace && shot.touchPoint == V(350.0, 320.0))
                }
                else -> Unit
            }
        }
        result.requireConsistent(dir)
        check(result.gaps == 0 && result.shots == 1 && result.tracedShots == 1)
    }
}

fun main() {
    nativeResourceFingerprint()
    nativePlayerAndTimeline()
    paddedCaptureAndV4Replay()
    checkRecording(File("apps/android/regression/build/checks"))
    println("JNI buffers, held aim, release, seek, journal recovery and video timeline passed")
}
