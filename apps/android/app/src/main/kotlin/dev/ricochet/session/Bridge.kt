package dev.ricochet.session

import dev.ricochet.analysis.*
import dev.ricochet.analysis.Target
import dev.ricochet.core.*
import dev.ricochet.dump.Replay
import java.nio.ByteBuffer
import java.nio.ByteOrder

internal object Bridge {
    init {
        try { System.loadLibrary("ricochet_jni") }
        catch(error:UnsatisfiedLinkError){throw IllegalStateException(sessionMessage("Could not load analysis engine", "无法加载共享分析核心"),error)}
    }
    external fun create(course:Int,live:Boolean):Long
    external fun destroy(handle:Long)
    external fun step(handle:Long,input:ByteBuffer?,bytes:Int,width:Int,height:Int,stride:Int,step:Int,
        frameId:Long,us:Long,age:Long,config:Int,command:Int,x:Double,y:Double,out:ByteBuffer,capacity:Int):Int
    external fun trace(buffer:ByteBuffer,capacity:Int,used:Int):Int
    external fun resources(buffer:ByteBuffer,capacity:Int):Int

    val resourceDigest:String by lazy {
        val data=ByteBuffer.allocateDirect(32)
        check(resources(data,data.capacity())==data.capacity()){sessionMessage("Could not read engine resource digest", "无法读取共享核心资源摘要")}
        ByteArray(data.capacity()).also{data.get(it)}.toHexString()
    }
}

/** Stateless evaluation is reserved for individual imported shots and legacy journals. */
object NativeTrace {
    private val buffers=ThreadLocal.withInitial { ByteBuffer.allocateDirect(512*1024).order(ByteOrder.nativeOrder()) }
    fun replay()=Replay { scene,d,ray->
        solve(scene,d.platform,d.companionBody,d.targets,ray,d.limit,d.timed)
    }
    fun solve(scene:Scene,player:Platform?,other:Platform?,targets:List<Target>,ray:Ray,limit:Int,timed:Boolean=true):Trace {
        val b=checkNotNull(buffers.get())
        b.clear()
        fun point(p:V){b.putDouble(p.x);b.putDouble(p.y)}
        fun body(p:Platform?){
            b.putDouble(if(p==null)0.0 else 1.0)
            if(p!=null){
                point(p.center);point(p.size);b.putDouble(p.velocity);b.putDouble(p.vy)
                b.putDouble(p.low ?: Double.NaN);b.putDouble(p.high ?: Double.NaN)
            }
        }
        b.putDouble(2.0);b.putDouble(if(scene.calibration==null)0.0 else 1.0)
        scene.calibration?.let{point(it.anchor);b.putDouble(it.pitch)}
        b.putDouble(if(timed)1.0 else 0.0)
        b.putDouble(scene.width.toDouble());b.putDouble(scene.height.toDouble())
        point(ray.origin);point(ray.direction);b.putDouble(limit.toDouble());body(player);body(other)
        b.putDouble(targets.size.toDouble())
        for(t in targets){point(t.center);b.putDouble(t.radius);point(t.velocity)}
        b.putDouble(scene.edges.size.toDouble())
        for(e in scene.edges){point(e.a);point(e.b)}
        val count=Bridge.trace(b,b.capacity(),b.position())
        check(count in 3..b.capacity()/8){sessionMessage("Trajectory calculation failed", "轨迹求解失败")}
        b.position(0);b.limit(count*8)
        fun readPoint()=V(b.double,b.double)
        val status=b.double.toInt()
        val n=b.double.toInt();val m=b.double.toInt()
        val points=List(n){readPoint()}
        val hits=List(m){Hit(points[it+1],readPoint())}
        val reason=when(status){
            0->"reflection limit"
            1->"range"
            2->"escaped"
            3->"invalid direction"
            4->"ambiguous corner"
            else->"target ${status-5}"
        }
        return Trace(points,hits,reason)
    }
}
