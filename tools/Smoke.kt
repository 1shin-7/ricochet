import dev.ricochet.core.*
import java.io.File
import javax.imageio.ImageIO
import kotlin.math.*
fun main(args:Array<String>){
    fun v(x:Int,y:Int)=V(x.toDouble(),y.toDouble())
    // Four inward-facing walls: solid lies on the right of each oriented edge.
    val scene=Scene(100,100,listOf(Edge(v(100,0),v(0,0)),Edge(v(100,100),v(100,0)),Edge(v(0,100),v(100,100)),Edge(v(0,0),v(0,100))))
    val t=Ricochet.trace(scene,Ray(v(50,50),V(1.0,0.0)),2)
    check(t.points.size==4 && t.hits.size==2 && abs(t.points.last().x-100)<.001){t}
    val corner=Ricochet.trace(scene,Ray(v(50,50),V(1.0,1.0)),1)
    check((corner.points.last()-v(0,0)).length()<.001){corner}
    check(Ricochet.trace(scene,Ray(v(50,50),V(1.0,0.0)),2,12.0).points.last()==v(62,50))
    println("Geometry: horizontal, corner and range checks passed")

    for(file in args){val img=ImageIO.read(File(file));val f=Frame(img.width,img.height,img.getRGB(0,0,img.width,img.height,null,0,img.width)); val start=System.nanoTime(); val sc=Vision.scene(f);val aim=Vision.aim(f);check(sc.edges.size>10);check(aim!=null);val path=Ricochet.trace(sc,aim,5);println("${File(file).name}: ${sc.edges.size} edges, $aim, ${path.hits.size} reflections, ${path.termination}, ${(System.nanoTime()-start)/1e6} ms");check(path.points.size>1); println(path.points)
        val name=File(file).name
        when(name){"level1.jpg"->{check(aim.direction.x>.95);check(path.points[1].x in 610.0..640.0)};"level2.jpg"->{check(aim.direction.y>.99);check(path.points[1].y in 535.0..555.0)};"level3.jpg"->{check(aim.direction.y<-.9);check(path.points[1].y in 170.0..190.0)}}
        val g=img.createGraphics();g.setRenderingHint(java.awt.RenderingHints.KEY_ANTIALIASING,java.awt.RenderingHints.VALUE_ANTIALIAS_ON);g.stroke=java.awt.BasicStroke(1.5f);g.color=java.awt.Color(190,115,255);for(e in sc.edges)g.drawLine(e.a.x.roundToInt(),e.a.y.roundToInt(),e.b.x.roundToInt(),e.b.y.roundToInt());g.stroke=java.awt.BasicStroke(3f);g.color=java.awt.Color.CYAN;for(i in 0 until path.points.lastIndex){val a=path.points[i];val b=path.points[i+1];g.drawLine(a.x.roundToInt(),a.y.roundToInt(),b.x.roundToInt(),b.y.roundToInt())};for(h in path.hits)g.fillOval(h.point.x.roundToInt()-4,h.point.y.roundToInt()-4,8,8);g.color=java.awt.Color.WHITE;val e=path.points.last();g.drawOval(e.x.roundToInt()-7,e.y.roundToInt()-7,14,14);g.dispose();File("tools/previews").mkdirs();ImageIO.write(img,"png",File("tools/previews/${name.substringBeforeLast('.')}.png"))
    }
}
