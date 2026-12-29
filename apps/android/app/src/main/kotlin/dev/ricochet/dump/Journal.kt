package dev.ricochet.dump

import dev.ricochet.analysis.*
import dev.ricochet.core.*
import java.io.*
import dev.ricochet.framework.diagnostics.*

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
private fun DataOutputStream.suggestion(value:Suggestion?) {
    ray(value?.ray)
    value?.run {
        point(target);writeDouble(span);writeByte(bounces);writeByte(policy.ordinal)
        writeByte(faces.size)
        for(face in faces){delta(face.edge.toLong());point(face.normal)}
    }
}
private fun DataInputStream.suggestion(v3:Boolean):Suggestion? {
    val r=ray() ?: return null
    val t=point()
    val width=readDouble()
    val count=readUnsignedByte()
    val policy=AimPolicy.entries[readUnsignedByte()]
    val faces=if(v3)List(readUnsignedByte()){Face(delta().toInt(),point())} else emptyList()
    return Suggestion(r,t,width,count,policy,faces)
}

private fun DataOutputStream.layer(trace:Trace?) {
    writeBoolean(trace!=null)
    trace?.let{
        writeByte(it.points.size)
        it.points.forEach(::point)
        writeByte(it.hits.size)
        it.hits.forEach { h->point(h.normal) }
        writeUTF(it.termination)
    }
}
private fun DataInputStream.layer():Trace? {
    if(!readBoolean())return null
    val points=List(readUnsignedByte()){point()}
    val hits=List(readUnsignedByte()){Hit(points[it+1],point())}
    return Trace(points,hits,readUTF())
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
    suggestion(d.suggestion)
    writeBoolean(d.release!=null)
    d.release?.run {
        point(center);point(start);point(end);point(size)
        delta(openUs);delta(closeUs);suggestion(advice);writeBoolean(ready)
    }
    delta(d.planId)
    writeBoolean(d.touchPoint!=null)
    d.touchPoint?.let(::point)
    layer(d.presented)
    delta(d.shotId)
    layer(d.shot)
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
private fun DataInputStream.decision(extended:Boolean,v3:Boolean):Decision {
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
    val advice=suggestion(v3)
    val release=if(v3 && readBoolean())ReleaseWindow(point(),point(),point(),point(),
        delta(),delta(),requireNotNull(suggestion(true)),readBoolean()) else null
    return base.copy(companionBody=other,timed=timed,targets=targets,suggestion=advice,release=release)
}

private const val LEGACY=0x52494301
private const val MOTION=0x52494302
private const val WINDOWS=0x52494303
private const val MAGIC=0x52494304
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
        writeBoolean(sc.calibration!=null)
        sc.calibration?.let{point(it.anchor);writeDouble(it.pitch)}
    }
}
private fun DataInputStream.decode(prev:Stamp,magic:Int):Event {
    val kind=Kind.entries[readUnsignedByte()]
    val s=Stamp(prev.id+delta(),prev.us+delta(),prev.sourceNs+delta(),prev.receivedNs+delta())
    val emitted=s.receivedNs+delta()
    val source=s.id+delta();val model=delta();val cost=delta()
    val note=readUTF()
    val decision=if(readBoolean()){
        val d=decision(magic!=LEGACY,magic>=WINDOWS)
        if(magic==MAGIC)d.copy(planId=delta(),touchPoint=if(readBoolean())point() else null,
            presented=layer(),shotId=delta(),shot=layer()) else d
    }else null
    val scene=if(kind==Kind.MODEL)Scene(readInt(),readInt(),
        List(readInt().also{require(it in 0..32768)}){Edge(point(),point())},
        if(magic==MAGIC && readBoolean())Calibration(point(),readDouble().also{require(it.isFinite() && it>0.0)}) else null)else null
    return Event(s,kind,note,source,model,cost,decision,scene,emitted)
}

private object EventCodec:RecordCodec<Event> {
    override val magic=MAGIC
    override fun supports(version:Int)=version in LEGACY..MAGIC
    override fun time(item:Event)=item.stamp
    override fun write(out:DataOutputStream,item:Event,prev:Stamp)=out.encode(item,prev)
    override fun read(input:DataInputStream,prev:Stamp,version:Int)=input.decode(prev,version)
}

class Journal(dir:File):EventSink,Closeable {
    private val events=BlockWriter(File(dir,"events.bin"),EventCodec,DataOutputStream(File(dir,"timeline.idx").outputStream()))
    private val scenes=BlockWriter(File(dir,"scenes.bin"),EventCodec)
    override fun accept(event:Event) {
        if(event.kind==Kind.MODEL)scenes.append(event) else events.append(event)
    }
    override fun close() {try{events.close()}finally{scenes.close()}}
}

object Records {
    fun readDecision(input:DataInputStream)=input.decision(true,true)
    fun scan(input:InputStream,blockLimit:Int=Int.MAX_VALUE,emit:(Event)->Unit)=
        scanBlocks(input,EventCodec,blockLimit,emit)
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
