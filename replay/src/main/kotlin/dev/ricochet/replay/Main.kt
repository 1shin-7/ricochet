package dev.ricochet.replay

import dev.ricochet.analysis.*
import dev.ricochet.dump.*
import java.io.File
import java.io.InputStream
import java.util.zip.ZipFile

private fun readArchive(file:File, consume:(Event)->Unit):Boolean {
    if(file.isDirectory)return Records.read(file,emit=consume)
    return ZipFile(file).use { zip ->
        fun scan(name:String)=zip.getInputStream(requireNotNull(zip.getEntry(name))).use{Records.scan(it,emit=consume)}
        val scenes=scan("scenes.bin")
        scan("events.bin") && scenes
    }
}

fun main(args:Array<String>){
    require(args.isNotEmpty()){"replay <session.zip|folder> [frameId] [output-directory]"}
    val file=File(args[0])
    val frame=args.getOrNull(1)?.toLong()
    val out=args.getOrNull(2)?.let{File(it).apply{mkdirs()}}
    val replay=Replay()
    var total=0
    var traces=0
    var failures=0
    var gaps=0
    var finished=false
    var sample:VideoSample?=null
    val valid=readArchive(file){e->
        total++
        replay.register(e)
        if(e.kind==Kind.GAP || e.kind==Kind.FAILURE)gaps++
        if(e.kind==Kind.FINISH)finished=true
        if(e.stamp.id==frame){
            println(e)
            if(e.kind==Kind.ENCODED)sample=VideoSample.from(e)
        }
        val error=replay.compare(e)
        if(error!=null) {
            traces++
            if(error>1e-8){
                failures++
                println("frame=${e.stamp.id} source=${e.source} model=${e.model} maxError=$error")
            }
        }
    }
    println("events=$total traces=$traces differences=$failures gaps=$gaps closed=$finished intact=$valid")
    if(out!=null){
        val s=requireNotNull(sample){"No encoded sample for this frame"}
        val name="video/"+s.part.toString().padStart(4,'0')+".mp4"
        fun extract(input:InputStream){
            val segment=File.createTempFile("ricochet-", ".mp4",out)
            try {
            segment.outputStream().use{input.copyTo(it)}
            val dest=File(out,"frame-$frame.png")
            val process=ProcessBuilder("ffmpeg","-nostdin","-v","error","-n","-i",segment.absolutePath,"-ss",
                (s.ptsUs/1e6).toString(),"-frames:v","1",dest.absolutePath)
                .redirectError(ProcessBuilder.Redirect.INHERIT).start()
            process.outputStream.close()
            check(process.waitFor()==0 && dest.length()>0)
            } finally { segment.delete() }
        }
        if(file.isDirectory)File(file,name).inputStream().use(::extract)
        else ZipFile(file).use{zip->zip.getInputStream(zip.getEntry(name)).use(::extract)}
    }
    check(valid && finished && failures==0 && gaps==0){"Incomplete capture or replay divergence"}
}
