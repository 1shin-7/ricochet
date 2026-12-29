package dev.ricochet.replay

import dev.ricochet.analysis.Kind
import dev.ricochet.dump.VideoSample
import java.io.File
import java.io.InputStream
import java.util.zip.ZipFile

fun main(args: Array<String>) {
    require(args.size in 1..3) { "replay <session.zip|folder> [frameId] [output-directory]" }
    val file = File(args[0])
    val frame = args.getOrNull(1)?.toLong()
    var sample: VideoSample? = null
    val summary = replayCapture(file) { event ->
        if (event.stamp.id == frame) {
            println(event)
            if (event.kind == Kind.ENCODED) sample = VideoSample.from(event)
        }
    }
    println(summary)
    args.getOrNull(2)?.let { folder ->
        val encoded = requireNotNull(sample) { "No encoded sample for this frame" }
        extractFrame(file, encoded, File(folder))
    }
    summary.requireConsistent(file)
    check(summary.gaps == 0) { "Incomplete capture: ${summary.gaps} gaps" }
}

private fun extractFrame(file: File, sample: VideoSample, out: File) {
    val name = "video/" + sample.part.toString().padStart(4, '0') + ".mp4"
    val dest = File(out, "frame-${sample.stamp.id}.png")
    out.mkdirs()
    fun extract(input: InputStream) {
        val segment = File.createTempFile("ricochet-", ".mp4", out)
        try {
            segment.outputStream().use { input.copyTo(it) }
            val process = ProcessBuilder(
                "ffmpeg", "-nostdin", "-v", "error", "-n", "-i", segment.absolutePath,
                "-ss", (sample.ptsUs / 1e6).toString(), "-frames:v", "1", dest.absolutePath
            ).redirectError(ProcessBuilder.Redirect.INHERIT).start()
            process.outputStream.close()
            check(process.waitFor() == 0 && dest.length() > 0)
        } finally {
            segment.delete()
        }
    }
    if (file.isDirectory) {
        File(file, name).inputStream().use(::extract)
    } else {
        ZipFile(file).use { zip ->
            val entry = zip.entries().asSequence().single { it.name == name || it.name.endsWith("/$name") }
            zip.getInputStream(entry).use(::extract)
        }
    }
}
