package dev.ricochet.analysis

import dev.ricochet.core.*

typealias Stamp = dev.ricochet.framework.FrameTime

data class Decision(
    val raw:Ray?, val aim:Ray?, val platform:Platform?, val trace:Trace?,
    val limit:Int, val ammo:Int?, val anchor:V?, val coarse:Ray?,
    val candidates:Int, val inliers:Int, val style:ByteArray=byteArrayOf(),
    val companionBody:Platform?=null, val targets:List<Target> = emptyList(),
    val suggestion:Suggestion?=null, val timed:Boolean=false, val release:ReleaseWindow?=null,
    val planId:Long=0,val touchPoint:V?=null,val presented:Trace?=null,
    val shotId:Long=0,val shot:Trace?=null
)

enum class Kind {
    CAPTURE, ENCODED, SEGMENT, GAP, RESET, PROBE, MAP_REQUEST, MAP_RESULT, MODEL,
    FALLBACK_REQUEST, FALLBACK_RESULT, ANALYSIS, SHOT, TURN, PUBLISH, SUPERSEDED,
    DRAW, SETTINGS, FAILURE, FINISH, SNAPSHOT, JUMP, LOST, TRANSITION,
    GRID, LAUNCH, FIRST_HIT, CORNER, ADVICE
}

data class Event(
    val stamp:Stamp,
    val kind:Kind,
    val note:String="",
    val source:Long=stamp.id,
    val model:Long=0,
    val durationUs:Long=0,
    val decision:Decision?=null,
    val scene:Scene?=null,
    val emittedNs:Long=System.nanoTime()
)

fun interface EventSink {
    fun accept(event:Event)
    companion object { val NONE=EventSink {} }
}

data class Prediction(val scene:Scene, val model:Long, val decision:Decision, val style:PathStyle?,
    val presented:Trace?=null,val shot:Trace?=null)

fun Decision.renderScene(scene:Scene):Scene {
    if(platform==null && companionBody==null)return scene
    return scene.copy(edges=scene.edges+platform?.edges().orEmpty()+companionBody?.edges().orEmpty())
}

fun PathStyle.pack():ByteArray {
    fun Ink.code()=when(this){Foreground.light->1; Foreground.dark->2;else->3}.toByte()
    return ByteArray(segments.size+nodes.size+1){i->
        when {
            i<segments.size -> segments[i].ink.code()
            i<segments.size+nodes.size -> nodes[i-segments.size].code()
            else -> end.code()
        }
    }
}

fun Decision.restoreStyle(frame:Frame):PathStyle? {
    val path=trace ?: return null
    val layout=Foreground.style(frame,path,true)
    if(style.size!=layout.segments.size+layout.nodes.size+1)return layout
    fun ink(i:Int)=when(style[i].toInt()){1->Foreground.light;2->Foreground.dark;else->Foreground.cyan}
    return PathStyle(layout.segments.mapIndexed{i,s->s.copy(ink=ink(i))},
        layout.nodes.indices.map{ink(layout.segments.size+it)},ink(style.lastIndex))
}
