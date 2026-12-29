package dev.ricochet.demo.storage

import dev.ricochet.demo.localized
import dev.ricochet.demo.R

import android.content.Context
import android.graphics.Bitmap
import android.os.Build
import android.util.AtomicFile
import dev.ricochet.analysis.*
import dev.ricochet.platform.capture.*
import dev.ricochet.framework.Descriptor
import dev.ricochet.core.Frame
import dev.ricochet.dump.Journal
import org.json.JSONObject
import java.io.*
import java.util.UUID
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import java.util.zip.CRC32
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlin.concurrent.thread

data class Recording(
    val dir:File, val title:String, val created:Long, val durationUs:Long,
    val bytes:Long, val status:String, val format:String, val failure:String
) {
    val id get()=dir.name
    val active get()=id in DumpStore.open
}

class DumpStore(context:Context) {
    private val root=context.applicationContext.filesDir.resolve("dumps").apply{mkdirs()}
    companion object {
        internal val open=java.util.concurrent.ConcurrentHashMap.newKeySet<String>()
    }

    private fun metadata(dir:File)=AtomicFile(dir.resolve("manifest.json"))
    private fun read(dir:File)=JSONObject(String(metadata(dir).readFully(),Charsets.UTF_8))

    internal fun save(dir:File,json:JSONObject) {
        val file=metadata(dir)
        val output=file.startWrite()
        try {
            output.write(json.toString(2).toByteArray())
            file.finishWrite(output)
        }catch(e:Exception){file.failWrite(output);throw e}
    }

    fun list():List<Recording> = root.listFiles().orEmpty().filter { it.isDirectory }.map { dir ->
        val meta=runCatching{read(dir)}.getOrDefault(JSONObject())
        val live=dir.name in open
        val status=if(live)localized(R.string.recording) else if(meta.optString("status")=="complete")localized(R.string.complete) else localized(R.string.incomplete)
        Recording(dir,meta.optString("title",dir.name),meta.optLong("created",dir.lastModified()),
            meta.optLong("durationUs"),dir.walk().filter{it.isFile}.sumOf{it.length()},status,
            meta.optString("format"),meta.optString("failure"))
    }.sortedByDescending { it.created }

    private fun editable(item:Recording) {
        check(item.dir.parentFile==root && item.dir.exists() && !item.active){localized(R.string.recording_in_use_or_deleted)}
    }
    fun rename(item:Recording,name:String){
        editable(item)
        require(name.isNotBlank() && name.length<=96)
        val json=runCatching{read(item.dir)}.getOrDefault(JSONObject())
        save(item.dir,json.put("title",name.trim()))
    }
    fun delete(item:Recording){
        editable(item)
        check(item.dir.deleteRecursively()){localized(R.string.delete_failed)}
    }
    fun export(item:Recording,output:OutputStream) {
        editable(item)
        ZipOutputStream(output.buffered()).use { zip ->
            val buffer=ByteArray(128*1024)
            for(file in item.dir.walk().filter{it.isFile}){
                val crc=CRC32()
                file.inputStream().use{input->
                    while(true){
                        val n=input.read(buffer)
                        if(n<0)break
                        crc.update(buffer,0,n)
                    }
                }
                val entry=ZipEntry(file.relativeTo(item.dir).invariantSeparatorsPath).apply{
                    method=ZipEntry.STORED
                    size=file.length()
                    this.crc=crc.value
                }
                zip.putNextEntry(entry)
                file.inputStream().use{it.copyTo(zip,buffer.size)}
                zip.closeEntry()
            }
        }
    }

    fun create(format:String,settings:String,version:String,reserve:Long,spec:Descriptor,onError:(String)->Unit):DumpWriter {
        check(root.usableSpace>reserve+16L*1024*1024){localized(R.string.not_enough_free_space)}
        val dir=root.resolve(UUID.randomUUID().toString())
        check(dir.resolve("video").mkdirs())
        val now=System.currentTimeMillis()
        val title=java.text.SimpleDateFormat("yyyy-MM-dd HH.mm.ss",java.util.Locale.ROOT).format(java.util.Date(now))
        val meta=JSONObject().put("schema",4).put("version",version).put("algorithm",spec.algorithm)
            .put("game",spec.id.game).put("feature",spec.id.feature).put("resources",spec.resources)
            .put("overlayMayBePresent",true)
            .put("created",now).put("title",title).put("status","recording")
            .put("format",format).put("options",settings).put("audio",false)
            .put("device",Build.MANUFACTURER+" "+Build.MODEL).put("sdk",Build.VERSION.SDK_INT)
        save(dir,meta)
        open.add(dir.name)
        return DumpWriter(dir,reserve,onError){end,reason->
            try {
                meta.put("durationUs",end.us).put("lastFrame",end.id)
                    .put("status",if(reason==null)"complete" else "partial").put("failure",reason)
                save(dir,meta)
            }finally{open.remove(dir.name)}
        }
    }
}

class DumpWriter internal constructor(
    val dir:File, private val reserve:Long, private val onError:(String)->Unit,
    private val finalizeManifest:(Stamp,String?)->Unit
):EventSink,RecordingSink {
    override fun record(time:Stamp,type:StreamEvent,note:String,part:Int,pts:Long) {
        accept(Event(time,Kind.valueOf(type.name),note,source=pts,model=part.toLong()))
    }
    private val queue=ArrayBlockingQueue<Event>(2048)
    private val error=AtomicReference<String?>()
    private val ending=AtomicBoolean()
    private val incomplete=AtomicReference<String?>()
    private val still=AtomicReference<Pair<Stamp,Frame>?>()
    private var snapshots=0
    @Volatile private var last=Stamp(0,0)
    @Volatile var logBytes=0L
        private set
    override val failure get()=error.get()
    override val files get()=dir.resolve("video")

    override fun accept(event:Event) {
        if(ending.get())return
        if(event.kind==Kind.CAPTURE)last=event.stamp
        if(event.kind==Kind.FAILURE)incomplete.compareAndSet(null,event.note)
        if(!queue.offer(event))fail(localized(R.string.log_overflow, event.stamp.id))
    }
    override fun fail(reason:String){
        if(error.compareAndSet(null,reason))onError(reason)
    }
    fun snapshot(at:Stamp,frame:Frame){
        if(snapshots>=2 || still.get()!=null || ending.get())return
        still.set(at to frame.copy(pixels=frame.pixels.copyOf()))
        snapshots++
    }
    private fun writeStill(journal:Journal) {
        val (at,frame)=still.getAndSet(null) ?: return
        val image=Bitmap.createBitmap(frame.pixels,frame.width,frame.height,Bitmap.Config.ARGB_8888)
        val file=dir.resolve("frame-${at.id}.png")
        try{file.outputStream().buffered().use{check(image.compress(Bitmap.CompressFormat.PNG,100,it))}}
        finally{image.recycle()}
        journal.accept(Event(at,Kind.SNAPSHOT,file.name))
    }
    private fun thumbnail() {
        val video=files.resolve("0000.mp4")
        if(!video.exists())return
        val source=android.media.MediaMetadataRetriever()
        try {
            source.setDataSource(video.path)
            val frame=source.getFrameAtTime(1_000_000) ?: return
            val small=Bitmap.createScaledBitmap(frame,160,160*frame.height/frame.width,true)
            @Suppress("DEPRECATION")
            dir.resolve("thumbnail.webp").outputStream().use{small.compress(Bitmap.CompressFormat.WEBP,76,it)}
            small.recycle()
            frame.recycle()
        }finally{source.release()}
    }
    private val worker=thread(name="dump-journal"){
        try {
            Journal(dir).use { journal->
                var checkAt=0L
                while(!ending.get() || queue.isNotEmpty()){
                    val event=queue.poll(80,java.util.concurrent.TimeUnit.MILLISECONDS)
                    if(event!=null)journal.accept(event)
                    writeStill(journal)
                    if(last.us>=checkAt){
                        checkAt=last.us+1_000_000
                        logBytes=dir.listFiles().orEmpty().sumOf{it.length()}
                        if(dir.usableSpace<reserve)fail(localized(R.string.storage_full))
                    }
                }
                writeStill(journal)
                if(last.id==0L)fail(localized(R.string.no_video_frames_captured))
                error.get()?.let{journal.accept(Event(last,Kind.FAILURE,it))}
                journal.accept(Event(last,Kind.FINISH,error.get() ?: incomplete.get() ?: "complete"))
            }
        }catch(e:Exception){fail(e.message ?: localized(R.string.could_not_write_log))}
        finally{
            runCatching{thumbnail()}
            runCatching{finalizeManifest(last,error.get() ?: incomplete.get())}.onFailure{fail(localized(R.string.could_not_write_manifest))}
        }
    }
    override fun finish() {
        ending.set(true)
        worker.join()
    }
}
