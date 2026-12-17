import dev.ricochet.core.*
import java.io.File
import javax.imageio.ImageIO
import kotlin.math.*
fun main(args:Array<String>){
 val frames=args.mapNotNull{val im=ImageIO.read(File(it));val f=Frame(im.width,im.height,im.getRGB(0,0,im.width,im.height,null,0,im.width));if(GridScene.matches(f)) File(it).name to f else null}
 check(frames.isNotEmpty());val scratch=IntArray(706*1536);val old=mutableListOf<Double>();val fast=mutableListOf<Double>();var base=0;var found=0;var both=0;var wrong=0;var fallbackRecovered=0;var fallbackMaxDelta=0.0
 repeat(2){for((_,f) in frames){Vision.aim(f);Vision.fastAim(f,scratch)}}
 for((name,f) in frames){var a:Ray?=null;var b:Ray?=null
  repeat(3){var t=System.nanoTime();a=Vision.aim(f);old.add((System.nanoTime()-t)/1e6);t=System.nanoTime();b=Vision.fastAim(f,scratch);fast.add((System.nanoTime()-t)/1e6)}
  if(a!=null)base++;if(b!=null)found++;
  if(a!=null&&b==null){val recovered=Vision.fallbackAim(f);if(recovered!=null){fallbackRecovered++;fallbackMaxDelta=max(fallbackMaxDelta,abs(atan2(a!!.direction.cross(recovered.direction),a!!.direction.dot(recovered.direction))*180/PI))}}
  if(a!=null&&b!=null){both++;val err=abs(atan2(a!!.direction.cross(b!!.direction),a!!.direction.dot(b!!.direction))*180/PI);if(err>2)wrong++;println("$name delta=$err deg")}else println("$name base=${a!=null} fast=${b!=null}")
 }
 fun stats(xs:List<Double>):String {val q=xs.sorted();return "median=%.2f ms p95=%.2f ms".format(q[q.size/2],q[(q.size*.95).toInt().coerceAtMost(q.lastIndex)])}
 println("frames=${frames.size}; reference=$base fast=$found matched=$both delta>2deg=$wrong");println("reference ${stats(old)}; fast ${stats(fast)}");println("Async fallback recoverable=$fallbackRecovered; combined=${found+fallbackRecovered}; max delta to reference=$fallbackMaxDelta deg")
 // Long ideal diagonal corridor: reflect 64 times without positional epsilon drift.
 val pts=listOf(V(0.0,50.0),V(50.0,0.0),V(100.0,50.0),V(50.0,100.0));val sc=Scene(100,100,pts.indices.map{Edge(pts[(it+1)%4],pts[it])});val ray=Ray(V(51.23,49.11),V(.93,.371).unit());val tr=Ricochet.trace(sc,ray,64,1e6);check(tr.hits.size==64)
 for(i in tr.hits.indices){val v=(tr.points[i+1]-tr.points[i]).unit();val w=(tr.points[i+2]-tr.points[i+1]).unit();val n=tr.hits[i].normal;check((v-n*(2*v.dot(n))-w).length()<1e-9)}
 println("64 consecutive diagonal reflections passed")
 val white=Frame(100,100,IntArray(10000){-1});val black=Frame(100,100,IntArray(10000){0xff000000.toInt()});check(Foreground.style(white,tr,true).end==Foreground.dark);check(Foreground.style(black,tr,true).end==Foreground.light);println("Adaptive foreground passed")
 // Validate stable level reuse and persistent changes (including a small moving tile).
 val gate=SceneGate();val probe=ByteArray(100){1};check(gate.shouldBuild(100,probe));gate.committed(100,probe)
 check(gate.shouldBuild(200,probe));gate.committed(200,probe);check(gate.shouldBuild(300,probe));gate.committed(300,probe)
 var rebuilds=0;for(t in 350L..4300L step 50)if(gate.shouldBuild(t,probe))rebuilds++;check(rebuilds==0)
 val altered=probe.copyOf();for(i in 0..5)altered[i]=2
 check(!gate.shouldBuild(4400,altered));check(gate.shouldBuild(4450,altered));gate.committed(4450,altered)
 check(gate.shouldBuild(4550,altered))
 val cache=SceneCache();val f=frames.first().second;
 val probeTimings=mutableListOf<Double>();val mapTimings=mutableListOf<Double>();repeat(10){var t=System.nanoTime();GridScene.probe(f);probeTimings.add((System.nanoTime()-t)/1e6);t=System.nanoTime();GridScene.build(f);mapTimings.add((System.nanoTime()-t)/1e6)}
 println("Scene probe ${stats(probeTimings)}; full geometry ${stats(mapTimings)}")
 val first=GridScene.build(f,cache=cache);val second=GridScene.build(f,cache=cache);check(first!=null&&first===second&&cache.hits==1)
 println("Scene gate: 0 unnecessary rebuilds over 80 stable probes; persistent change detected; geometry cache identity reuse passed")
 val shape=listOf(Edge(V(0.0,0.0),V(10.0,0.0)))
 val body=TranslatingBody(shape,BodyPose(100,V(5.0,10.0))).observed(BodyPose(200,V(15.0,10.0)))
 check(body.edgesAt(250,100).single().a==V(20.0,10.0));check(body.edgesAt(500,100).single().a==V(25.0,10.0));check(body.edgesAt(500).single().a==V(15.0,10.0))
 println("Moving body translation, velocity estimation, bounded extrapolation passed (synthetic only)")
}
