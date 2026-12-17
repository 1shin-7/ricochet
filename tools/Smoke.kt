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
    val noisy=listOf(v(0,1),v(100,0),v(101,100),v(0,99));val snapped=ConstrainedFit.fit(noisy,noisy,4.0)
    check(snapped.indices.all { i -> val d=snapped[(i+1)%snapped.size]-snapped[i]; abs(d.x)<1e-6||abs(d.y)<1e-6 })
    val fusion=SceneFusion();val base=BooleanArray(100){it<50};val noisyMask=base.copyOf().also{it[55]=true}
    fusion.merge(10,10,base);fusion.merge(10,10,base);check(fusion.merge(10,10,noisyMask).contentEquals(base))
    val generation=fusion.generation;fusion.merge(10,10,BooleanArray(100));check(fusion.generation>generation)
    val latch=ShotLatch();val firstRay=Ray(v(50,50),V(1.0,0.0));val nextRay=Ray(v(50,50),V(0.0,1.0))
    check(latch.update(0,6,firstRay,scene,3).isEmpty());check(latch.update(33,5,nextRay,scene,3).single().ray==firstRay)
    check(latch.update(66,5,nextRay,scene,3).single().ray==firstRay);check(latch.update(2500,5,nextRay,scene,3).isEmpty())
    println("Constrained fit, scene fusion, scene change reset and shot latch checks passed")

    for(file in args){val img=ImageIO.read(File(file));val f=Frame(img.width,img.height,img.getRGB(0,0,img.width,img.height,null,0,img.width)); val start=System.nanoTime(); val sc=Vision.scene(f);val aim=Vision.aim(f);check(sc.edges.size>10);check(aim!=null);val path=Ricochet.trace(sc,aim,5);println("${File(file).name}: ${sc.edges.size} edges, $aim, ${path.hits.size} reflections, ${path.termination}, ${(System.nanoTime()-start)/1e6} ms");check(path.points.size>1); println(path.points)
        val name=File(file).name
        when(name){"level1.jpg"->{check(aim.direction.x>.95);check(path.points[1].x in 610.0..640.0)};"level2.jpg"->{check(aim.direction.y>.99);check(path.points[1].y in 535.0..555.0)};"level3.jpg"->{check(aim.direction.y<-.9);check(path.points[1].y in 170.0..190.0)}}
        // Screenshot-level consistency checks. Bullet tip/trail endpoints are manually annotated,
        // not input to the vision or raycast solver, and are not proof of shot identity.
        if(name in listOf("82676.png","82677.png","82678.png")) {
            val theta=atan2(aim.direction.y,aim.direction.x)*180/PI
            val expected=when(name){"82676.png"->20.72;"82677.png"->36.08;else->-57.54}
            check(abs(theta-expected)<1.0)
            check(aim.origin.x in 165.0..205.0)
            when(name){
                "82676.png"->check(abs(path.points[1].x-240)<5)
                "82677.png"->check(abs(path.points[1].y-1242)<5)
                "82678.png"->check(abs(path.points[1].x-240)<5)
            }
            if(name!="82676.png") {
                val (tip,tail,segment)=if(name=="82677.png") Triple(v(325,691),v(180,799),5) else Triple(v(180,598),v(84,747),2)
                val a=path.points[segment];val b=path.points[segment+1];val d=(b-a).unit();val observed=(tip-tail).unit()
                val along=(tip-a).dot(d);val residual=abs((tip-a).cross(d));val angular=acos(d.dot(observed).coerceIn(-1.0,1.0))*180/PI
                check(along in 0.0..(b-a).length());check(residual<12);check(angular<1.5)
                println("  Annotated projectile consistency: segment=${segment+1}, distance=${residual} px, angle=${angular} deg")
            }
        }
        val g=img.createGraphics();g.setRenderingHint(java.awt.RenderingHints.KEY_ANTIALIASING,java.awt.RenderingHints.VALUE_ANTIALIAS_ON);g.stroke=java.awt.BasicStroke(1.5f);g.color=java.awt.Color(190,115,255);for(e in sc.edges)g.drawLine(e.a.x.roundToInt(),e.a.y.roundToInt(),e.b.x.roundToInt(),e.b.y.roundToInt());g.stroke=java.awt.BasicStroke(3f);g.color=java.awt.Color.CYAN;for(i in 0 until path.points.lastIndex){val a=path.points[i];val b=path.points[i+1];g.drawLine(a.x.roundToInt(),a.y.roundToInt(),b.x.roundToInt(),b.y.roundToInt())};for(h in path.hits)g.fillOval(h.point.x.roundToInt()-4,h.point.y.roundToInt()-4,8,8);g.color=java.awt.Color.WHITE;val e=path.points.last();g.drawOval(e.x.roundToInt()-7,e.y.roundToInt()-7,14,14);g.dispose();File("tools/previews").mkdirs();ImageIO.write(img,"png",File("tools/previews/${name.substringBeforeLast('.')}.png"))
    }
}
