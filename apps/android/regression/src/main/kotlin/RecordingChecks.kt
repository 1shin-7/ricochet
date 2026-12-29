import dev.ricochet.analysis.*
import dev.ricochet.core.*
import dev.ricochet.dump.*
import dev.ricochet.session.NativeTrace
import java.io.File
import java.io.RandomAccessFile

internal fun checkRecording(root: File) {
    indexedAndInterruptedRecording(root.resolve("indexed").apply { mkdirs() })
    missingVideoFrame(root.resolve("missing").apply { mkdirs() })
    jitteredVideoCadence()
}

private fun indexedAndInterruptedRecording(dir: File) {
    val samples = List(8) { i ->
        VideoSample(Stamp(i + 1L, i * 400_000L), i / 4, i % 4 * 400_000L + 1700)
    }
    Journal(dir).use { log ->
        samples.forEach { log.accept(it.event()) }
        log.accept(Event(Stamp(9, 3_200_000), Kind.FINISH))
    }
    val window = mutableListOf<VideoSample>()
    check(Records.read(dir, 1_200_000, 1_600_000) { window += VideoSample.from(it) })
    check(window == samples.subList(3, 5))

    // The last block contains only FINISH. Both complete video blocks must survive.
    RandomAccessFile(dir.resolve("events.bin"), "rw").use { it.setLength(it.length() - 5) }
    val recovered = mutableListOf<VideoSample>()
    check(!Records.read(dir) { recovered += VideoSample.from(it) })
    check(recovered == samples)
}

private fun missingVideoFrame(out: File) {
    val segment=out.resolve("video").apply{mkdirs()}.resolve("0000.mp4")
    if(!segment.exists())segment.createNewFile()
    Journal(out).use { log ->
        val shot=Stamp(5,3_005_000)
        log.accept(VideoSample(Stamp(1,0),0,0).event())
        val diagonal=Edge(V(1.0,1.0),V(10.0,10.0))
        log.accept(Event(Stamp(1,0),Kind.MODEL,model=1,scene=Scene(12,12,listOf(diagonal))))
        log.accept(Event(shot,Kind.SHOT))
        log.accept(VideoSample(Stamp(8,6_008_000),0,6_008_000).event())
        log.accept(VideoSample(Stamp(9,6_018_000),1,0).event())
        log.accept(Event(Stamp(10,6_028_000),Kind.FINISH))
    }
    val t=Timeline(out, NativeTrace.replay())
    check(t.closed && t.intact && t.issues==1 && t.samples.size==2)
    val model=t.events(1L).single{it.kind==Kind.MODEL}
    check(t.replay.scene(model)?.edges?.single()?.b==V(10.0,10.0))
    check(t.samples[t.nearest(5)].stamp.id==8L) { "The closest picture is the later one" }
    check(t.events(5L).single().kind==Kind.SHOT)
    check(t.events(9L).single().stamp.us==6_018_000L)
    check(t.samples[t.atTime(3_005_000)].stamp.id==8L)
    check(t.samples[t.atTime(100_000)].stamp.id==1L)
}

private fun jitteredVideoCadence() {
    val cadence = VideoCadence(90)
    val frames = (0L until 900).map { it * 1_000_000 / 90 + it % 2 * 2_000 }
    val kept = frames.filter(cadence::accept)
    check(kept == frames) { "90 Hz jitter retained ${kept.size} of ${frames.size}" }
    val fast = VideoCadence(90)
    val selected = (0L until 1200).map { it * 1_000_000 / 120 }.filter(fast::accept)
    check(selected.size in 899..901 && selected.zipWithNext().all { (a,b) -> b-a in 8_333..16_667 })
    check(fast.accept(30_000_000) && !fast.accept(30_000_001))
}
