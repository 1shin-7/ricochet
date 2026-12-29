package dev.ricochet.session

import dev.ricochet.analysis.Decision
import dev.ricochet.core.*
import java.io.DataInputStream
import java.nio.ByteBuffer

data class Course(val index:Int,val key:String,val name:String,val periodUs:Long)
object Courses{
    val all by lazy {
        val b=ByteBuffer.allocateDirect(16384)
        val size=Bridge.step(0,null,0,0,0,0,0,0,0,-1,0,10,0.0,0.0,b,b.capacity())
        check(size>0)
        b.limit(size)
        val input=DataInputStream(BufferInput(b))
        buildList { while(input.available()>0)add(Course(this.size,input.readUTF(),input.readUTF(),input.readLong())) }
    }
    fun find(key:String)=all.firstOrNull{it.key==key} ?: all.first()
}
data class Trail(val us:Long,val point:V)
data class LabState(val us:Long,val durationUs:Long,val periodUs:Long,val complete:Boolean,val flying:Boolean,
    val error:Double?,val projectile:V?,val frozen:Trace?,val trail:List<Trail>,val victim:Int?,
    val cells:ByteArray,val scene:Scene,val decision:Decision){
    val origin get()=requireNotNull(decision.aim).origin
    val player get()=decision.platform
    val other get()=decision.companionBody
    val targets get()=decision.targets
}
