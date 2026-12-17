import dev.ricochet.analysis.*
import dev.ricochet.core.*
import dev.ricochet.dump.*
import java.io.File
import javax.imageio.ImageIO
import java.io.RandomAccessFile
import java.util.concurrent.Executor

private fun read(file:File):Frame {
    val im=ImageIO.read(file)
    return Frame(im.width,im.height,im.getRGB(0,0,im.width,im.height,null,0,im.width))
}

private fun roundTrip(out:File) {
    val input=read(File("app/src/main/assets/level1.jpg"))
    val stamp=Stamp(1,0,1000,3000)
    val events=mutableListOf<Event>()
    val engine=FrameAnalyzer(EventSink{events.add(it)})
    checkNotNull(engine.analyze(input,stamp,6)?.decision?.trace)
    val pending=mutableListOf<Runnable>()
    val delayed=FrameAnalyzer(EventSink{events.add(it)},Executor{pending.add(it)})
    delayed.analyze(input,stamp,6)
    delayed.reset(stamp,"resize")
    pending.single().run()
    check(delayed.analyze(input,stamp.copy(id=2,us=11_111),6)==null)
    check(events.any{it.kind==Kind.MAP_RESULT && it.note=="stale"})
    Journal(out).use{writer->
        events.forEach(writer::accept)
        for(i in 2L..280) {
            val s=Stamp(i,i*11111,i*11111000,i*11111000+123)
            writer.accept(VideoSample(s,0,s.us).event())
        }
        writer.accept(Event(Stamp(281,3_200_000),Kind.FINISH))
    }
    val replay=Replay()
    val decoded=mutableListOf<Event>()
    check(Records.read(out){replay.register(it);decoded.add(it)})
    check(decoded.size==events.size+280)
    check(decoded.filter{it.kind==Kind.ENCODED}.all{VideoSample.from(it).ptsUs==it.stamp.us})
    check(replay.compare(decoded.first{it.kind==Kind.ANALYSIS && it.decision?.trace!=null})==0.0)
    val limited=mutableListOf<Event>()
    check(Records.read(out,2_000_000,2_100_000){limited.add(it)})
    check(limited.filter{it.kind==Kind.ENCODED}==decoded.filter{it.kind==Kind.ENCODED && it.stamp.us in 2_000_000..2_100_000})
    RandomAccessFile(File(out,"events.bin"),"rw").use{it.setLength(it.length()-5)}
    val recovered=mutableListOf<Event>()
    check(!Records.read(out){recovered.add(it)})
    check(recovered.size in 100 until decoded.size && recovered.last().stamp.us>1_000_000)
    println("Replay, time lookup, torn tail recovery, stale map rejection passed")
}

private fun moving(dir:File, out:File) {
    val files=dir.listFiles()!!.filter{it.extension=="jpg"}.sorted()
    check(files.size>=733)
    val journal=Journal(out)
    var turns=0;var shots=0;var latched=0;var tracked=0;var models=0
    var first:Decision?=null
    var matches=0
    var changes=0
    var previous:Scene?=null
    val fusion=GridFusion()
    val analyzer=FrameAnalyzer(EventSink{event->
        journal.accept(event)
        when(event.kind) {
            Kind.MODEL->models++
            Kind.TURN->turns++
            Kind.SHOT->{shots++;if(event.decision!=null)latched++;if(shots==1)first=event.decision}
            else->Unit
        }
    })
    journal.use {
        for((i,file) in files.withIndex()) {
            val frame=read(file)
            val time=i*50_000L
            val stamp=Stamp(i+1L,time,time*1000,time*1000+123)
            it.accept(Event(stamp,Kind.CAPTURE))
            it.accept(VideoSample(stamp,0,time).event())
            val result=analyzer.analyze(frame,stamp,6)
            if(!GridScene.matches(frame))continue
            matches++
            val p=result?.decision?.platform ?: continue
            tracked++
            if(i%4==0 || i in 22..34){
                val map=GridScene.build(frame,fusion,ignore=p.mask)
                if(map!=previous)changes++
                previous=map
            }
            if(i==150 || i==700){
                check(p.periodMs in 3450L..3750L)
                check(p.low!! in 141.0..155.0 && p.high!! in 549.0..565.0)
            }
        }
        it.accept(Event(Stamp(734,36_650_000),Kind.FINISH))
    }
    val replay=Replay()
    var paths=0
    check(Records.read(out){e->
        replay.register(e)
        if(e.decision?.trace!=null){paths++;check(replay.compare(e)==0.0)}
    })
    println("tracked=$tracked/$matches changes=$changes models=$models turns=$turns shots=$shots latched=$latched paths=$paths bytes=${out.walk().sumOf{it.length()}}")
    check(tracked>matches*.9 && changes<12 && turns>=16)
    check(shots==12 && latched>=10 && paths>300)
    val d=checkNotNull(first)
    val path=checkNotNull(d.trace)
    check(kotlin.math.abs(path.points[1].y-d.platform!!.top)<1.0)
    check(path.points[2].y<path.points[1].y)
}

private fun transitions(dir:File) {
    val starts=mutableListOf<Int>()
    val ends=mutableListOf<Int>()
    val engine=FrameAnalyzer(EventSink { e->
        if(e.kind==Kind.TRANSITION) {
            (if(e.note=="enter")starts else ends).add(e.stamp.id.toInt())
        }
        if(starts.size>ends.size)check(e.kind!=Kind.MAP_REQUEST && e.decision?.trace==null)
    })
    val files=dir.listFiles()!!.filter{it.extension=="jpg"}.sorted()
    files.forEachIndexed{i,file->engine.analyze(read(file),Stamp(i.toLong(),i*100_000L),6)}
    println("Transition windows $starts to $ends")
    check(starts.size==2 && ends.size==2)
    check(starts[0] in 12..20 && starts[1] in 81..90)
    check(ends[0] in 24..31 && ends[1] in 93..102)
}

fun main(args:Array<String>) {
    val output=File("build/checks").apply{mkdirs()}
    roundTrip(output.resolve("io").apply{mkdirs()})
    System.getProperty("transitions")?.let{transitions(File(it))}
    args.firstOrNull()?.let{moving(File(it),output.resolve("level185").apply{mkdirs()})}
}
