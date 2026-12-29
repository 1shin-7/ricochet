package dev.ricochet.platform.capture

import dev.ricochet.demo.localized
import dev.ricochet.demo.R

import android.media.*
import android.os.Build
import android.view.Surface
import dev.ricochet.framework.FrameTime as Stamp
import dev.ricochet.dump.VideoCadence
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread
import kotlin.math.*

data class Profile(val width:Int,val height:Int,val fps:Int,val codec:String,val bitrate:Int) {
    override fun toString()="$width × $height · $fps fps · $codec · ${bitrate/1_000_000} Mbps"
}

class VideoEncoder private constructor(
    private val codec:MediaCodec, val surface:Surface, val profile:Profile
) {
    companion object {
        fun open(w:Int,h:Int,requested:Int,mbps:Int):VideoEncoder {
            val codecs=MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filter{info->
                info.isEncoder && if(Build.VERSION.SDK_INT>=29) info.isHardwareAccelerated
                else !info.name.startsWith("OMX.google.") && !info.name.startsWith("c2.android.")
            }
            val scales=listOf(1.0,min(1.0,1080.0/min(w,h)),min(1.0,720.0/min(w,h))).distinct()
            val rates=listOf(requested,60,30).distinct().filter{it<=requested}
            val formats=listOf(MediaFormat.MIMETYPE_VIDEO_HEVC,MediaFormat.MIMETYPE_VIDEO_AVC)
            val profiles=scales.flatMap{scale->rates.flatMap{rate->formats.map{Triple(scale,rate,it)}}}
            for((scale,fps,mime) in profiles) {
                for(info in codecs.filter{it.supportedTypes.contains(mime)}) {
                    val caps=runCatching{info.getCapabilitiesForType(mime)}.getOrNull() ?: continue
                    if(MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface !in caps.colorFormats)continue
                    val vc=caps.videoCapabilities ?: continue
                    val width=(w*scale/vc.widthAlignment).roundToInt()*vc.widthAlignment
                    val height=(h*scale/vc.heightAlignment).roundToInt()*vc.heightAlignment
                    if(!vc.areSizeAndRateSupported(width,height,fps.toDouble()))continue
                    val hevc=mime==MediaFormat.MIMETYPE_VIDEO_HEVC
                    val rate=vc.bitrateRange.clamp(mbps*(if(hevc)1_000_000 else 1_500_000))
                    val format=MediaFormat.createVideoFormat(mime,width,height).apply {
                        setInteger(MediaFormat.KEY_FRAME_RATE,fps)
                        setInteger(MediaFormat.KEY_I_FRAME_INTERVAL,1)
                        setInteger(MediaFormat.KEY_BIT_RATE,rate)
                        setInteger(MediaFormat.KEY_COLOR_FORMAT,MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
                        if(caps.encoderCapabilities?.isBitrateModeSupported(MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_VBR)==true)
                            setInteger(MediaFormat.KEY_BITRATE_MODE,MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_VBR)
                        if(Build.VERSION.SDK_INT>=29)setInteger(MediaFormat.KEY_MAX_B_FRAMES,0)
                    }
                    val instance=runCatching{MediaCodec.createByCodecName(info.name)}.getOrNull() ?: continue
                    var surface:Surface?=null
                    try {
                        instance.configure(format,null,null,MediaCodec.CONFIGURE_FLAG_ENCODE)
                        surface=instance.createInputSurface()
                        instance.start()
                        return VideoEncoder(instance,surface,Profile(width,height,fps,if(hevc)"HEVC" else "AVC",rate))
                    }catch(_:Exception){
                        surface?.release()
                        runCatching{instance.release()}
                    }
                }
            }
            error(localized(R.string.no_compatible_hardware_encoder))
        }
    }

    private val submitted=ConcurrentHashMap<Long,Stamp>()
    private val ending=AtomicBoolean()
    private var worker:Thread?=null
    private val cadence=VideoCadence(profile.fps)
    @Volatile var bytes=0L
        private set
    @Volatile var frames=0L
        private set

    fun submit(s:Stamp):Boolean {
        if(ending.get() || !cadence.accept(s.us))return false
        if(submitted.size>=180)error(localized(R.string.encoder_queue_full))
        submitted[s.us]=s
        return true
    }

    fun start(writer:RecordingSink) {
        worker=thread(name="video-mux"){
            val segments=Segments(writer)
            try {
                val info=MediaCodec.BufferInfo()
                var deadline=Long.MAX_VALUE
                while(true){
                    if(ending.get() && deadline==Long.MAX_VALUE){
                        codec.signalEndOfInputStream()
                        deadline=System.nanoTime()+3_000_000_000L
                    }
                    check(System.nanoTime()<deadline){localized(R.string.encoder_timed_out)}
                    val index=codec.dequeueOutputBuffer(info,15_000)
                    if(index==MediaCodec.INFO_OUTPUT_FORMAT_CHANGED)segments.format=codec.outputFormat
                    if(index<0)continue
                    try {
                        if(info.size>0 && info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG==0){
                            val frame=checkNotNull(submitted.remove(info.presentationTimeUs)){localized(R.string.encoder_timestamp_mismatch)}
                            segments.write(frame,requireNotNull(codec.getOutputBuffer(index)),info)
                            bytes+=info.size
                            frames++
                        }
                        if(info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM!=0)break
                    }finally{codec.releaseOutputBuffer(index,false)}
                }
                check(frames>0){localized(R.string.no_video_frames_written)}
                if(submitted.isNotEmpty()){
                    for(s in submitted.values)writer.record(s,StreamEvent.GAP,"encoder dropped")
                    writer.fail(localized(R.string.dropped_frames, submitted.size))
                }
            }catch(e:Exception){
                ending.set(true)
                writer.fail(e.message ?: localized(R.string.screen_recording_failed))
            }finally{
                runCatching{segments.close()}.onFailure{writer.fail(localized(R.string.could_not_finalize_video))}
                releaseCodec()
            }
        }
    }

    private fun releaseCodec(){
        runCatching{codec.stop()}
        runCatching{codec.release()}
    }

    fun finish() {
        ending.set(true)
        if(worker==null)releaseCodec() else worker?.join()
        surface.release()
    }
}

private class Segments(private val writer:RecordingSink) {
    lateinit var format:MediaFormat
    private var muxer:MediaMuxer?=null
    private var track=-1
    private var part=-1
    private var start=0L
    private var last=-1L
    private lateinit var file:File

    fun write(stamp:Stamp,buf:java.nio.ByteBuffer,info:MediaCodec.BufferInfo) {
        val key=info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME!=0
        check(stamp.us>last){localized(R.string.video_timestamps_out_of_order)}
        if(muxer==null || (key && stamp.us-start>=10_000_000)){
            check(key){localized(R.string.missing_initial_keyframe)}
            close()
            start=stamp.us
            part++
            file=writer.files.resolve(part.toString().padStart(4,'0')+".mp4.part")
            val next=MediaMuxer(file.path,MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
            muxer=next
            track=next.addTrack(format)
            next.start()
            writer.record(stamp,StreamEvent.SEGMENT,part=part)
        }
        last=stamp.us
        info.presentationTimeUs=stamp.us-start
        muxer!!.writeSampleData(track,buf,info)
        writer.record(stamp,StreamEvent.ENCODED,part=part,pts=info.presentationTimeUs)
    }

    fun close(){
        val open=muxer ?: return
        muxer=null
        try{open.stop()}finally{open.release()}
        check(file.renameTo(File(file.path.removeSuffix(".part"))))
    }
}
