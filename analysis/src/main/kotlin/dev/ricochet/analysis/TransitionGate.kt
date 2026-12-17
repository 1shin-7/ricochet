package dev.ricochet.analysis

import dev.ricochet.core.Frame

/** Directional brown curtain with a muted upper band and red lower band. */
class TransitionGate {
    private var first:Long?=null
    private var clearSince:Long?=null
    var active=false
        private set
    var score=0
        private set

    fun reset() { first=null;clearSince=null;active=false }

    fun update(frame:Frame, nowUs:Long, game:Boolean):Boolean {
        if(!active && game){first=null;return false}
        var warm=0
        var muted=0
        var red=0
        for(y in 0..9) for(x in 0..7) {
            val c=frame.pixels[((2*y+1)*frame.height/20)*frame.width+(2*x+1)*frame.width/16]
            val r=c ushr 16 and 255
            val g=c ushr 8 and 255
            val b=c and 255
            if(r in 65..175 && r>=g && g>=b && r-b>14){
                warm++
                if(y<3 && r-g<54 && b>32)muted++
                if(y>=7 && r-g>42 && b<52)red++
            }
        }
        score=warm*100/80
        if(!active) {
            if(warm<59 || muted<10 || red<10){first=null;return false}
            if(first==null)first=nowUs
            if(nowUs-first!!>=32_000)active=true
        }else if(game && warm<35) {
            if(clearSince==null)clearSince=nowUs
            if(nowUs-clearSince!!>=45_000)reset()
        }else clearSince=null
        return active
    }
}
