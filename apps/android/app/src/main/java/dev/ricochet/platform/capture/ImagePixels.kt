package dev.ricochet.platform.capture

import android.media.Image
import dev.ricochet.core.Frame
import java.nio.ByteOrder

class ImagePixels {
    private var pixels=IntArray(0)
    fun read(image:Image):Frame {
        val w=image.width
        val h=image.height
        if(pixels.size!=w*h)pixels=IntArray(w*h)
        val plane=image.planes[0]
        val buffer=plane.buffer
        if(plane.pixelStride==4 && plane.rowStride%4==0) {
            val ints=buffer.order(ByteOrder.BIG_ENDIAN).asIntBuffer()
            val stride=plane.rowStride/4
            for(y in 0 until h){ints.position(y*stride);ints.get(pixels,y*w,w)}
            for(i in pixels.indices)pixels[i]=(pixels[i] ushr 8) or (0xff shl 24)
        }else for(y in 0 until h)for(x in 0 until w){
            val i=y*plane.rowStride+x*plane.pixelStride
            pixels[y*w+x]=(0xff shl 24) or ((buffer.get(i).toInt() and 255) shl 16) or
                ((buffer.get(i+1).toInt() and 255) shl 8) or (buffer.get(i+2).toInt() and 255)
        }
        return Frame(w,h,pixels)
    }
}
