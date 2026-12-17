package dev.ricochet.dump

import dev.ricochet.analysis.*
import dev.ricochet.core.*
import java.io.File

data class Marker(val frame:Long,val us:Long,val kind:Kind,val text:String)

class Timeline(val dir: File) {
    val samples=mutableListOf<VideoSample>()
    val highlights=mutableListOf<Marker>()
    val replay=Replay()
    private val modelEvents=mutableMapOf<Long,MutableList<Event>>()
    private val important=setOf(Kind.SHOT,Kind.TURN,Kind.TRANSITION,Kind.MODEL,Kind.GAP,
        Kind.FAILURE,Kind.MAP_REQUEST,Kind.JUMP,Kind.LOST,Kind.RESET,Kind.SNAPSHOT,Kind.FIRST_HIT,Kind.CORNER)
    private var center=-1L
    private var window=emptyMap<Long,List<Event>>()
    var closed=false
        private set
    var issues=0
        private set
    val intact:Boolean

    init {
        val completed=dir.resolve("video").listFiles().orEmpty()
            .mapNotNull{if(it.extension=="mp4")it.nameWithoutExtension.toIntOrNull() else null}.toSet()
        intact=Records.read(dir){event->
            when(event.kind){
                Kind.ENCODED->if(event.model.toInt() in completed)samples.add(VideoSample.from(event)) else issues++
                Kind.MODEL->{
                    replay.register(event)
                    modelEvents.getOrPut(event.stamp.id){mutableListOf()}.add(event)
                }
                Kind.FINISH->closed=true
                Kind.FAILURE,Kind.GAP->issues++
                else->Unit
            }
            if(event.kind in important)highlights.add(Marker(event.stamp.id,event.stamp.us,event.kind,event.note))
        }
        highlights.sortBy{it.us}
    }

    fun nearest(id:Long) = closest(id){it.id}
    fun atTime(us:Long) = closest(us){it.us}

    private inline fun closest(key:Long, crossinline select:(Stamp)->Long):Int {
        val n=samples.binarySearchBy(key){select(it.stamp)}
        if(n>=0)return n
        val after=-n-1
        if(after==0)return 0
        if(after==samples.size)return after-1
        val earlier=select(samples[after-1].stamp)
        val later=select(samples[after].stamp)
        return if(key-earlier<=later-key)after-1 else after
    }

    @Synchronized
    fun events(id:Long):List<Event> {
        val n=samples.binarySearchBy(id){it.stamp.id}
        if(n>=0)return events(samples[n].stamp)
        // A source frame can have analysis, draw or shot events but no encoded image.
        val from=samples.getOrNull(-n-2)?.stamp?.us ?: 0
        val to=samples.getOrNull(-n-1)?.stamp?.us ?: Long.MAX_VALUE
        val found=mutableListOf<Event>()
        Records.readEvents(dir,from,to){if(it.stamp.id==id)found.add(it)}
        found.addAll(modelEvents[id].orEmpty())
        return found.sortedBy{it.emittedNs}
    }

    @Synchronized
    fun events(s:Stamp):List<Event> {
        if(center<0 || kotlin.math.abs(center-s.us)>1_000_000L){
            val bucket=mutableMapOf<Long,MutableList<Event>>()
            Records.readEvents(dir,(s.us-1_000_000).coerceAtLeast(0),s.us+1_000_000){
                if(it.stamp.us in s.us-1_000_000..s.us+1_000_000)
                    bucket.getOrPut(it.stamp.id){mutableListOf()}.add(it)
            }
            window=bucket
            center=s.us
        }
        return (window[s.id].orEmpty()+modelEvents[s.id].orEmpty()).sortedBy{it.emittedNs}
    }

    fun rendered(event:Event):Scene? {
        val map=replay.scene(event) ?: return null
        val body=event.decision?.platform ?: return map
        return map.copy(edges=map.edges+body.edges())
    }
}
