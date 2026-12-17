package dev.ricochet.core

/** Material masks use zero for sky and four bits for solid triangle quadrants.
 * An obscured observation has no vote, even when its provisional shape is usable.
 */
class GridFusion {
    private var stable = IntArray(0)
    private var known = BooleanArray(0)
    private var candidate = IntArray(0)
    private var votes = IntArray(0)
    private var retry = BooleanArray(0)
    var generation = 0L
        private set

    fun reset() {
        stable = IntArray(0)
        known = BooleanArray(0)
        candidate = IntArray(0)
        votes = IntArray(0)
        retry = BooleanArray(0)
        generation++
    }

    internal fun baseline(only: IntArray?) = if (only == null) null else stable.copyOf()
    internal fun pending() = retry.indices.filter { retry[it] }.toIntArray()

    fun update(cells:IntArray, occlusion:DoubleArray?=null, coverage:DoubleArray?=null):IntArray =
        observe(cells, occlusion ?: DoubleArray(cells.size), IntArray(cells.size){it}, coverage)

    internal fun observe(cells:IntArray, occlusion:DoubleArray, sampled:IntArray, coverage:DoubleArray?):IntArray {
        fun reliable(i:Int) = occlusion[i]<=.06 && (coverage==null || coverage[i]>=.70)
        val full = sampled.size == cells.size
        if (stable.size != cells.size || (full && sampled.count {
                known[it] && reliable(it) && stable[it] != cells[it]
            } > cells.size * .09)) {
            reset()
            stable = cells.copyOf()
            known = BooleanArray(cells.size)
            candidate = IntArray(cells.size)
            votes = IntArray(cells.size)
            retry = BooleanArray(cells.size)
        }
        for (i in sampled) {
            val value = cells[i]
            if (!reliable(i)) {
                retry[i] = !known[i] || stable[i] != value || votes[i] > 0
                continue
            }
            if (!known[i] || stable[i] == value) {
                stable[i] = value
                known[i] = true
                retry[i] = false
                votes[i] = 0
            } else {
                if (candidate[i] != value) {
                    candidate[i] = value
                    votes[i] = 0
                }
                retry[i] = ++votes[i] < 3
                if (!retry[i]) {
                    stable[i] = value
                    votes[i] = 0
                }
            }
        }
        return stable.copyOf()
    }
}

data class GridReport(
    val sampled: IntArray,
    val observed: IntArray,
    val resolved: IntArray,
    val occlusion: DoubleArray,
    val confidence: DoubleArray,
    val pending: IntArray
) {
    /** Row-major tile index, observed mask, committed mask, obstruction and usable sample percentages. */
    fun describe():String = buildString {
        append("index:observed/resolved/glow%/coverage% ")
        for (i in sampled) {
            append(i).append(':')
            if (occlusion[i] > .06 || confidence[i]<.70) append('?')
            append(observed[i]).append('/').append(resolved[i]).append('/')
            append((occlusion[i]*100).toInt()).append('/').append((confidence[i]*100).toInt()).append(' ')
        }
    }
}
