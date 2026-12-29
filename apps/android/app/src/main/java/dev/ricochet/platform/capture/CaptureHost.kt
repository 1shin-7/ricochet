package dev.ricochet.platform.capture

import android.media.ImageReader
import dev.ricochet.framework.FrameTime
import java.io.File

enum class StreamEvent { CAPTURE, GAP, SUPERSEDED, SEGMENT, ENCODED, SETTINGS }

interface RecordingSink {
    val failure:String?
    val files:File
    fun record(time:FrameTime,type:StreamEvent,note:String="",part:Int=0,pts:Long=time.id)
    fun fail(reason:String)
    fun finish()
}

data class CaptureFormat(val shortSide:Int,val dump:Boolean,val fps:Int,val mbps:Int)
interface ImageConsumer {
    var stopped:Boolean
    fun consume(reader:ImageReader)
    fun finish()
}
interface CaptureHost<W:RecordingSink> {
    val format:CaptureFormat
    fun writer(profile:Profile,fail:(String)->Unit):W
    fun consumer(router:FrameRouter?,sink:W?,encoder:VideoEncoder?):ImageConsumer
    fun changed()
    fun configured(format:String,downgraded:Boolean,recording:Boolean)
    fun failure(reason:String)
    fun disableRecording(reason:String)
    fun clear()
}
