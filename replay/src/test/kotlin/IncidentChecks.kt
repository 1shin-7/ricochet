import dev.ricochet.analysis.*
import dev.ricochet.core.*
import dev.ricochet.dump.*
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.zip.ZipFile
import javax.imageio.ImageIO
import kotlin.math.abs

private fun Scene.verticalHit(x: Double) =
    Ricochet.trace(this, Ray(V(x, 559.0), V(0.0, 1.0)), 1).points[1].y

fun cornerCrossing() {
    // Only a tenth of a pixel separates two rays on opposite sides of an open shelf end.
    val scene=Scene(706,1537,listOf(Edge(V(80.0,600.0),V(350.0,600.0)),
        Edge(V(80.0,1200.0),V(620.0,1200.0))))
    val guard=CornerGuard()
    fun predict(x:Double,us:Long):Selection {
        val ray=Ray(V(300.0,200.0),V(x-300,400.0).unit())
        return guard.choose(scene,ray,Ricochet.trace(scene,ray,1),us,1)
    }
    val first=predict(349.95,0)
    val noise=predict(350.05,11_111)
    check(first.trace.points[1].y<601 && noise.trace.points[1].y<601){"One-frame shelf flicker"}
    check(Ricochet.trace(scene,noise.ray,1)==noise.trace)
    val through=predict(350.05,22_222)
    check(through.trace.points[1].y>1199){"A stable open-side ray must pass"}
    check(predict(330.0,33_333).trace.points[1].y<601)
    check(predict(370.0,44_444).trace.points[1].y>1199)
    println("Corner jitter, sustained gap and deliberate turn passed")
}

fun occludedStrip() {
    val w=706
    val h=1537
    fun frame(glow:Boolean):Frame {
        val pixels=IntArray(w*h){i->
            val x=i%w
            val y=i/w
            when {
                glow && x in 285..397 && y in 610..619 -> 0xffffdc30.toInt()
                x !in 74..631 || y !in 183..1242 -> 0xffac5933.toInt()
                y in 601..628 && x !in 381..491 -> 0xffac5933.toInt()
                else -> 0xff96bcde.toInt()
            }
        }
        return Frame(w,h,pixels)
    }
    val fusion=GridFusion()
    val obscured=frame(true)
    val clean=frame(false)
    repeat(3){GridScene.build(obscured,fusion)}
    val after=checkNotNull(GridScene.build(clean,fusion))
    check(after.verticalHit(362.0) in 600.0..602.0 && after.verticalHit(396.0)>1200) {
        "Uncovered brick and real gap: ${after.verticalHit(362.0)} / ${after.verticalHit(396.0)}"
    }
    repeat(4) {
        val next=checkNotNull(GridScene.build(obscured,fusion))
        check(next.verticalHit(362.0)<602 && next.verticalHit(396.0)>1200)
    }
    // An entirely hidden tile has no material evidence until the guide moves away.
    val hidden=frame(false)
    for(y in 601..628)for(x in 353..380)hidden.pixels[y*w+x]=0xffffdc30.toInt()
    val initial=GridFusion()
    val gate=SceneGate()
    val hiddenProbe=GridScene.probe(hidden)
    repeat(3){n->
        GridScene.build(hidden,initial){report->gate.committed(n*100L,hiddenProbe,report.pending)}
    }
    val probe=GridScene.probe(clean)
    check(gate.shouldBuild(400L,probe))
    val subset=gate.resample()
    check(subset.size==1 && subset.single()==19*20+10)
    val rebuilt=checkNotNull(GridScene.build(clean,initial,only=subset){report->
        gate.committed(400L,probe,report.pending,subset)
    })
    check(rebuilt.verticalHit(365.0)<602 && rebuilt.verticalHit(395.0)>1200)
    check(!gate.shouldBuild(650L,probe))
    val anchor=V(360.0,550.0)
    for(y in listOf(596.0,610.0,645.0)){
        val ray=Ray(V(360.0,y),V(0.0,1.0))
        val launch=checkNotNull(LaunchResolver.resolve(rebuilt,ray,anchor))
        check(Ricochet.trace(rebuilt,launch,1).points[1].y in 600.0..602.0)
    }
    val open=Ray(V(395.0,640.0),V(0.0,1.0))
    val through=checkNotNull(LaunchResolver.resolve(rebuilt,open,V(395.0,550.0)))
    check(Ricochet.trace(rebuilt,through,1).points[1].y>1200)
    val buried=Ray(V(360.0,610.0),V(0.0,1.0))
    check(LaunchResolver.resolve(rebuilt,buried,null)==null)
    println("Single-cell resampling, buried and beyond-wall origins passed")
    println("Occluded one-tile shelf and real opening passed")
}

/** Decode only selected samples from the original phone capture using their logged PTS. */
private class PhoneCapture(val zip:ZipFile, expected:Int=7328, frames:Int=10882) {
    val video=mutableListOf<VideoSample>()
    val events=mutableListOf<Event>()
    init {
        val replay=Replay()
        var paths=0
        for(name in listOf("scenes.bin","events.bin"))zip.getInputStream(zip.getEntry(name)).use { stream ->
            check(Records.scan(stream){e->
                replay.register(e)
                if(e.kind==Kind.ENCODED)video.add(VideoSample.from(e))
                if(e.kind in setOf(Kind.MAP_REQUEST,Kind.SHOT,Kind.DRAW,Kind.ANALYSIS,Kind.GRID))events.add(e)
                replay.compare(e)?.let{error->check(error==0.0);paths++}
            })
        }
        check(paths==expected && video.size==frames){"Unexpected phone capture"}
        println("Old dump: $paths exact replays, ${video.size} encoded frames")
    }
    fun snapshot(id:Int):Frame {
        val img=zip.getInputStream(zip.getEntry("frame-$id.png")).use{ImageIO.read(it)}
        return Frame(img.width,img.height,img.getRGB(0,0,img.width,img.height,null,0,img.width))
    }
    fun frames(from:Long,to:Long,consume:(Stamp,Frame)->Unit) {
        val samples=video.filter{it.stamp.us in from..to}
        val first=samples.first()
        check(samples.last().part==first.part)
        val entry=zip.getEntry("video/"+first.part.toString().padStart(4,'0')+".mp4")
        val tmp=File.createTempFile("ricochet-",".mp4")
        try {
            zip.getInputStream(entry).use{src->tmp.outputStream().use{src.copyTo(it)}}
            val decoder=ProcessBuilder("ffmpeg","-nostdin","-v","error","-ss",
                (maxOf(0L,first.ptsUs-250)/1e6).toString(),"-i",tmp.path,"-an",
                "-vf","scale=706:1537:flags=bilinear","-fps_mode","passthrough",
                "-frames:v",samples.size.toString(),"-enc_time_base","1:1000000","-pix_fmt","bgra","-f","rawvideo","-")
                .redirectError(ProcessBuilder.Redirect.INHERIT).start()
            try {
                decoder.inputStream.buffered().use{input->
                    val bytes=ByteArray(706*1537*4)
                    val buf=ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).asIntBuffer()
                    val f=Frame(706,1537,IntArray(706*1537))
                    for(s in samples){
                        check(input.readNBytes(bytes,0,bytes.size)==bytes.size)
                        buf.rewind()
                        buf.get(f.pixels)
                        consume(s.stamp,f)
                    }
                }
                check(decoder.waitFor()==0)
            }finally{decoder.destroy()}
        }finally{tmp.delete()}
    }
}

fun obstructionChecks(file:File) = ZipFile(file).use{zip->
    val capture=PhoneCapture(zip,4798,6024)
    val shot=capture.events.single{it.kind==Kind.SHOT && it.stamp.id==2965L}.decision!!
    fun window(start:Long, fusion:GridFusion):Scene {
        var scene:Scene?=null
        capture.frames(start,start+110_000){_,f->scene=GridScene.build(f,fusion)}
        return checkNotNull(scene)
    }
    val state=GridFusion()
    val clean=window(3_000_000,state)
    fun hits(scene:Scene)=Ricochet.trace(scene,shot.aim!!,shot.limit).points
    val reference=hits(clean)
    check(abs(reference[2].y-935.91)<1 && reference[3].x<450 && reference[3].y<630)
    val covered=hits(window(51_700_000,state))
    val ceiling=window(94_510_000,state)
    fun up(sc:Scene,x:Double)=Ricochet.trace(sc,Ray(V(x,300.0),V(0.0,-1.0)),0).points.last().y
    val holes=(0..19).count{val x=74+(it+.5)*27.9;abs(up(ceiling,x)-up(clean,x))>1}
    val foot=Ricochet.trace(ceiling,Ray(V(440.0,1135.0),V(0.0,1.0)),0).points.last()
    val cold=window(21_273_000,GridFusion())
    val floating=Ricochet.trace(cold,Ray(V(480.0,980.0),V(0.0,1.0)),0).points.last()
    val offset=(covered.last()-reference.last()).length()
    val votes=GridFusion()
    votes.update(IntArray(12){15})
    var resolved=15
    var observed=0
    for(e in capture.events.filter { it.kind==Kind.GRID && it.stamp.us in 41_600_000..42_110_000 }) {
        val parts=e.note.split(" ").firstOrNull{it.startsWith("635:")}?.substringAfter(':')?.split('/') ?: continue
        val cells=IntArray(12){15}
        cells[0]=parts[0].removePrefix("?").toInt()
        if(cells[0]==12)observed++
        val glow=DoubleArray(12)
        glow[0]=parts[2].toDouble()/100
        val usable=DoubleArray(12){1.0}
        usable[0]=parts[3].toDouble()/100
        resolved=votes.update(cells,glow,usable)[0]
    }
    println("Obstruction #2965 mask=$resolved offset=$offset ceiling holes=$holes foot=$foot cold=$floating")
    check(observed>=3 && resolved==15 && offset<1 && holes==0 && abs(foot.y-1159.11)<1 && abs(floating.y-1159.11)<1)
}

fun incidentChecks(file:File) = ZipFile(file).use{zip->
    val capture=PhoneCapture(zip)
    val failures=mutableListOf<String>()
    val first=GridScene.build(capture.snapshot(1146))!!
    if(first.verticalHit(373.0)>602)failures.add("snapshot #1146 missed shelf end")
    val engine=FrameAnalyzer()
    var recovered:Scene?=null
    capture.frames(16_994_500,18_780_000){s,f->engine.analyze(f,s,5)?.let{recovered=it.scene}}
    val map=checkNotNull(recovered)
    val shots=capture.events.filter{it.kind==Kind.SHOT && it.model==1L}
    val firstShot=shots.single{it.stamp.id==1533L}
    val firstBounce=Ricochet.trace(map,firstShot.decision!!.aim!!,5).points[1]
    check((firstBounce-V(374.28,601.11)).length()<1.0)
    val thirdShot=shots.single{it.stamp.id==2383L}
    val secondBounce=Ricochet.trace(map,thirdShot.decision!!.aim!!,5).points[2]
    check((secondBounce-V(377.43,601.11)).length()<1.0)
    val fourth=shots.single{it.stamp.id==3148L}
    val p=Ricochet.trace(map,fourth.decision!!.aim!!,5).points[4]
    if(abs(p.x-368.86)>1 || abs(p.y-601.11)>1)failures.add("#3148 fourth hit $p")
    val final=FrameAnalyzer()
    var shelf:Scene?=null
    capture.frames(129_874_000,130_420_000){s,f->final.analyze(f,s,5)?.let{shelf=it.scene}}
    val gap=(0..14).count{checkNotNull(shelf).verticalHit(74+(it+.5)*27.9)>602}
    if(gap>0)failures.add("last level $gap missing tiles")
    val heights=mutableListOf<Double>()
    capture.frames(137_800_000,138_999_999){s,f->
        val result=final.analyze(f,s,5)
        if(s.us>=138_000_000)result?.decision?.trace?.points?.get(1)?.let{heights.add(it.y)}
    }
    val flips=heights.zipWithNext().count{(a,b)->abs(a-b)>300}
    val wrong=heights.count{it !in 600.0..602.0}
    println("Decoded 138-139 s: ${heights.size} traces, $wrong wrong first hits, $flips switches")
    if(heights.size!=84 || wrong!=0)failures.add("unstable near-wall launch")
    val drawn=capture.events.filter{it.kind==Kind.DRAW}.map{it.stamp.id}.toSet()
    val original=capture.events.filter{it.kind==Kind.ANALYSIS && it.stamp.id in drawn &&
        it.stamp.us in 138_000_000L until 139_000_000L && it.decision?.trace!=null}
    val platformScene=checkNotNull(shelf)
    check(original.size==66)
    for(e in original){
        val d=checkNotNull(e.decision)
        val ray=checkNotNull(LaunchResolver.resolve(platformScene,checkNotNull(d.aim),d.anchor))
        val hit=Ricochet.trace(platformScene,ray,d.limit).points[1]
        check(hit.y in 600.0..602.0){"Missed source frame ${e.stamp.id}: $hit"}
    }
    println("Original 66 drawn rays all hit the supporting shelf")
    val latched=capture.events.single{it.kind==Kind.SHOT && it.stamp.id==11190L}.decision!!
    val corrected=checkNotNull(LaunchResolver.resolve(platformScene,latched.aim!!,latched.anchor))
    val firstHit=Ricochet.trace(platformScene,corrected,latched.limit).points[1]
    check((firstHit-V(205.11,601.11)).length()<1.0)
    check(failures.isEmpty()){failures.joinToString()}
    println("First and last shelves, fourth bounce and near-wall launch passed")
    if(java.lang.Boolean.getBoolean("fullCapture"))fullCapture(capture)
}

private fun fullCapture(capture:PhoneCapture) {
    val output=File("build/checks/phone").apply{mkdirs()}
    val counts=mutableMapOf<Kind,Int>()
    var missed=0
    var decoded=0
    var firstHits=0
    Journal(output).use { writer->
        val analyzer=FrameAnalyzer(EventSink{e->
            counts[e.kind]=(counts[e.kind] ?: 0)+1
            writer.accept(e)
        })
        for(part in capture.video.groupBy{it.part}.values){
            capture.frames(part.first().stamp.us,part.last().stamp.us){s,f->
                decoded++
                val result=analyzer.analyze(f,s,5)
                val trace=result?.decision?.trace
                if(trace!=null && trace.termination=="escaped")missed++
                if(s.us in 138_000_000L until 139_000_000L && trace!=null){
                    check(trace.points[1].y in 600.0..602.0)
                    firstHits++
                }
            }
        }
        writer.accept(Event(capture.video.last().stamp,Kind.FINISH))
    }
    val replay=Replay()
    var paths=0
    val restored=mutableMapOf<Kind,Int>()
    check(Records.read(output){event->
        replay.register(event)
        if(event.kind!=Kind.FINISH)restored[event.kind]=(restored[event.kind] ?: 0)+1
        replay.compare(event)?.let{check(it==0.0){"Diverged at ${event.stamp.id}"};paths++}
    })
    println("Full capture decoded=$decoded paths=$paths escaped=$missed firstHits=$firstHits events=$counts")
    check(decoded==capture.video.size && paths>6000 && firstHits==84)
    check(restored==counts && (restored[Kind.GRID] ?: 0)>0 && (restored[Kind.LAUNCH] ?: 0)>0)
}
