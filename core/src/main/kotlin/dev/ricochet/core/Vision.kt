package dev.ricochet.core

import kotlin.math.*

data class Frame(val width: Int,val height: Int,val pixels: IntArray) { init { require(width>0 && height>0 && pixels.size>=width*height) } }
private fun red(c:Int)=c ushr 16 and 255
private fun green(c:Int)=c ushr 8 and 255
private fun blue(c:Int)=c and 255
private fun brick(c:Int):Boolean { val r=red(c);val g=green(c);val b=blue(c);return r>95 && r>g*1.24 && g>b*1.17 && r-b>42 && r-g>28 }
private fun yellow(c:Int):Boolean { val r=red(c);val g=green(c);val b=blue(c);return r>220 && g>188 && b<185 && r-b>65 && g-b>45 && r-g<85 }
private fun darkGreen(c:Int):Boolean {val r=red(c);val g=green(c);val b=blue(c);return g in 45..165 && g>r*1.08 && g>b*1.22 && g-b>19}

class AimEvidence {
    var candidates=0
    var inliers=0
    var anchor:V?=null
    var coarse:Ray?=null
}

object Vision {
    // One scratch buffer per analysis thread and resolution; avoid per-frame megabyte allocations.
    private class DashWorkspace(val size:Int){val mask=BooleanArray(size);val queue=IntArray(size)}
    private val dashWork=ThreadLocal.withInitial{HashMap<Int,DashWorkspace>()}

    // Downsample, fill decorative mortar, trace oriented grid edges, simplify to real wall segments.
    fun scene(f:Frame, fusion:SceneFusion?=null):Scene {
        val step=max(2,(f.width/176.0).roundToInt()); val w=(f.width+step-1)/step;val h=(f.height+step-1)/step
        var mask=BooleanArray(w*h){i->val x=min(f.width-1,i%w*step+step/2);val y=min(f.height-1,i/w*step+step/2); y in (f.height*.047).toInt()..(f.height*.824).toInt() && brick(f.pixels[y*f.width+x])}
        // Close small holes horizontally and vertically, preserving separate one-brick gaps.
        fun morph(src:BooleanArray,r:Int,dilate:Boolean):BooleanArray=BooleanArray(src.size){i-> val x=i%w;val y=i/w; var v=!dilate; loop@for(dy in -r..r) for(dx in -r..r){ val xx=x+dx;val yy=y+dy; if(xx !in 0 until w || yy !in 0 until h)continue; if(src[yy*w+xx]==dilate){v=dilate;break@loop} };v}
        mask=fusion?.merge(w,h,mask)?:mask
        mask=morph(morph(mask,2,true),2,false)
        mask=morph(morph(mask,2,false),2,true)
        // Reject small disconnected orange objects (characters, particles).
        val visited=BooleanArray(mask.size);val q=IntArray(mask.size)
        for(i in mask.indices) if(mask[i]&&!visited[i]) {var head=0;var tail=1;q[0]=i;visited[i]=true
            while(head<tail){val j=q[head++]; val x=j%w;val y=j/w;for(k in intArrayOf(if(x>0)j-1 else -1,if(x<w-1)j+1 else -1,if(y>0)j-w else -1,if(y<h-1)j+w else -1)) if(k>=0&&mask[k]&&!visited[k]){visited[k]=true;q[tail++]=k}}
            if(tail<max(12,(w*.22).toInt())) for(j in 0 until tail)mask[q[j]]=false
        }
        // Fill enclosed texture holes, without filling free-space cavities or border gaps.
        visited.fill(false)
        for(i in mask.indices) if(!mask[i]&&!visited[i]) {var head=0;var tail=1;var border=false;q[0]=i;visited[i]=true
            while(head<tail){val j=q[head++];val x=j%w;val y=j/w;if(x==0||x==w-1||y==0||y==h-1)border=true
                for(k in intArrayOf(if(x>0)j-1 else -1,if(x<w-1)j+1 else -1,if(y>0)j-w else -1,if(y<h-1)j+w else -1))if(k>=0&&!mask[k]&&!visited[k]){visited[k]=true;q[tail++]=k}}
            if(!border&&tail<64)for(j in 0 until tail)mask[q[j]]=true
        }
        val stride=w+1;val next=HashMap<Int,MutableList<Int>>()
        fun add(a:Int,b:Int){next.getOrPut(a){mutableListOf()}.add(b)}
        fun solid(x:Int,y:Int)=x in 0 until w&&y in 0 until h&&mask[y*w+x]
        for(y in 0 until h)for(x in 0 until w)if(solid(x,y)) {val a=y*stride+x;val b=a+1;val c=b+stride;val d=a+stride
            if(!solid(x,y-1))add(a,b);if(!solid(x+1,y))add(b,c);if(!solid(x,y+1))add(c,d);if(!solid(x-1,y))add(d,a)
        }
        fun point(i:Int)=V(min(f.width.toDouble(),(i%stride*step).toDouble()),min(f.height.toDouble(),(i/stride*step).toDouble()))
        val edges=mutableListOf<Edge>()
        while(next.isNotEmpty()) {val start=next.keys.first();var current=start;var prev=-1;val path=mutableListOf<V>();var closed=false
            do {path.add(point(current));val opts=next[current]?:break
                // Prefer right turn when two solid regions touch only at a corner.
                val dest=if(opts.size==1||prev<0)opts[0] else opts.maxByOrNull{val a=point(current)-point(prev);val b=point(it)-point(current);atan2(a.cross(b),a.dot(b))}!!
                opts.remove(dest);if(opts.isEmpty())next.remove(current);prev=current;current=dest
                if(current==start){closed=true;break}
            }while(path.size<(w+1)*(h+1)*2)
            if(!closed||path.size<4)continue
            val far=path.indices.maxByOrNull{(path[it]-path[0]).length()}!!
            val a=simplify(path.subList(0,far+1),step*2.8); val b=simplify(path.subList(far,path.size)+path.first(),step*2.8)
            var poly=a.dropLast(1)+b.dropLast(1)
            // A nearly rectangular component is often a platform partly occluded by the player.
            // Fit each edge to the median boundary sample instead of the protruding sprite.
            val minX=path.minOf{it.x};val maxX=path.maxOf{it.x};val minY=path.minOf{it.y};val maxY=path.maxOf{it.y}
            val bw=maxX-minX;val bh=maxY-minY
            val area=path.indices.sumOf{path[it].cross(path[(it+1)%path.size])}/2
            if(bw>step*3&&bh>step*3&&abs(area)/(bw*bh)>.86&&poly.size<=8){
                fun med(xs:List<Double>)=xs.sorted().let{it[it.size/2]}
                val l=med(path.filter{it.x<=minX+bw*.12}.map{it.x});val r=med(path.filter{it.x>=maxX-bw*.12}.map{it.x})
                val t=med(path.filter{it.y<=minY+bh*.2}.map{it.y});val btm=med(path.filter{it.y>=maxY-bh*.2}.map{it.y})
                if(r>l&&btm>t){val rect=listOf(V(l,t),V(r,t),V(r,btm),V(l,btm));poly=if(area>0)rect else rect.reversed()}
            }
            poly=ConstrainedFit.fit(poly,path,step.toDouble())
            if(poly.size>=3)for(i in poly.indices){val p=poly[i];val t=poly[(i+1)%poly.size];if((p-t).length()>1)edges.add(Edge(p,t))}
        }
        return Scene(f.width,f.height,edges)
    }
    private fun simplify(p:List<V>,tol:Double):List<V> {if(p.size<=2)return p;val a=p.first();val b=p.last();val d=b-a;val len=d.length();var best=0.0;var idx=0
        for(i in 1 until p.lastIndex){val dist=if(len<1e-8)(p[i]-a).length() else abs((p[i]-a).cross(d))/len;if(dist>best){best=dist;idx=i}}
        return if(best>tol) simplify(p.subList(0,idx+1),tol).dropLast(1)+simplify(p.subList(idx,p.size),tol) else listOf(a,b)
    }
    // Detect individual dashes rather than treating all yellow pixels as one line.
    // The guide can extend below the playable area; bullet trails and HUD icons are not guides.
    fun aim(f:Frame,evidence:AimEvidence?=null):Ray? = dashAim(f,evidence) ?: houghAim(f,evidence)
    fun fallbackAim(f:Frame,evidence:AimEvidence?=null):Ray? = houghAim(f,evidence)?.let{refineAim(f,it)}
    // Half-resolution acquisition, followed by full-resolution centerline regression.
    // The expensive global Hough fallback is scheduled independently by the host.
    fun fastAim(f:Frame, scratch:IntArray, evidence:AimEvidence?=null):Ray? {
        val w=f.width/2;val h=f.height/2
        if(w<100||h<100)return dashAim(f)
        require(scratch.size>=w*h)
        for(y in 0 until h){val row=y*2*f.width;for(x in 0 until w)scratch[y*w+x]=f.pixels[row+x*2]}
        val coarse=dashAim(Frame(w,h,scratch),evidence) ?: return dashAim(f,evidence)
        val estimate=Ray(coarse.origin*2.0,coarse.direction)
        evidence?.apply { anchor=anchor?.times(2.0); this.coarse=estimate }
        return refineAim(f,estimate)
    }
    private fun refineAim(f:Frame,estimate:Ray):Ray {
        val d=estimate.direction;val o=estimate.origin
        val n=V(-d.y,d.x);val scale=f.width/706.0;val r=ceil(5*scale).toInt().coerceAtLeast(3)
        var count=0;var sx=0.0;var sy=0.0;var xx=0.0;var xy=0.0;var yy=0.0
        // Scan a narrow strip in native resolution, one image row or column at a time.
        fun sample(x:Int,y:Int){if(x !in 0 until f.width||y !in (f.height*.047).toInt() until f.height)return
            val c=f.pixels[y*f.width+x];val rr=red(c);val g=green(c);val b=blue(c)
            if(rr<=165||g<=195||b>=140||rr-b<=85||g-b<=85||rr-g>=75||g-rr>=80)return
            val dx=x-o.x;val dy=y-o.y;if(dx*d.x+dy*d.y< -3*scale||abs(dx*n.x+dy*n.y)>r)return
            count++;sx+=x;sy+=y;xx+=x.toDouble()*x;xy+=x.toDouble()*y;yy+=y.toDouble()*y
        }
        if(abs(d.x)>=abs(d.y)){for(x in 0 until f.width){val y=(o.y+(x-o.x)*d.y/d.x).roundToInt();for(k in -r..r)sample(x,y+k)}}
        else {for(y in 0 until f.height){val x=(o.x+(y-o.y)*d.x/d.y).roundToInt();for(k in -r..r)sample(x+k,y)}}
        if(count<40)return Ray(o,d)
        val mean=V(sx/count,sy/count);val a=xx/count-mean.x*mean.x;val b=xy/count-mean.x*mean.y;val c=yy/count-mean.y*mean.y
        if(a+c<200*scale*scale)return Ray(o,d)
        val theta=.5*atan2(2*b,a-c);var refined=V(cos(theta),sin(theta));if(refined.dot(d)<0)refined=refined*(-1.0)
        if(refined.dot(d)<.9995)return Ray(o,d)
        val normal=V(-refined.y,refined.x)
        return Ray(o+normal*((mean-o).dot(normal)),refined)
    }
    private fun dashAim(f:Frame,evidence:AimEvidence?=null):Ray? {
        data class Dash(val center:V,val axis:V,val half:Double)
        val scale=f.width/706.0;val w=f.width;val h=f.height
        val top=(h*.047).toInt();val work=dashWork.get().getOrPut(w*h){DashWorkspace(w*h)};val mask=work.mask
        val greens=ArrayList<V>()
        for(y in top until h)for(x in 0 until w){val c=f.pixels[y*w+x];val r=red(c);val g=green(c);val b=blue(c)
            mask[y*w+x]=r>165&&g>195&&b<140&&r-b>85&&g-b>85&&r-g<75&&g-r<80
            if(y<h*.81&&x%3==0&&y%3==0&&darkGreen(c))greens.add(V(x.toDouble(),y.toDouble()))
        }
        val q=work.queue;val dashes=ArrayList<Dash>()
        for(i in top*w until mask.size)if(mask[i]){var head=0;var tail=1;q[0]=i;mask[i]=false
            var sx=0.0;var sy=0.0;var xx=0.0;var xy=0.0;var yy=0.0
            while(head<tail){val j=q[head++];val x=j%w;val y=j/w;sx+=x;sy+=y;xx+=x.toDouble()*x;xy+=x.toDouble()*y;yy+=y.toDouble()*y
                for(dy in -1..1)for(dx in -1..1){val nx=x+dx;val ny=y+dy;if(nx !in 0 until w||ny !in top until h)continue;val k=ny*w+nx;if(mask[k]){mask[k]=false;q[tail++]=k}}
            }
            if(tail<max(4.0,22*scale*scale)||tail>220*scale*scale)continue
            val mean=V(sx/tail,sy/tail);val a=xx/tail-mean.x*mean.x;val b=xy/tail-mean.x*mean.y;val c=yy/tail-mean.y*mean.y
            val angle=.5*atan2(2*b,a-c);val axis=V(cos(angle),sin(angle));val eig=hypot(a-c,2*b)
            val major=(a+c+eig)/2;val minor=max(.1,(a+c-eig)/2)
            if(sqrt(major/minor) !in 1.45..7.0||sqrt(major)*sqrt(12.0) !in (8*scale)..(24*scale))continue
            val half=(0 until tail).maxOf{abs((V((q[it]%w).toDouble(),(q[it]/w).toDouble())-mean).dot(axis))}
            dashes.add(Dash(mean,axis,half))
        }
        evidence?.candidates=dashes.size
        if(dashes.size<3)return null
        var best=emptyList<Dash>();var bestScore=0.0
        for(i in dashes.indices)for(j in i+1 until dashes.size){val a=dashes[i];val b=dashes[j];val delta=b.center-a.center;if(delta.length()<35*scale)continue;val d=delta.unit()
            if(abs(a.axis.dot(d))<.94||abs(b.axis.dot(d))<.94)continue
            val inliers=dashes.filter{abs((it.center-a.center).cross(d))<3*scale&&abs(it.axis.dot(d))>.94}
            if(inliers.size<3)continue
            val ts=inliers.map{(it.center-a.center).dot(d)}.sorted();val span=ts.last()-ts.first()
            // Game dashes have a regular pitch, unlike projectile glow and ammunition icons.
            val regular=ts.zipWithNext().count{(l,r)->val gap=(r-l)/(26*scale);abs(gap-round(gap))<.16&&gap>.7}
            if(regular<2)continue
            val score=(inliers.size+regular)*sqrt(span)
            if(score>bestScore){bestScore=score;best=inliers}
        }
        evidence?.inliers=best.size
        if(best.size<3)return null
        val mean=best.map{it.center}.reduce{a,b->a+b}*(1.0/best.size);var xx=0.0;var xy=0.0;var yy=0.0
        for(dash in best){val p=dash.center-mean;xx+=p.x*p.x;xy+=p.x*p.y;yy+=p.y*p.y}
        val angle=.5*atan2(2*xy,xx-yy);var d=V(cos(angle),sin(angle))
        val lo=best.minByOrNull{(it.center-mean).dot(d)}!!;val hi=best.maxByOrNull{(it.center-mean).dot(d)}!!
        // Locate the green player cloak as a dense cluster; resolve direction by projection from player to dash chain.
        val bins=HashMap<Pair<Int,Int>,Int>();val cell=24*scale
        for(p in greens){val key=(p.x/cell).toInt() to (p.y/cell).toInt();bins[key]=(bins[key]?:0)+1}
        fun anchorScore(p:V):Double {val perp=abs((p-mean).cross(d));val t=(p-mean).dot(d);val l=(lo.center-mean).dot(d);val h=(hi.center-mean).dot(d);val near=min(abs(t-l),abs(t-h));return if(perp<95*scale&&near<115*scale) 1.0/(1+perp/(25*scale)+near/(50*scale)) else 0.0}
        val key=bins.keys.maxByOrNull{k->val p=V((k.first+.5)*cell,(k.second+.5)*cell);val density=(-1..1).sumOf{dx->(-1..1).sumOf{dy->bins[k.first+dx to k.second+dy]?:0}};density*anchorScore(p)}?:return null
        val group=greens.filter{abs(it.x-(key.first+.5)*cell)<cell*1.5&&abs(it.y-(key.second+.5)*cell)<cell*1.5}
        if(group.size<3)return null
        val anchor=group.reduce{a,b->a+b}*(1.0/group.size)
        evidence?.anchor=anchor
        if(anchorScore(anchor)==0.0)return null
        val first=if((mean-anchor).dot(d)>=0)lo else hi.also{d=d*(-1.0)}
        val center=mean+d*((first.center-mean).dot(d))
        return Ray(center-d*(first.half+2*scale),d)
    }
    private fun houghAim(f:Frame,evidence:AimEvidence?=null):Ray? {
        val scale=f.width/706.0; val step=max(1,(2*scale).roundToInt()); val points=ArrayList<V>();val greens=ArrayList<V>()
        for(y in (f.height*.047).toInt() until (f.height*.925).toInt() step step)for(x in 0 until f.width step step){
            val c=f.pixels[y*f.width+x];val r=red(c);val g=green(c);val b=blue(c)
            if(r>145&&g>195&&b<175&&g-b>75&&r-b>55&&g-r<95)points.add(V(x/scale,y/scale))
            if(y<f.height*.81&&darkGreen(c))greens.add(V(x/scale,y/scale))
        }
        if(points.size<25||points.size>15000||greens.size<10)return null
        val bins=HashMap<Pair<Int,Int>,Int>();for(p in greens){val k=(p.x/20).toInt() to (p.y/20).toInt();bins[k]=(bins[k]?:0)+1}
        val anchors=bins.entries.sortedByDescending{it.value}.take(10).map{V((it.key.first+.5)*20,(it.key.second+.5)*20)}
        data class Candidate(val d:V,val n:V,val offset:Double,val score:Double)
        var best:Candidate?=null;val size=2000;val hist=IntArray(size*2)
        for(deg in 0 until 180){val a=deg*PI/180;val d=V(cos(a),sin(a));val n=V(-d.y,d.x);hist.fill(0)
            for(p in points){val k=(p.dot(n)/2).roundToInt()+size;if(k in hist.indices)hist[k]++}
            for(anchor in anchors){val mid=(anchor.dot(n)/2).roundToInt()+size;for(k in (mid-35).coerceAtLeast(2)..(mid+35).coerceAtMost(hist.lastIndex-2)){
                val score=(hist[k-1]+hist[k]+hist[k+1]).toDouble()/(1+abs(k-mid)*.012)
                if(score>(best?.score?:0.0))best=Candidate(d,n,(k-size)*2.0,score)
            }}
        }
        val c=best?:return null;if(c.score<22)return null
        val inliers=points.filter{abs(it.dot(c.n)-c.offset)<4.5};if(inliers.size<25)return null
        val mean=inliers.reduce{a,b->a+b}*(1.0/inliers.size);var xx=0.0;var xy=0.0;var yy=0.0
        for(p in inliers){val v=p-mean;xx+=v.x*v.x;xy+=v.x*v.y;yy+=v.y*v.y}
        val a=.5*atan2(2*xy,xx-yy);var d=V(cos(a),sin(a));val t=inliers.map{(it-mean).dot(d)}.sorted();if(t.last()-t.first()<55)return null
        // Require distinct yellow runs with periodic gaps (reject continuous bullet trails).
        val runs=ArrayList<Pair<Double,Double>>();var start=t.first();var end=start
        for(v in t.drop(1)){if(v-end>4.5){runs.add(start to end);start=v};end=v};runs.add(start to end)
        val good=runs.filter{it.second-it.first in 5.0..25.0};if(good.size<3)return null
        val centers=good.map{(it.first+it.second)/2};if(centers.zipWithNext().count{(l,r)->val gap=(r-l)/26;abs(gap-round(gap))<.24&&gap>.7}<2)return null
        val low=mean+d*t.first();val high=mean+d*t.last();val anchor=anchors.minByOrNull{min((it-low).length(),(it-high).length())}?:return null
        if(abs((anchor-mean).cross(d))>90)return null
        evidence?.anchor=anchor*scale
        if((anchor-low).length()>(anchor-high).length())d=d*(-1.0)
        val first=if((low-mean).dot(d)<(high-mean).dot(d))low else high
        // If near-muzzle dashes were occluded, estimate the origin on the fitted ray near the player.
        val along=(first-anchor).dot(d);val origin=if(along>115)mean+d*((anchor-mean).dot(d)+38)else first-d*2.0
        return Ray(origin*scale,d)
    }

}
