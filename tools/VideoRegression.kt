import dev.ricochet.core.*
import java.io.File
import javax.imageio.ImageIO
import kotlin.math.*

fun main(args:Array<String>){
    val dir=File(args.firstOrNull()?:"tools/video-fixtures")
    val files=dir.listFiles()!!.filter{it.name.matches(Regex("reg[0-9]+\\.jpg"))}.sortedBy{it.name}
    check(files.size>=55)
    val fusion=GridFusion();val latch=ShotLatch();var scene:Scene?=null;var shot:LatchedShot?=null
    val observations=mapOf(24 to V(224.0,682.0),27 to V(307.0,593.0),30 to V(385.0,489.0),34 to V(458.0,399.0),38 to V(557.0,281.0),47 to V(332.0,456.0),51 to V(228.0,544.0),55 to V(123.0,630.0))
    val samples=mutableListOf<Double>();var lastAmmo:Int?=null
    for((i,file) in files.withIndex()){
        val img=ImageIO.read(file);val frame=Frame(img.width,img.height,img.getRGB(0,0,img.width,img.height,null,0,img.width));val aim=Vision.aim(frame);val ammo=ammoCount(frame)
        if(i%5==0||scene==null){val generation=fusion.generation;scene=GridScene.build(frame,fusion);if(generation!=fusion.generation)latch.reset()}
        val sc=scene!!;val active=latch.update((i*1000L)/30,ammo,aim,sc,6)
        if(ammo!=lastAmmo||i<10)println("frame ${i+1} ammo=$ammo aim=${aim?.let{atan2(it.direction.y,it.direction.x)*180/PI}} active=${active.size}")
        lastAmmo=ammo
        if(shot==null&&active.isNotEmpty()){shot=active.first();println("latched at frame ${i+1}: $shot")}
        val observed=observations[i+1]?:continue
        val trace=shot?.trace?:error("No launch latched before observation ${i+1}")
        val segment=if(i+1<=38)2 else 3
        val a=trace.points[segment];val b=trace.points[segment+1];val delta=b-a;val t=((observed-a).dot(delta)/delta.dot(delta)).coerceIn(0.0,1.0)
        val residual=(observed-(a+delta*t)).length();samples.add(residual);println("frame ${i+1}: observed=$observed segment=$segment error=$residual px")
    }
    check(samples.size==observations.size);println("Mean residual=${samples.average()} px; max=${samples.maxOrNull()} px")
    check(samples.maxOrNull()!!<25.0)
}
