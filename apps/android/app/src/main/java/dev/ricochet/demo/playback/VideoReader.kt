package dev.ricochet.demo.playback

import dev.ricochet.demo.localized
import dev.ricochet.demo.R

import android.media.*
import dev.ricochet.core.Frame
import dev.ricochet.dump.VideoSample
import dev.ricochet.dump.Timeline
import kotlinx.coroutines.*
import dev.ricochet.analysis.Stamp
import dev.ricochet.session.EventRicochet
import android.content.Context
import android.net.Uri
import kotlin.math.*

/** Stream decoded pictures in presentation order, releasing each codec buffer before waiting on UI. */
class VideoReader(private val timeline:Timeline,shortEdge:Int=EventRicochet.analysisShortSide) {
    private val decoder=SampleDecoder(shortEdge)

    suspend fun stream(first:Int, last:Int, use:(Int)->Boolean={true}, emit:suspend (Int,Frame)->Unit) {
        val samples=timeline.samples
        var cursor=first
        while(cursor<=last){
            val part=samples[cursor].part
            var end=cursor
            while(end<last && samples[end+1].part==part)end++
            val file=timeline.dir.resolve("video/"+part.toString().padStart(4,'0')+".mp4")
            decoder.decode({it.setDataSource(file.path)},samples,cursor,end,use,emit)
            cursor=end+1
        }
    }

}

class ClipReader(private val context:Context, private val uri:Uri,shortEdge:Int=EventRicochet.analysisShortSide){
    private val decoder=SampleDecoder(shortEdge)
    private fun open(source:MediaExtractor) {
        source.setDataSource(context,uri,null)
    }
    suspend fun index():List<VideoSample>{
        val source=MediaExtractor()
        return try {
            open(source)
            source.selectTrack(source.videoIndex())
            val times=ArrayList<Long>()
            while(source.sampleTime>=0){
                currentCoroutineContext().ensureActive()
                times.add(source.sampleTime)
                if(!source.advance())break
            }
            times.sort()
            require(times.isNotEmpty())
            times.mapIndexed{i,t->VideoSample(Stamp(i+1L,t-times.first()),0,t)}
        }finally{source.release()}
    }
    suspend fun stream(samples:List<VideoSample>,first:Int,last:Int,use:(Int)->Boolean,
                       emit:suspend (Int,Frame)->Unit)=decoder.decode(::open,samples,first,last,use,emit)
}

private fun MediaExtractor.videoIndex()=(0 until trackCount).first{
    getTrackFormat(it).getString(MediaFormat.KEY_MIME)?.startsWith("video/")==true
}

private class SampleDecoder(private val shortEdge:Int) {
    private var pixels=IntArray(0)

    suspend fun decode(open:(MediaExtractor)->Unit,samples:List<VideoSample>,first:Int,last:Int,
                               use:(Int)->Boolean,emit:suspend (Int,Frame)->Unit) {
        val source=MediaExtractor()
        try{
            open(source)
            val index=source.videoIndex()
            source.selectTrack(index)
            val format=source.getTrackFormat(index)
            val mime=requireNotNull(format.getString(MediaFormat.KEY_MIME))
            format.setInteger(MediaFormat.KEY_COLOR_FORMAT,MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible)
            val codec=MediaCodec.createDecoderByType(mime)
            try {
                codec.configure(format,null,null,0)
                codec.start()
                source.seekTo((samples[first].ptsUs-1000L).coerceAtLeast(0),MediaExtractor.SEEK_TO_PREVIOUS_SYNC)
                var cursor=first
                var eos=false
                var idle=0
                val info=MediaCodec.BufferInfo()
                while(cursor<=last) {
                    currentCoroutineContext().ensureActive()
                    if(!eos){
                        val i=codec.dequeueInputBuffer(3000)
                        if(i>=0) {
                            val n=source.readSampleData(requireNotNull(codec.getInputBuffer(i)),0)
                            if(n<0){
                                codec.queueInputBuffer(i,0,0,0,MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                                eos=true
                            }else {
                                codec.queueInputBuffer(i,0,n,source.sampleTime,0)
                                source.advance()
                            }
                        }
                    }
                    val slot=codec.dequeueOutputBuffer(info,4000)
                    if(slot<0){check(++idle<750){localized(R.string.decoder_timed_out)};continue}
                    idle=0
                    var frame:Frame?=null
                    var matched=-1
                    try{
                        if(info.size>0 && info.presentationTimeUs>=samples[cursor].ptsUs-1000) {
                            check(abs(info.presentationTimeUs-samples[cursor].ptsUs)<=1000){localized(R.string.video_and_frame_index_are_out)}
                            matched=cursor++
                            if(use(matched))frame=checkNotNull(codec.getOutputImage(slot)){localized(R.string.frame_stepping_unavailable)}.use{convert(it)}
                        }
                    }finally{codec.releaseOutputBuffer(slot,false)}
                    if(frame!=null)emit(matched,frame)
                    if(info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM!=0)break
                }
                check(cursor>last){localized(R.string.incomplete_video_segment)}
            }finally{codec.release()}
        }finally{source.release()}
    }

    private fun convert(image:Image):Frame {
        val crop=image.cropRect
        val scale=min(1.0,shortEdge.toDouble()/min(crop.width(),crop.height()))
        val w=(crop.width()*scale).roundToInt()
        val h=(crop.height()*scale).roundToInt()
        if(pixels.size!=w*h)pixels=IntArray(w*h)
        val (y,u,v)=image.planes
        val luma=y.buffer
        val blue=u.buffer
        val red=v.buffer
        val ys=y.pixelStride;val us=u.pixelStride;val vs=v.pixelStride
        for(row in 0 until h) {
            val sy=crop.top+((row+.5)*crop.height()/h).toInt()
            val yi=sy*y.rowStride
            val ui=sy/2*u.rowStride
            val vi=sy/2*v.rowStride
            for(col in 0 until w){
                val sx=crop.left+((col+.5)*crop.width()/w).toInt()
                val a=((luma.get(yi+sx*ys).toInt() and 255)-16)*298+128
                val b=(blue.get(ui+sx/2*us).toInt() and 255)-128
                val c=(red.get(vi+sx/2*vs).toInt() and 255)-128
                val r=((a+409*c) shr 8).coerceIn(0,255)
                val g=((a-100*b-208*c) shr 8).coerceIn(0,255)
                val d=((a+516*b) shr 8).coerceIn(0,255)
                pixels[row*w+col]=0xff000000.toInt() or (r shl 16) or (g shl 8) or d
            }
        }
        return Frame(w,h,pixels)
    }
}
