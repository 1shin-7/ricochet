package dev.ricochet.core

import kotlin.math.*

/** Grid calibration for the observed portrait game. No per-level geometry is hard-coded. */
object GridScene {
    private const val NX=20
    private const val NY=42
    private fun isBrick(c:Int):Boolean {val r=c ushr 16 and 255;val g=c ushr 8 and 255;val b=c and 255;return r in 100..210&&g in 40..155&&b in 10..90&&r-g in 38..115&&r-b>65&&(g-b)*100 in (r-b)*22..(r-b)*51}
    private fun isSky(c:Int):Boolean {val r=c ushr 16 and 255;val g=c ushr 8 and 255;val b=c and 255;return b>135&&b>r+12&&b>g+3}
    private fun pixel(f:Frame,x:Double,y:Double)=f.pixels[y.roundToInt().coerceIn(0,f.height-1)*f.width+x.roundToInt().coerceIn(0,f.width-1)]
    fun matches(f:Frame):Boolean {
        if(f.height.toDouble()/f.width !in 2.05..2.30)return false
        var walls=0;var sky=0
        for(i in 0..19){val y=f.height*(.08+i*.036);for(x in listOf(.032,.96))if(isBrick(pixel(f,f.width*x,y)))walls++}
        for(j in 0..13)for(i in 0..9)if(isSky(pixel(f,f.width*(.16+i*.075),f.height*(.13+j*.048))))sky++
        return walls>=27&&sky>=20
    }
    /** Cheap strong-color fingerprint; unknown (glow, mortar, sprite) pixels are ignored. */
    fun probe(f:Frame, ignore:Bounds?=null, second:Bounds?=null):ByteArray {
        val dx=f.width*558.0/706/NX;val left=f.width*74.0/706;val top=f.height*1242.0/1536-dx*NY
        val out=ByteArray(NX*NY*4);val offsets=doubleArrayOf(.5,.18,.82,.5,.5,.82,.18,.5)
        // Four probes in the interior of the four possible triangular faces.
        for(y in 0 until NY)for(x in 0 until NX)for(k in 0..3){
            val u=left+(x+offsets[2*k])*dx;val v=top+(y+offsets[2*k+1])*dx
            if(ignore?.contains(u,v)==true || second?.contains(u,v)==true)continue
            val c=pixel(f,u,v)
            out[(y*NX+x)*4+k]=if(isBrick(c))1 else if(isSky(c))2 else 0
        };return out
    }
    fun build(f:Frame, fusion:GridFusion?=null, cache:SceneCache?=null, ignore:Bounds?=null,
              only:IntArray?=null, second:Bounds?=null, report:((GridReport)->Unit)?=null):Scene? {
        if(!matches(f))return null
        val dx=f.width*558.0/706/NX; val dy=dx
        val left=f.width*74.0/706;val bottom=f.height*1242.0/1536;val top=bottom-dy*NY
        val patterns=intArrayOf(0,15,3,6,12,9)
        val cells=fusion?.baseline(only) ?: IntArray(NX*NY)
        val occluded=DoubleArray(cells.size)
        val confidence=DoubleArray(cells.size)
        val sample=only ?: IntArray(cells.size){it}
        val corners=arrayOf(V(0.0,0.0),V(1.0,0.0),V(1.0,1.0),V(0.0,1.0))
        val center=V(.5,.5)
        val samples=Array(4){k->buildList{for(i in 1..11)for(j in 1..11){val u=i/13.0;val v=j/13.0;if(u+v<=.93)add(corners[k]*u+corners[(k+1)%4]*v+center*(1-u-v))}}}
        for(i in sample){
            val x=i%NX
            val y=i/NX
            if(ignore?.contains(left+(x+.5)*dx,top+(y+.5)*dy)==true ||
                second?.contains(left+(x+.5)*dx,top+(y+.5)*dy)==true){
                cells[i]=0
                confidence[i]=1.0
                continue
            }
            val scores=DoubleArray(4);var uncertain=0;var sampled=0
            var bricks=0;var sky=0
            for(k in 0..3){
                for(p in samples[k]){val c=pixel(f,left+(x+p.x)*dx,top+(y+p.y)*dy)
                    val r=c ushr 16 and 255;val g=c ushr 8 and 255;val b=c and 255
                    val brick=isBrick(c);val glow=r>170&&g>105&&r-b>65&&b<155&&!brick
                    sampled++
                    scores[k]+=when {
                        brick -> {bricks++;1.0}
                        glow -> {uncertain++;0.0}
                        isSky(c) -> {sky++;-1.6}
                        else -> 0.0
                    }
                }
            }
            // Fit only admissible grid shapes. Small orange sprite details are not solid cells.
            occluded[i]=uncertain.toDouble()/sampled
            confidence[i]=(bricks+sky).toDouble()/sampled
            // The guide can cover the middle of a one-cell shelf. Use visible material
            // within this tile, never the empty rows above and below it.
            cells[i]=when {
                (occluded[i]>.06 || confidence[i]<.70) && sky<sampled*.04 && bricks>sampled*.32 -> 15
                (occluded[i]>.06 || confidence[i]<.70) && bricks<sampled*.32 -> 0
                else -> patterns.maxByOrNull{pat->scores.indices.sumOf{k->if(pat and (1 shl k)!=0)scores[k]-1.2 else -scores[k]}}!!
            }
        }
        val repaired=cells.copyOf()
        // A partial observation can extend a visible brick strip. A group of equally
        // uncertain sprite pixels cannot seed its own island on the first map.
        if(only==null) for(i in sample){
            if(cells[i]==0 || confidence[i]>=.70)continue
            val x=i%NX
            val y=i/NX
            var support=false
            for(row in max(0,y-2)..min(NY-1,y+2))for(col in max(0,x-2)..min(NX-1,x+2)){
                val j=row*NX+col
                if((col==x || row==y) && confidence[j]>=.70 && cells[j]!=0)support=true
            }
            if(!support)repaired[i]=0
        }
        // Isolated partial tiles are commonly character pixels; retain legitimate full single bricks.
        for(y in 0 until NY)for(x in 0 until NX){val i=y*NX+x;if(repaired[i] in listOf(3,6,9,12)){
            var adjacent=false;for(oy in -1..1)for(ox in -1..1){if(ox==0&&oy==0)continue;val xx=x+ox;val yy=y+oy;if(xx !in 0 until NX||yy !in 0 until NY||repaired[yy*NX+xx]!=0)adjacent=true};if(!adjacent)repaired[i]=0
        }}
        val stable=fusion?.observe(repaired,occluded,sample,confidence)?:repaired
        if(report!=null)report(GridReport(sample,repaired,stable,occluded,confidence,fusion?.pending() ?: intArrayOf()))
        cache?.get(f.width,f.height,stable)?.let{return it}
        // Unit lattice with integer coordinates: exact edge cancellation and 45-degree diagonals.
        data class P(val x:Int,val y:Int)
        val edgeSet=LinkedHashSet<Pair<P,P>>()
        fun add(a:P,b:P){if(!edgeSet.remove(b to a))edgeSet.add(a to b)}
        for(y in 0 until NY)for(x in 0 until NX){val p=stable[y*NX+x];val c=P(x*2+1,y*2+1);val a=arrayOf(P(x*2,y*2),P(x*2+2,y*2),P(x*2+2,y*2+2),P(x*2,y*2+2))
            // Free-space oriented clockwise; solid is outside (right after reversing).
            for(k in 0..3)if(p and (1 shl k)==0){add(a[(k+1)%4],a[k]);add(a[k],c);add(c,a[(k+1)%4])}
        }
        // Merge consecutive edges only if the supporting direction is identical.
        val links=edgeSet.groupBy{it.first};val incoming=edgeSet.groupBy{it.second}
        fun direction(e:Pair<P,P>)=P((e.second.x-e.first.x).sign,(e.second.y-e.first.y).sign)
        val used=HashSet<Pair<P,P>>();val merged=ArrayList<Pair<P,P>>()
        fun emit(e:Pair<P,P>){if(!used.add(e))return;var end=e.second;val dir=direction(e)
            while(true){val next=links[end]?.singleOrNull()?:break;if(incoming[end]?.size!=1||direction(next)!=dir||!used.add(next))break;end=next.second}
            merged.add(e.first to end)
        }
        for(e in edgeSet){val prev=incoming[e.first]?.singleOrNull();if(prev==null||links[e.first]?.size!=1||direction(prev)!=direction(e))emit(e)}
        edgeSet.forEach(::emit)
        fun world(p:P)=V(left+p.x*.5*dx,top+p.y*.5*dy)
        val scene=Scene(f.width,f.height,merged.map{Edge(world(it.first),world(it.second))})
        cache?.put(f.width,f.height,stable,scene);return scene
    }
}


/** Circular filter: deadband for stationary aim, fast response for deliberate rotation. */
class AimFilter {
    private var last:Ray?=null;private var lastSeen=0L
    fun reset(){last=null;lastSeen=0}
    fun update(now:Long,raw:Ray?,translation:V?=null):Ray? {
        if(translation!=null)last=last?.let{it.copy(origin=it.origin+translation)}
        if(raw==null){if(now-lastSeen>110)reset();return last}
        val prev=last;val dt=(now-lastSeen).coerceIn(1,100).toDouble();lastSeen=now
        if(prev==null||(raw.origin-prev.origin).length()>65){last=raw;return raw}
        val angle=atan2(prev.direction.cross(raw.direction),prev.direction.dot(raw.direction))
        val alpha=when {abs(angle)>.035->1.0;abs(angle)>.007->.90;else->1-exp(-dt/24)}
        val d=if(abs(angle)<.00035)prev.direction else {val t=atan2(prev.direction.y,prev.direction.x)+angle*alpha;V(cos(t),sin(t))}
        // Smooth perpendicular movement only; origin can slide along a single ray without changing its path.
        val n=V(-d.y,d.x);val offset=(raw.origin-prev.origin).dot(n);val p=raw.origin-n*(offset*(1-alpha))
        last=Ray(p,d);return last
    }
}

/** Bounded per-capture-session cache; verify full tile equality, not just a hash. */
class SceneCache(private val capacity:Int=8) {
    private data class Entry(val w:Int,val h:Int,val cells:IntArray,val scene:Scene)
    private val entries=ArrayList<Entry>()
    var hits=0;private set
    fun get(w:Int,h:Int,cells:IntArray):Scene? {
        val i=entries.indexOfFirst{it.w==w&&it.h==h&&it.cells.contentEquals(cells)}
        if(i<0)return null
        val e=entries.removeAt(i);entries.add(e);hits++;return e.scene
    }
    fun put(w:Int,h:Int,cells:IntArray,scene:Scene){entries.add(Entry(w,h,cells.copyOf(),scene));while(entries.size>capacity.coerceAtLeast(1))entries.removeAt(0)}
}
/** Detect persistent strong-color transitions; no reconstruction for unchanged frames. */
class SceneGate {
    private var reference:ByteArray?=null
    private var previousChanges:BooleanArray?=null
    private var lastCheck=0L
    private var lastBuild=0L
    private var settle=0
    private var uncertain=intArrayOf()
    private var lastRetry=0L
    fun reset(){reference=null;previousChanges=null;lastCheck=0;lastBuild=0;settle=0;uncertain=intArrayOf();lastRetry=0}
    var changeCount=0;private set
    fun shouldBuild(now:Long,probe:ByteArray)=reason(now,probe)!="stable"
    fun reason(now:Long,probe:ByteArray):String {
        changeCount=0
        if(reference==null||reference!!.size!=probe.size)return "initial"
        if(now-lastBuild<80)return "stable"
        if(settle<3)return "settling"
        if(now-lastBuild>=5000)return "validation"
        if(now-lastCheck<50)return "stable"
        lastCheck=now
        val base=reference!!;val changes=BooleanArray(probe.size){base[it].toInt()!=0&&probe[it].toInt()!=0&&base[it]!=probe[it]}
        val old=previousChanges;previousChanges=changes
        if(old!=null)changeCount=changes.indices.count{changes[it]&&old[it]}
        val changed=changeCount>=4
        if(changed)settle=0
        if(changed)return "persistent changes"
        if(now-lastRetry>=180 && uncertain.any{i-> (0..3).count{probe[i*4+it].toInt()!=0}>=2})
            return "resample"
        return "stable"
    }
    fun resample()=uncertain.copyOf()
    fun committed(now:Long,probe:ByteArray,pending:IntArray=intArrayOf(),subset:IntArray?=null){
        lastRetry=now
        uncertain=pending
        if(subset==null){
            reference=probe.copyOf()
            lastBuild=now
            settle++
        }else{
            val base=reference ?: return
            for(i in subset)probe.copyInto(base,i*4,i*4,i*4+4)
        }
        previousChanges=null
    }
}
