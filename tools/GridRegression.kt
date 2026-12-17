import dev.ricochet.core.*
import java.io.File
import javax.imageio.ImageIO
import kotlin.math.*
fun main(args:Array<String>){
 val filter=AimFilter();var found=0;var total=0
 for(file in args){val img=ImageIO.read(File(file));val f=Frame(img.width,img.height,img.getRGB(0,0,img.width,img.height,null,0,img.width));val sc=GridScene.build(f);val r=Vision.aim(f);val n=File(file).name;total++;if(sc==null){println("$n non-game");continue};if(r!=null)found++
 val path=r?.let{Ricochet.trace(sc,it,6)};println("$n edges=${sc.edges.size} ray=$r angle=${r?.let{atan2(it.direction.y,it.direction.x)*180/PI}} path=${path?.points}")
 check(sc.edges.all{val d=it.b-it.a;minOf(abs(d.x),abs(d.y),abs(abs(d.x)-abs(d.y)))<.5})
 val g=img.createGraphics();g.stroke=java.awt.BasicStroke(2f);g.color=java.awt.Color.MAGENTA;for(e in sc.edges)g.drawLine(e.a.x.roundToInt(),e.a.y.roundToInt(),e.b.x.roundToInt(),e.b.y.roundToInt());g.color=java.awt.Color.WHITE;if(path!=null){for((a,b) in path.points.zipWithNext())g.drawLine(a.x.roundToInt(),a.y.roundToInt(),b.x.roundToInt(),b.y.roundToInt());};g.dispose();File("tools/grid-previews").mkdirs();ImageIO.write(img,"jpg",File("tools/grid-previews/${n.substringBeforeLast('.')}.jpg"))
 }
 println("Aim detection $found/$total (including no-aim frames)")
 // 360-degree synthetic ray directions, including crossing +/-pi.
 val scene=Scene(200,200,listOf(Edge(V(200.0,0.0),V(0.0,0.0)),Edge(V(200.0,200.0),V(200.0,0.0)),Edge(V(0.0,200.0),V(200.0,200.0)),Edge(V(0.0,0.0),V(0.0,200.0))))
 for(deg in 0..359){val a=deg*PI/180;val d=V(cos(a),sin(a));val t=Ricochet.trace(scene,Ray(V(100.0,100.0),d),8);check(t.hits.size==8);for(i in 0 until t.hits.size){val v=(t.points[i+1]-t.points[i]).unit();val w=(t.points[i+2]-t.points[i+1]).unit();check(abs(v.length()-w.length())<1e-6);if(abs(v.dot(t.hits[i].normal))<.999999)check(abs(abs(v.dot(t.hits[i].normal))-abs(w.dot(t.hits[i].normal)))<1e-6)}}
 val a=Ray(V(100.0,100.0),V(-1.0,.001).unit());val b=Ray(V(100.0,100.0),V(-1.0,-.001).unit());filter.update(100,a);check(filter.update(133,b)!!.direction.x<-.99)
 println("360 degree raycast and circular wrap test passed")
 // Synthetic visual guides: all 36 directions, including exactly horizontal/vertical.
 for(deg in 0 until 360 step 10){val img=java.awt.image.BufferedImage(706,1536,java.awt.image.BufferedImage.TYPE_INT_RGB);val g=img.createGraphics();g.color=java.awt.Color(180,207,233);g.fillRect(0,0,706,1536);val o=V(353.0,650.0);val theta=deg*PI/180;val d=V(cos(theta),sin(theta));g.color=java.awt.Color(68,112,42);g.fillOval(333,630,40,40);g.color=java.awt.Color(255,240,30);g.stroke=java.awt.BasicStroke(6f,java.awt.BasicStroke.CAP_BUTT,java.awt.BasicStroke.JOIN_MITER);for(k in 0..8){val a=o+d*(48.0+26*k);val b=a+d*16.0;g.drawLine(a.x.roundToInt(),a.y.roundToInt(),b.x.roundToInt(),b.y.roundToInt())};g.dispose();val f=Frame(706,1536,img.getRGB(0,0,706,1536,null,0,706));val r=Vision.aim(f)?:error("No visual guide at $deg");check(r.direction.dot(d)>.999){"Wrong guide at $deg: $r"};val fast=Vision.fastAim(f,IntArray(f.width*f.height/4))?:Vision.fallbackAim(f)?:error("No live guide at $deg");check(fast.direction.dot(d)>.999){"Wrong live guide at $deg: $fast"}}
 println("36/36 synthetic visual guide directions passed (reference and live hybrid)")
 // Diagonal collisions: two orientations, exact swap of velocity components.
 for(sign in listOf(-1.0,1.0)){val e=Edge(V(10.0,100.0-50*sign),V(110.0,100.0+50*sign));val d=V(1.0,0.0);val ray=Ray(V(40.0,100.0),d);val oriented=if(d.dot(e.normal*(-1.0))<0)e else Edge(e.b,e.a);val t=Ricochet.trace(Scene(200,200,listOf(oriented)),ray,1);check(t.hits.size==1);val out=(t.points[2]-t.points[1]).unit();check(abs(out.x)<1e-8&&abs(out.y-sign)<1e-8)}
 println("Both 45-degree diagonal reflections passed")
}
