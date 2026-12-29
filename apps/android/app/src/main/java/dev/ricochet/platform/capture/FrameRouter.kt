package dev.ricochet.platform.capture

import dev.ricochet.demo.localized
import dev.ricochet.demo.R

import android.graphics.SurfaceTexture
import android.opengl.*
import android.opengl.EGL14.*
import android.opengl.GLES20.*
import android.os.Handler
import android.view.Surface
import dev.ricochet.framework.FrameTime as Stamp
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.atomic.AtomicReference

/** One external texture, rendered to two surfaces on the capture thread. */
class FrameRouter(
    private val encoder:VideoEncoder,private val writer:RecordingSink,
    private val width:Int,private val height:Int,
    private val analysisWidth:Int,private val analysisHeight:Int
) {
    private val display=eglGetDisplay(EGL_DEFAULT_DISPLAY)
    private var context=EGL_NO_CONTEXT
    private var video=EGL_NO_SURFACE
    private var analysis=EGL_NO_SURFACE
    private var texture:SurfaceTexture?=null
    private var source:Surface?=null
    private var program=0
    private var transform=0
    private val matrix=FloatArray(16)
    private val points=ByteBuffer.allocateDirect(32).order(ByteOrder.nativeOrder()).asFloatBuffer().apply {
        put(floatArrayOf(-1f,-1f,1f,-1f,-1f,1f,1f,1f));position(0)
    }
    private var origin=Long.MIN_VALUE
    private var previous=-1L
    private var lastSourceNs=Long.MIN_VALUE
    private var lastReceivedNs=0L
    private var id=0L
    private var closed=false
    private val scheduled=AtomicReference<Stamp?>()
    fun takeAnalysisStamp():Stamp?=scheduled.getAndSet(null)

    fun attach(handler:Handler,reader:Surface):Surface {
        check(display!=EGL_NO_DISPLAY && eglInitialize(display,null,0,null,0))
        val attrs=intArrayOf(EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,EGL_RED_SIZE,8,EGL_GREEN_SIZE,8,
            EGL_BLUE_SIZE,8,EGL_ALPHA_SIZE,8,EGL_SURFACE_TYPE,EGL_WINDOW_BIT,0x3142,1,EGL_NONE)
        val configs=arrayOfNulls<EGLConfig>(1)
        check(eglChooseConfig(display,attrs,0,configs,0,1,IntArray(1),0))
        val config=checkNotNull(configs[0])
        context=eglCreateContext(display,config,EGL_NO_CONTEXT,intArrayOf(EGL_CONTEXT_CLIENT_VERSION,2,EGL_NONE),0)
        check(context!=EGL_NO_CONTEXT)
        video=eglCreateWindowSurface(display,config,encoder.surface,intArrayOf(EGL_NONE),0)
        analysis=eglCreateWindowSurface(display,config,reader,intArrayOf(EGL_NONE),0)
        check(video!=EGL_NO_SURFACE && analysis!=EGL_NO_SURFACE)
        check(eglMakeCurrent(display,video,video,context))
        program=glCreateProgram()
        fun shader(type:Int,code:String) {
            val shader=glCreateShader(type)
            glShaderSource(shader,code)
            glCompileShader(shader)
            val result=IntArray(1)
            glGetShaderiv(shader,GL_COMPILE_STATUS,result,0)
            check(result[0]!=0){glGetShaderInfoLog(shader)}
            glAttachShader(program,shader)
            glDeleteShader(shader)
        }
        shader(GL_VERTEX_SHADER,"""
            attribute vec2 pos;
            uniform mat4 transform;
            varying vec2 uv;
            void main() {
                gl_Position=vec4(pos,0.0,1.0);
                uv=(transform*vec4(pos*0.5+0.5,0.0,1.0)).xy;
            }
        """.trimIndent())
        shader(GL_FRAGMENT_SHADER,"""
            #extension GL_OES_EGL_image_external : require
            precision highp float;
            varying vec2 uv;
            uniform samplerExternalOES frame;
            void main() { gl_FragColor=texture2D(frame,uv); }
        """.trimIndent())
        glLinkProgram(program)
        val linked=IntArray(1)
        glGetProgramiv(program,GL_LINK_STATUS,linked,0)
        check(linked[0]!=0){glGetProgramInfoLog(program)}
        glUseProgram(program)
        val loc=glGetAttribLocation(program,"pos")
        transform=glGetUniformLocation(program,"transform")
        glEnableVertexAttribArray(loc)
        glVertexAttribPointer(loc,2,GL_FLOAT,false,0,points)
        val ids=IntArray(1)
        glGenTextures(1,ids,0)
        val target=GLES11Ext.GL_TEXTURE_EXTERNAL_OES
        glBindTexture(target,ids[0])
        glTexParameteri(target,GL_TEXTURE_MIN_FILTER,GL_LINEAR)
        glTexParameteri(target,GL_TEXTURE_MAG_FILTER,GL_LINEAR)
        glTexParameteri(target,GL_TEXTURE_WRAP_S,GL_CLAMP_TO_EDGE)
        glTexParameteri(target,GL_TEXTURE_WRAP_T,GL_CLAMP_TO_EDGE)
        val input=SurfaceTexture(ids[0])
        texture=input
        input.setDefaultBufferSize(width,height)
        input.setOnFrameAvailableListener({ f ->
            if(!closed && writer.failure==null)try { route(f) }
            catch(e:Exception){writer.fail(e.message ?: localized(R.string.frame_delivery_failed))}
        },handler)
        return Surface(input).also{source=it}
    }

    private fun route(input:SurfaceTexture) {
        val received=System.nanoTime()
        input.updateTexImage()
        input.getTransformMatrix(matrix)
        val ns=input.timestamp
        if(previous>=0 && ns==lastSourceNs){
            writer.record(Stamp(id,previous,ns,received),StreamEvent.SUPERSEDED,"duplicate texture callback")
            return
        }
        val reset=previous>=0 && ns<lastSourceNs
        if(reset)origin=ns-previous*1000-(received-lastReceivedNs).coerceAtLeast(1000)
        else if(origin==Long.MIN_VALUE)origin=ns
        lastSourceNs=ns
        lastReceivedNs=received
        val elapsed=(ns-origin)/1000
        val us=maxOf(previous+1,elapsed)
        val s=Stamp(++id,us,ns,received)
        writer.record(s,StreamEvent.CAPTURE)
        if(reset)writer.record(s,StreamEvent.GAP,"source clock reset")
        if(previous>=0 && (elapsed<=previous || elapsed-previous>50_000))
            writer.record(s,StreamEvent.GAP,"source interval ${elapsed-previous} us")
        previous=us
        glUniformMatrix4fv(transform,1,false,matrix,0)
        if(scheduled.compareAndSet(null,s))draw(analysis,analysisWidth,analysisHeight,us)
        else writer.record(s,StreamEvent.SUPERSEDED,"analysis busy")
        if(encoder.submit(s))draw(video,encoder.profile.width,encoder.profile.height,us)
        else writer.record(s,StreamEvent.SUPERSEDED,"encoder cadence")
    }

    private fun draw(surface:EGLSurface,w:Int,h:Int,us:Long) {
        check(eglMakeCurrent(display,surface,surface,context))
        glViewport(0,0,w,h)
        glDrawArrays(GL_TRIANGLE_STRIP,0,4)
        check(glGetError()==GL_NO_ERROR){localized(R.string.gpu_rendering_failed)}
        check(EGLExt.eglPresentationTimeANDROID(display,surface,us*1000))
        check(eglSwapBuffers(display,surface)){localized(R.string.gpu_submission_failed)}
    }

    fun close() {
        closed=true
        texture?.setOnFrameAvailableListener(null)
        source?.release()
        texture?.release()
        if(display!=EGL_NO_DISPLAY) {
            eglMakeCurrent(display,EGL_NO_SURFACE,EGL_NO_SURFACE,EGL_NO_CONTEXT)
            if(video!=EGL_NO_SURFACE)eglDestroySurface(display,video)
            if(analysis!=EGL_NO_SURFACE)eglDestroySurface(display,analysis)
            if(context!=EGL_NO_CONTEXT)eglDestroyContext(display,context)
            eglReleaseThread()
            eglTerminate(display)
        }
    }
}
