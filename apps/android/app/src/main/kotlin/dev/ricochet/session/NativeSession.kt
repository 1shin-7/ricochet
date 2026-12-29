package dev.ricochet.session

import dev.ricochet.core.*
import dev.ricochet.analysis.*
import dev.ricochet.dump.Records
import dev.ricochet.framework.FrameTime
import java.io.DataInputStream
import java.io.InputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.*

internal fun sessionMessage(english: String, chinese: String) =
    if (java.util.Locale.getDefault().language == "zh") chinese else english

const val MAX_REFLECTIONS = 5

data class AnalysisConfig(val limit:Int,val adaptive:Boolean=true,val policy:AimPolicy?=null,
                          val priority:BouncePriority=BouncePriority.FEWER,val positions:Boolean=true){
    val flags get()=limit.coerceIn(0,MAX_REFLECTIONS) or (if(policy!=null)32 else 0) or
        (if(policy==AimPolicy.NEAREST)64 else 0) or (priority.ordinal shl 7) or (if(positions)512 else 0)
}

internal class BufferInput(val buffer:ByteBuffer):InputStream(){
    override fun read()=if(buffer.hasRemaining())buffer.get().toInt() and 255 else -1
    override fun read(dst:ByteArray,off:Int,len:Int):Int{
        if(len==0)return 0
        if(!buffer.hasRemaining())return -1
        val n=minOf(buffer.remaining(),len)
        buffer.get(dst,off,n)
        return n
    }
    override fun available()=buffer.remaining()
}
internal fun DataInputStream.point()=V(readDouble(),readDouble())
internal fun DataInputStream.trace():Trace?{
    if(!readBoolean())return null
    val points=List(readUnsignedByte()){point()}
    val hits=List(readUnsignedByte()){Hit(points[it+1],point())}
    return Trace(points,hits,readUTF())
}

class NativeSession(private val sink:EventSink=EventSink.NONE,private val live:Boolean=false,
                    private val course:Int=-1): java.io.Closeable {
    private var handle=Bridge.create(course,live).also{check(it!=0L){sessionMessage("Could not create analysis session", "创建分析会话失败")}}
    private val output=ByteBuffer.allocateDirect(512*1024)
    private val reader=DataInputStream(BufferInput(output))
    private var staging:ByteBuffer?=null
    private var scene:Scene?=null
    private var revision=0L
    private var cells=ByteArray(0)
    private var last:Event?=null
    private var lastId=-1L
    private var lastPlan=0L
    private var previous:Decision?=null
    override fun close(){
        if(handle!=0L)Bridge.destroy(handle)
        handle=0
        scene=null
        staging=null
    }
    fun reset(at:Stamp,reason:String){
        invoke(command=9)
        scene=null;last=null;previous=null;lastPlan=0;lastId=-1
        sink.accept(Event(at,Kind.RESET,reason))
    }
    private fun invoke(input:ByteBuffer?=null,w:Int=0,h:Int=0,stride:Int=0,step:Int=0,
        id:Long=0,us:Long=0,age:Long=-1,flags:Int=0,command:Int=0,x:Double=0.0,y:Double=0.0){
        check(handle!=0L){sessionMessage("Analysis session closed", "分析会话已关闭")}
        output.clear()
        val size=Bridge.step(handle,input,input?.remaining() ?: 0,w,h,stride,step,id,us,age,flags,command,x,y,output,output.capacity())
        check(size in 0..output.capacity()){sessionMessage("Unsupported frame or data format", "共享分析核心拒绝了帧或数据格式")}
        output.limit(size)
    }
    private fun decode(at:Stamp):Decision?=with(reader){
        check(readInt()==0x52435001){sessionMessage("Analysis API version mismatch", "分析接口版本不匹配")}
        if(!readBoolean())return null
        val model=readLong()
        if(readBoolean()){
            val width=readInt();val height=readInt()
            val edges=List(readInt().also{require(it in 0..32768)}){Edge(point(),point())}
            val calibration=if(readBoolean())Calibration(point(),readDouble()) else null
            scene=Scene(width,height,edges,calibration);revision=model
            last=null
            if(course>=0)cells=ByteArray(840).also{readFully(it)}
            if(sink!==EventSink.NONE)sink.accept(Event(at,Kind.MODEL,model=model,scene=scene))
        }
        check(revision==model && scene!=null)
        val d=Records.readDecision(this)
        val plan=readLong()
        val touch=if(readBoolean())point() else null
        if(sink!==EventSink.NONE&&lastPlan!=plan){
            sink.accept(Event(at,Kind.ADVICE,if(plan==0L)"plan cleared $lastPlan" else "locked $plan",model=model))
        }
        lastPlan=plan
        d.copy(planId=plan,touchPoint=touch,presented=trace())
    }
    fun laboratory(config:AnalysisConfig,operation:Int=0,us:Long=0,x:Double=0.0,y:Double=0.0):LabState{
        require(course>=0)
        invoke(us=us,flags=config.flags,command=operation,x=x,y=y)
        val d=checkNotNull(decode(Stamp(0,us)))
        return with(reader){
            val time=readLong();val duration=readLong();val period=readLong()
            val complete=readBoolean();val flying=readBoolean()
            val error=readDouble().takeIf(Double::isFinite)
            val projectile=if(readBoolean())point() else null
            val frozen=trace()
            val trail=List(readInt().also{require(it in 0..256)}){Trail(readLong(),point())}
            val hit=readInt().takeIf{it>=0}
            check(available()==0)
            LabState(time,duration,period,complete,flying,error,projectile,frozen,trail,hit,cells,checkNotNull(scene),d)
        }
    }

    fun process(frame:Frame,time:FrameTime,config:AnalysisConfig):Prediction?{
        val bytes=frame.width*frame.height*4
        val b=staging?.takeIf{it.capacity()>=bytes} ?: ByteBuffer.allocateDirect(bytes)
            .order(ByteOrder.LITTLE_ENDIAN).also{staging=it}
        b.clear();b.limit(bytes);b.asIntBuffer().put(frame.pixels,0,bytes/4)
        return frame(b,frame.width,frame.height,frame.width*4,4,time,config,true)
    }
    fun analyze(f:Frame,at:Stamp,limit:Int,adaptive:Boolean=true,policy:AimPolicy?=null,
                priority:BouncePriority=BouncePriority.FEWER,positions:Boolean=true)=
        process(f,at,AnalysisConfig(limit,adaptive,policy,priority,positions))

    fun frame(data:ByteBuffer,w:Int,h:Int,stride:Int,step:Int,at:Stamp,config:AnalysisConfig,bgra:Boolean=false):Prediction? {
        require(data.isDirect && course<0)
        if(at.id<=lastId)reset(at,"seek")
        lastId=at.id
        val start=System.nanoTime()
        val age=if(live && at.receivedNs>0) max(0L,(start-at.receivedNs)/1000) else -1
        val input=if(data.position()==0)data else data.slice()
        invoke(input,w,h,stride,step,at.id,at.us,age,config.flags or if(bgra)1024 else 0)
        val d=decode(at) ?: run {
            if(scene!=null){sink.accept(Event(at,Kind.TRANSITION,"scene exit"));scene=null}
            last=null;previous=null;lastPlan=0
            if(sink!==EventSink.NONE)sink.accept(Event(at,Kind.ANALYSIS,"outside game"))
            return null
        }
        val fired=reader.readBoolean()
        val shotId=reader.readLong()
        val source=reader.readLong()
        val shot=reader.trace()
        check(reader.available()==0)
        val actual=d.trace
        fun style(t:Trace)=Foreground.style(w,h,t,config.adaptive){x,y->
            val offset=y*stride+x*step
            fun byte(i:Int)=input.get(offset+i).toInt() and 255
            (byte(if(bgra)2 else 0) shl 16) or (byte(1) shl 8) or byte(if(bgra)0 else 2)
        }
        val shown=d.presented ?: actual
        val ink=shown?.let(::style)
        val decision=d.copy(style=if(sink===EventSink.NONE)byteArrayOf() else
            (if(d.presented==null)ink else actual?.let(::style))?.pack() ?: byteArrayOf(),
            shotId=shotId,shot=shot)
        if(sink!==EventSink.NONE){
            val old=previous
            if(fired){
                val origin=last?.takeIf{it.stamp.id==source && it.model==revision}
                sink.accept(Event(at,Kind.SHOT,if(origin!=null)"latched" else "no fresh aim",
                    source,revision,decision=origin?.decision?.copy(shot=shot,shotId=shotId)))
                last=null
            }
            if(!fired && old?.aim!=null && d.aim==null)sink.accept(Event(at,Kind.LOST,model=revision))
            val before=old?.trace?.points?.lastOrNull()
            if(before!=null && actual!=null && (before-actual.points.last()).length()>w*.4)
                sink.accept(Event(at,Kind.JUMP,"endpoint",model=revision))
            if(old?.platform!=null && d.platform!=null && old.platform.velocity*d.platform.velocity<0)
                sink.accept(Event(at,Kind.TURN,model=revision))
            val event=Event(at,Kind.ANALYSIS,if(fired)"released" else if(actual!=null)"native" else "missing",
                model=revision,durationUs=(System.nanoTime()-start)/1000,decision=decision)
            sink.accept(event)
            if(actual!=null && !fired)last=event
            previous=decision
        }
        return Prediction(checkNotNull(scene),revision,decision,ink,d.presented,shot)
    }
}
