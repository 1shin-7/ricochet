package dev.ricochet.core

import kotlin.math.*

data class Frame(val width: Int,val height: Int,val pixels: IntArray) { init { require(width>0 && height>0 && pixels.size>=width*height) } }
private fun red(c:Int)=c ushr 16 and 255
private fun green(c:Int)=c ushr 8 and 255
private fun blue(c:Int)=c and 255
private fun brick(c:Int):Boolean { val r=red(c);val g=green(c);val b=blue(c);return r>95 && r>g*1.24 && g>b*1.17 && r-b>42 && r-g>28 }
private fun yellow(c:Int):Boolean { val r=red(c);val g=green(c);val b=blue(c);return r>220 && g>188 && b<185 && r-b>65 && g-b>45 && r-g<85 }
private fun darkGreen(c:Int):Boolean {val r=red(c);val g=green(c);val b=blue(c);return g in 45..165 && g>r*1.08 && g>b*1.22 && g-b>19}

object Vision {
    // Downsample, fill decorative mortar, trace oriented grid edges, simplify to real wall segments.
    fun scene(f:Frame):Scene {
        val step=max(2,(f.width/176.0).roundToInt()); val w=(f.width+step-1)/step;val h=(f.height+step-1)/step
        var mask=BooleanArray(w*h){i->val x=min(f.width-1,i%w*step+step/2);val y=min(f.height-1,i/w*step+step/2); y in (f.height*.047).toInt()..(f.height*.824).toInt() && brick(f.pixels[y*f.width+x])}
        // Close small holes horizontally and vertically, preserving separate one-brick gaps.
        fun morph(src:BooleanArray,r:Int,dilate:Boolean):BooleanArray=BooleanArray(src.size){i-> val x=i%w;val y=i/w; var v=!dilate; loop@for(dy in -r..r) for(dx in -r..r){ val xx=x+dx;val yy=y+dy; if(xx !in 0 until w || yy !in 0 until h)continue; if(src[yy*w+xx]==dilate){v=dilate;break@loop} };v}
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
            if(poly.size>=3)for(i in poly.indices){val p=poly[i];val t=poly[(i+1)%poly.size];if((p-t).length()>1)edges.add(Edge(p,t))}
        }
        return Scene(f.width,f.height,edges)
    }
    private fun simplify(p:List<V>,tol:Double):List<V> {if(p.size<=2)return p;val a=p.first();val b=p.last();val d=b-a;val len=d.length();var best=0.0;var idx=0
        for(i in 1 until p.lastIndex){val dist=if(len<1e-8)(p[i]-a).length() else abs((p[i]-a).cross(d))/len;if(dist>best){best=dist;idx=i}}
        return if(best>tol) simplify(p.subList(0,idx+1),tol).dropLast(1)+simplify(p.subList(idx,p.size),tol) else listOf(a,b)
    }
    fun aim(f:Frame):Ray? {
        val scale=f.width/706.0
        val points=ArrayList<V>()
        val greens=ArrayList<V>()
        for(y in (f.height*.047).toInt() until (f.height*.824).toInt()) {
            for(x in 0 until f.width) {
                val color=f.pixels[y*f.width+x]
                if(yellow(color))points.add(V(x.toDouble(),y.toDouble()))
                if(y%3==0&&x%3==0&&darkGreen(color))greens.add(V(x.toDouble(),y.toDouble()))
            }
        }
        if(points.size<60*scale*scale||points.size<2)return null

        // Repeatable RANSAC samples keep the same screenshot stable between frames.
        var seed=points.size
        fun sample():V {
            seed=1664525*seed+1013904223
            return points[(seed ushr 1)%points.size]
        }
        var bestCount=0
        var anchor=points.first()
        var axis=V(1.0,0.0)
        val tolerance=4*scale
        repeat(160) {
            val a=sample()
            val delta=sample()-a
            if(delta.length()<40*scale)return@repeat
            val d=delta.unit()
            val count=points.count{abs((it-a).cross(d))<=tolerance}
            if(count>bestCount) {
                bestCount=count
                anchor=a
                axis=d
            }
        }
        if(bestCount<60*scale*scale)return null
        val inliers=points.filter{abs((it-anchor).cross(axis))<=tolerance}
        val mean=inliers.reduce{a,b->a+b}*(1.0/inliers.size)
        var xx=0.0;var xy=0.0;var yy=0.0
        for(p in inliers){
            val v=p-mean
            xx+=v.x*v.x;xy+=v.x*v.y;yy+=v.y*v.y
        }
        val angle=.5*atan2(2*xy,xx-yy)
        val d=V(cos(angle),sin(angle))
        val lo=inliers.minOf{(it-mean).dot(d)}
        val hi=inliers.maxOf{(it-mean).dot(d)}
        if(hi-lo<50*scale)return null
        fun greenScore(p:V):Double {
            val radius=f.width*.20
            return greens.sumOf{max(0.0,1-(it-p).length()/radius)}
        }
        val a=greenScore(mean+d*lo)
        val b=greenScore(mean+d*hi)
        if(max(a,b)<2||abs(a-b)<max(a,b)*.12)return null
        return if(a>b)Ray(mean+d*(lo-2*scale),d) else Ray(mean+d*(hi+2*scale),d*(-1.0))
    }
}
