package dev.ricochet.framework.diagnostics

import dev.ricochet.framework.FrameTime
import java.io.*
import java.util.zip.*

private val ZERO=FrameTime(0,0)
private const val MAX_BLOCK=8*1024*1024

interface RecordCodec<T> {
    val magic:Int
    fun supports(version:Int):Boolean
    fun time(item:T):FrameTime
    fun write(out:DataOutputStream,item:T,prev:FrameTime)
    fun read(input:DataInputStream,prev:FrameTime,version:Int):T
}

/** Each block resets its predictors and checksum. A torn tail does not invalidate prior blocks. */
class BlockWriter<T>(file:File,private val codec:RecordCodec<T>, private val index:DataOutputStream?=null):Closeable {
    private val target=DataOutputStream(BufferedOutputStream(file.outputStream()))
    private val raw=ByteArrayOutputStream(131072)
    private val buffer=DataOutputStream(raw)
    private var previous=ZERO
    private var count=0
    private var min=Long.MAX_VALUE
    private var max=0L
    private var offset=0L

    fun append(e:T) {
        codec.write(buffer,e,previous)
        previous=codec.time(e)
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
        target.writeInt(codec.magic);target.writeInt(bytes.size);target.writeInt(count)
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

fun <T> scanBlocks(input:InputStream,codec:RecordCodec<T>,blockLimit:Int=Int.MAX_VALUE,emit:(T)->Unit):Boolean {
    val data=DataInputStream(BufferedInputStream(input))
    var remaining=blockLimit
    while(remaining-- > 0){
        val first=data.read()
        if(first<0)return true
        val block=try {
            val magic=(first shl 24) or (data.readUnsignedByte() shl 16) or data.readUnsignedShort()
            require(codec.supports(magic)){"Unknown dump format"}
            val size=data.readInt()
            val count=data.readInt()
            val crc=data.readInt()
            if(size !in 1..MAX_BLOCK || count !in 1..100000)return false
            val bytes=ByteArray(size)
            data.readFully(bytes)
            if(CRC32().apply{update(bytes)}.value.toInt()!=crc)return false
            DataInputStream(InflaterInputStream(bytes.inputStream())).use { stream ->
                var prev=ZERO
                List(count){codec.read(stream,prev,magic).also{prev=codec.time(it)}}
            }
        }catch(_:EOFException){return false}
        catch(_:ZipException){return false}
        block.forEach(emit)
    }
    return true
}
