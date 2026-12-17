import dev.ricochet.analysis.*
import dev.ricochet.core.*
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.Executors
import kotlin.system.measureNanoTime

private fun clip(name:String, sample:(Int,Frame)->Unit) {
    val decoder=ProcessBuilder("ffmpeg","-nostdin","-v","error","-i","app/src/main/assets/$name.mp4",
        "-vf","fps=20","-f","rawvideo","-pix_fmt","bgra","-").redirectError(ProcessBuilder.Redirect.INHERIT).start()
    val frame=Frame(706,1536,IntArray(706*1536))
    val bytes=ByteArray(frame.pixels.size*4)
    val buf=ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).asIntBuffer()
    try {
        decoder.inputStream.buffered().use{input->
            var i=0
            while(input.readNBytes(bytes,0,bytes.size)==bytes.size){
                buf.rewind()
                buf.get(frame.pixels)
                sample(i++,frame)
            }
            check(i>=60)
        }
        check(decoder.waitFor()==0)
    }finally{decoder.destroy()}
}

fun labChecks(){
    var both=0
    val positions=mutableListOf<Pair<V,V>>()
    val a=PlatformTracker()
    val b=PlatformTracker(idBase=10000)
    val engine=FrameAnalyzer()
    var duoAdvice=0
    var confirmedMoving=0
    val missed=mutableListOf<Int>()
    clip("duo"){i,f->
        val enemies=StandingEnemies.find(f)
        val player=a.observe(f,i*50L)
        val enemy=b.accept(f,i*50L,EnemyStrip.locate(f,enemies))
        val d=engine.analyze(f,Stamp(i+1L,i*50_000L),6,policy=AimPolicy.TOLERANCE)?.decision
        if(d?.suggestion!=null && d.platform!=null && d.companionBody!=null){
            duoAdvice++
            val v=d.targets.first().velocity
            if(v.length()>100.0)confirmedMoving++
        }
        if(i in 2..48 && (player==null || enemy==null)){
            missed.add(i)
            println("Lost #$i player=${player?.center} enemy=${enemy?.center} detected=${enemies.firstOrNull()?.center}")
        }
        if(i in 2..48 && player!=null && enemy!=null){
            both++
            positions.add(player.center to enemy.center)
        }
    }
    var alive=0
    clip("shelf"){i,f->
        val targets=StandingEnemies.find(f)
        if(targets.size==1 && targets.first().center.y>1040)alive++
    }
    var dual=0
    clip("shuttle"){_,f->if(StandingEnemies.find(f).size==2)dual++}
    println("Tracked together=$both missing=$missed survivor=$alive static pair=$dual moving advice=$confirmedMoving/$duoAdvice")
    check(confirmedMoving>0)
    check(both>=45 && alive>=105 && dual>=195)
    check(positions.minOf{it.first.x}<395 && positions.maxOf{it.first.x}>550)
    check(positions.maxOf{it.second.y}-positions.minOf{it.second.y}>200)
    val pool=Executors.newSingleThreadExecutor()
    try {
        val direct=FrameAnalyzer()
        val assisted=FrameAnalyzer(advice=pool)
        val baseline=mutableListOf<Long>()
        val enabled=mutableListOf<Long>()
        var offered=0
        var confirmed=0
        clip("slopes"){i,f->
            val at=Stamp(i+1L,i*50_000L)
            fun plain(){baseline+=measureNanoTime{direct.analyze(f,at,5)}}
            fun guided(){
                var prediction:Prediction?
                enabled+=measureNanoTime{prediction=assisted.analyze(f,at,5,policy=AimPolicy.TOLERANCE)}
                pool.submit{}.get()
                val p=prediction ?: return
                val d=p.decision
                val advice=d.suggestion ?: return
                offered++
                val flight=Flight(p.scene,d.platform,d.companionBody,d.targets)
                val endpoint=flight.solve(advice.ray,5).points.last()
                if(d.targets.any{(it.center-endpoint).length()<=it.radius+.1})confirmed++
            }
            if(i%2==0){plain();guided()}else{guided();plain()}
        }
        fun summary(samples:List<Long>):String {
            val ms=samples.drop(10).sorted().map{it/1e6}
            return "p50=${ms[ms.size/2]} p95=${ms[(ms.size*.95).toInt()]} ms"
        }
        println("Slopes recommendations $offered confirmed=$confirmed plain ${summary(baseline)} guided ${summary(enabled)}")
        check(offered>20 && confirmed==offered)
    }finally{pool.shutdown()}
}
