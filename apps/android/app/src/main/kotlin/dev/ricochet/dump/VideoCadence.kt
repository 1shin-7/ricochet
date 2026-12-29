package dev.ricochet.dump

/** Select source frames without changing their presentation timestamps. */
class VideoCadence(fps: Int) {
    private val intervalUs = 1_000_000L / fps
    private var nextUs = -1L

    fun accept(us: Long): Boolean {
        // Keep the phase through jitter. A late arrival must not shift every future deadline.
        if (nextUs < 0 || us - nextUs >= intervalUs) nextUs = us
        if (us + intervalUs / 2 < nextUs) return false
        nextUs += intervalUs
        return true
    }
}
