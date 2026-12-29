package dev.ricochet.demo.playback

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.core.graphics.createBitmap
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import dev.ricochet.core.Frame
import java.io.ByteArrayOutputStream

/** One cache per video. Keys are presentation indices, never approximate keyframe times. */
internal class PreviewCache {
    private val budget=(Runtime.getRuntime().maxMemory()/10).coerceIn(4L shl 20,32L shl 20).toInt()
    private val jpeg=object:LruCache<Int,ByteArray>(budget){
        override fun sizeOf(key:Int,value:ByteArray)=value.size
    }
    private val hot=object:LruCache<Int,Bitmap>(budget/5){
        override fun sizeOf(key:Int,value:Bitmap)=value.allocationByteCount
    }
    private val writer=Mutex()
    private var cursor=0
    private val output=ByteArrayOutputStream(8192)
    private var staging:Bitmap?=null

    fun ready(index:Int)=hot.get(index)

    fun load(index:Int):Bitmap? {
        ready(index)?.let{return it}
        val bytes=jpeg.get(index) ?: return null
        return BitmapFactory.decodeByteArray(bytes,0,bytes.size)?.also{hot.put(index,it)}
    }

    fun show(index:Int,frame:Frame):Bitmap =
        Bitmap.createBitmap(frame.pixels,frame.width,frame.height,Bitmap.Config.RGB_565)
            .also{hot.put(index,it)}

    suspend fun warm(last:Int,read:PreviewStream)=writer.withLock {
        if(cursor>last || jpeg.size()>=budget-16384)return@withLock
        try{
            read(cursor,last){i,f->
                if(jpeg.size()>=budget-16384)throw Full()
                val image=staging?.takeIf{it.width==f.width && it.height==f.height}
                    ?: createBitmap(f.width,f.height,Bitmap.Config.RGB_565).also{staging=it}
                image.setPixels(f.pixels,0,f.width,0,0,f.width,f.height)
                output.reset()
                if(image.compress(Bitmap.CompressFormat.JPEG,68,output))jpeg.put(i,output.toByteArray())
                cursor=i+1
            }
        }catch(_:Full){/* Long recordings keep on-demand decoding available. */}
    }

    private class Full:RuntimeException()
    companion object { const val SHORT_EDGE=104 }
}

internal typealias PreviewStream = suspend (Int,Int,suspend (Int,Frame)->Unit)->Unit
