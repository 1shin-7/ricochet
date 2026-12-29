package dev.ricochet.replay

import dev.ricochet.analysis.Event
import dev.ricochet.analysis.Kind
import dev.ricochet.dump.Records
import dev.ricochet.session.NativeTrace
import java.io.File
import java.util.zip.ZipFile

private fun readArchive(file: File, consume: (Event) -> Unit): Boolean {
    if (file.isDirectory) return Records.read(file, emit = consume)
    return ZipFile(file).use { zip ->
        fun scan(name: String): Boolean {
            val entry = zip.entries().asSequence().single { it.name.substringAfterLast('/') == name }
            return zip.getInputStream(entry).buffered().use { Records.scan(it, emit = consume) }
        }
        scan("scenes.bin") && scan("events.bin")
    }
}

internal data class ReplaySummary(
    val events: Int,
    val traces: Int,
    val shots: Int,
    val tracedShots: Int,
    val gaps: Int,
    val failures: Int,
    val closed: Boolean,
    val intact: Boolean,
    val maxError: Double,
    val firstMismatch: Long?
) {
    fun requireConsistent(file: File) {
        check(intact && closed && traces > 0 && failures == 0 && firstMismatch == null) { "${file.name} $this" }
    }
}

internal fun replayCapture(file: File, observe: (Event) -> Unit = {}): ReplaySummary {
    val replay = NativeTrace.replay()
    var total = 0
    var traces = 0
    var shots = 0
    var tracedShots = 0
    var gaps = 0
    var failures = 0
    var closed = false
    var maximum = 0.0
    var mismatch: Long? = null
    val intact = readArchive(file) { event ->
        total++
        observe(event)
        replay.register(event)
        when (event.kind) {
            Kind.SHOT -> shots++
            Kind.FINISH -> closed = true
            Kind.GAP -> gaps++
            Kind.FAILURE -> failures++
            else -> Unit
        }
        replay.compare(event)?.let { error ->
            if (!error.isFinite() || error > 1e-8) {
                if (mismatch == null) mismatch = event.stamp.id
            }
            maximum = maxOf(maximum, error)
            traces++
            if (event.kind == Kind.SHOT) tracedShots++
        }
    }
    return ReplaySummary(total, traces, shots, tracedShots, gaps, failures, closed, intact, maximum, mismatch)
}
