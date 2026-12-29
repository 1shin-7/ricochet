package dev.ricochet.framework

data class FrameTime(val id:Long, val us:Long, val sourceNs:Long=0, val receivedNs:Long=0)
data class FeatureId(val game:String, val feature:String)
data class Descriptor(val id:FeatureId, val algorithm:String, val resources:String, val analysisShortSide:Int) {
    init { require(analysisShortSide>0) }
}

interface SurfaceCommands {
    fun line(x:Double,y:Double,toX:Double,toY:Double,color:Int,width:Float)
    fun circle(x:Double,y:Double,radius:Float,color:Int,stroke:Float=0f)
}
