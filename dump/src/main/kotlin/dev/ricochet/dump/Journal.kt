package dev.ricochet.dump

import dev.ricochet.analysis.*
import dev.ricochet.core.*
import java.io.*
import java.util.zip.*

private fun DataOutputStream.delta(value:Long) {
    var n=(value shl 1) xor (value shr 63)
    while(n and -128L!=0L) {
        writeByte(n.toInt() or 128)
        n=n ushr 7
    }
    writeByte(n.toInt())
}
private fun DataInputStream.delta():Long {
    var n=0L
    for(i in 0..63 step 7){
        val b=readUnsignedByte()
        n=n or ((b and 127).toLong() shl i)
        if(b<128)return (n ushr 1) xor -(n and 1)
    }
    error("Invalid delta")
}
private fun DataOutputStream.point(p:V){writeDouble(p.x);writeDouble(p.y)}
private fun DataInputStream.point()=V(readDouble(),readDouble())
private fun DataOutputStream.ray(r:Ray?) {
    writeBoolean(r!=null)
    if(r!=null){point(r.origin);point(r.direction)}
}
private fun DataInputStream.ray()=if(readBoolean())Ray(point(),point()) else null

private fun DataOutputStream.body(body:Platform?) {
    writeBoolean(body!=null)
    body?.run {
        delta(id);point(center);point(size);writeDouble(velocity);writeDouble(confidence)
        writeDouble(low ?: Double.NaN);writeDouble(high ?: Double.NaN)
        delta(periodMs ?: -1L);writeBoolean(reversed)
        writeDouble(vy);writeDouble(lowY ?: Double.NaN);writeDouble(highY ?: Double.NaN);delta(periodY ?: -1)
    }
}
private fun DataOutputStream.decision(d:Decision) {
    ray(d.raw);ray(d.aim)
    body(d.platform)
    writeBoolean(d.trace!=null)
    d.trace?.run {
        writeByte(points.size)
        points.forEach {point(it)}
        writeByte(hits.size)
        hits.forEach {point(it.normal)}
        writeUTF(termination)
    }
    writeByte(d.limit);writeByte(d.ammo ?: -1)
    writeBoolean(d.anchor!=null);d.anchor?.let{point(it)}
    ray(d.coarse);delta(d.candidates.toLong());delta(d.inliers.toLong())
    writeShort(d.style.size);write(d.style)
    body(d.companionBody)
    writeBoolean(d.timed)
    delta(d.targets.size.toLong())
    for(t in d.targets){point(t.center);writeDouble(t.radius);point(t.velocity)}
    ray(d.suggestion?.ray)
    d.suggestion?.run{point(target);writeDouble(span);writeByte(bounces);writeByte(policy.ordinal)}
}
private fun DataInputStream.body(extended:Boolean):Platform? {
    if(!readBoolean())return null
    val p=Platform(delta(),point(),point(),readDouble(),readDouble(),
        readDouble().takeIf(Double::isFinite),readDouble().takeIf(Double::isFinite),
        delta().takeIf{it>=0},readBoolean())
    if(!extended)return p
    return p.copy(vy=readDouble(),lowY=readDouble().takeIf(Double::isFinite),
        highY=readDouble().takeIf(Double::isFinite),periodY=delta().takeIf{it>=0})
}
private fun DataInputStream.decision(extended:Boolean):Decision {
    val raw=ray();val aim=ray()
    val platform=body(extended)
    val path=if(readBoolean()){
        val points=List(readUnsignedByte()){point()}
        val hits=List(readUnsignedByte()){Hit(points[it+1],point())}
        Trace(points,hits,readUTF())
    }else null
    val base=Decision(raw,aim,platform,path,readUnsignedByte(),readByte().toInt().takeIf{it>=0},
        if(readBoolean())point() else null,ray(),delta().toInt(),delta().toInt(),
        ByteArray(readUnsignedShort()).also{readFully(it)})
    if(!extended)return base
    val other=body(true)
    val timed=readBoolean()
    val targets=List(delta().also{require(it in 0..256)}.toInt()){Target(point(),readDouble(),point())}
    val advice=ray()?.let{Suggestion(it,point(),readDouble(),readUnsignedByte(),AimPolicy.entries[readUnsignedByte()])}
    return base.copy(companionBody=other,timed=timed,targets=targets,suggestion=advice)
}

private const val LEGACY=0x52494301
private const val MAGIC=0x52494302
private const val MAX_BLOCK=8*1024*1024
private val ZERO=Stamp(0,0)
private fun DataOutputStream.encode(e:Event,previous:Stamp) {
    writeByte(e.kind.ordinal)
    val s=e.stamp
    delta(s.id-previous.id);delta(s.us-previous.us)
    delta(s.sourceNs-previous.sourceNs);delta(s.receivedNs-previous.receivedNs)
    delta(e.emittedNs-s.receivedNs)
    delta(e.source-s.id);delta(e.model);delta(e.durationUs)
    writeUTF(e.note)
    writeBoolean(e.decision!=null)
    e.decision?.let{decision(it)}
    if(e.kind==Kind.MODEL) {
        val sc=requireNotNull(e.scene)
        writeInt(sc.width);writeInt(sc.height);writeInt(sc.edges.size)
        sc.edges.forEach {point(it.a);point(it.b)}
    }
}
private fun DataInputStream.decode(prev:Stamp,extended:Boolean):Event {
    val kind=Kind.entries[readUnsignedByte()]
    val s=Stamp(prev.id+delta(),prev.us+delta(),prev.sourceNs+delta(),prev.receivedNs+delta())
    val emitted=s.receivedNs+delta()
    val source=s.id+delta();val model=delta();val cost=delta()
    val note=readUTF()
    val decision=if(readBoolean())decision(extended) else null
    val scene=if(kind==Kind.MODEL)Scene(readInt(),readInt(),
        List(readInt().also{require(it in 0..32768)}){Edge(point(),point())})else null
    return Event(s,kind,note,source,model,cost,decision,scene,emitted)
}

/** Each block resets its predictors and checksum. A torn tail does not invalidate prior blocks. */
internal class Blocks(file:File, private val index:DataOutputStream?=null):Closeable {
    private val target=DataOutputStream(BufferedOutputStream(file.outputStream()))
    private val raw=ByteArrayOutputStream(131072)
    private val buffer=DataOutputStream(raw)
    private var previous=ZERO
    private var count=0
    private var min=Long.MAX_VALUE
    private var max=0L
    private var offset=0L

    fun append(e:Event) {
        buffer.encode(e,previous)
        previous=e.stamp
        min=minOf(min,previous.us);max=maxOf(max,previous.us)
        count++
        if(max-min>=1_000_000 || raw.size()>=512*1024 || index==null)flush()
    }

    private fun flush(){
        if(count==0)return
        val compressed=ByteArrayOutputStream()
        val deflater=Deflater(Deflater.BEST_SPEED)
        try { DeflaterOutputStream(compressed,deflater).use { raw.writeTo(it) } }
        finally { deflater.end() }
        val bytes=compressed.toByteArray()
        target.writeInt(MAGIC);target.writeInt(bytes.size);target.writeInt(count)
        target.writeInt(CRC32().apply{update(bytes)}.value.toInt())
        target.write(bytes);target.flush()
        index?.apply{writeLong(min);writeLong(max);writeLong(offset);flush()}
        offset+=16+bytes.size
        count=0;previous=ZERO;min=Long.MAX_VALUE;max=0
        raw.reset()
    }
    override fun close(){
        try{flush()}finally{try{target.close()}finally{index?.close()}}
    }
}

class Journal(dir:File):EventSink,Closeable {
    private val events=Blocks(File(dir,"events.bin"),DataOutputStream(File(dir,"timeline.idx").outputStream()))
    private val scenes=Blocks(File(dir,"scenes.bin"))
    override fun accept(event:Event) {
        if(event.kind==Kind.MODEL)scenes.append(event) else events.append(event)
    }
    override fun close() {try{events.close()}finally{scenes.close()}}
}

object Records {
    fun scan(input:InputStream,blockLimit:Int=Int.MAX_VALUE,emit:(Event)->Unit):Boolean {
        val data=DataInputStream(BufferedInputStream(input))
        var remaining=blockLimit
        while(remaining-- > 0){
            val first=data.read()
            if(first<0)return true
            val block=try {
                val magic=(first shl 24) or (data.readUnsignedByte() shl 16) or data.readUnsignedShort()
                require(magic==MAGIC || magic==LEGACY){"Unknown dump format"}
                val size=data.readInt()
                val count=data.readInt()
                val crc=data.readInt()
                if(size !in 1..MAX_BLOCK || count !in 1..100000)return false
                val bytes=ByteArray(size)
                data.readFully(bytes)
                if(CRC32().apply{update(bytes)}.value.toInt()!=crc)return false
                DataInputStream(InflaterInputStream(bytes.inputStream())).use { stream ->
                    var prev=ZERO
                    List(count){stream.decode(prev,magic==MAGIC).also{prev=it.stamp}}
                }
            }catch(_:EOFException){return false}
            catch(_:ZipException){return false}
            block.forEach(emit)
        }
        return true
    }
    fun read(dir:File, fromUs:Long=0, toUs:Long=Long.MAX_VALUE, emit:(Event)->Unit):Boolean {
        val models=File(dir,"scenes.bin")
        val log=File(dir,"events.bin")
        if(!models.exists() || !log.exists())return false
        val ok=models.inputStream().use{scan(it,emit=emit)}
        return readEvents(dir,fromUs,toUs,emit) && ok
    }

    internal fun readEvents(dir:File,fromUs:Long,toUs:Long,emit:(Event)->Unit):Boolean {
        val log=File(dir,"events.bin")
        if(!log.exists())return false
        val idx=File(dir,"timeline.idx")
        val stream=log.inputStream()
        return stream.use { file ->
            var limit=Int.MAX_VALUE
            if((fromUs>0 || toUs!=Long.MAX_VALUE) && idx.exists())DataInputStream(idx.inputStream().buffered()).use{input->
                var first=-1
                var n=0
                while(input.available()>=24){
                    val start=input.readLong()
                    val end=input.readLong()
                    val offset=input.readLong()
                    if(end>=fromUs && first<0){file.channel.position(offset);first=n}
                    if(start<=toUs && first>=0)limit=n-first+1
                    n++
                }
            }
            scan(file,limit){if(it.stamp.us in fromUs..toUs)emit(it)}
        }
    }
}
