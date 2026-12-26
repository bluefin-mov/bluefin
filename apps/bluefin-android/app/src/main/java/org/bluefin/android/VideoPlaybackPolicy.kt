package org.bluefin.android

/** Keep native decoding responsive on phones and low-memory TV boxes alike. */
internal object VideoPlaybackPolicy {
    const val minimumBufferMs = 15_000
    const val maximumBufferMs = 45_000
    const val startBufferMs = 500
    const val rebufferMs = 2_500

    fun targetBufferBytes(maxHeapBytes: Long): Int = (maxHeapBytes / 3)
        .coerceIn(4L * 1024 * 1024, 64L * 1024 * 1024).toInt()

    fun startPositionMs(positionTicks: Long, offsetTicks: Long): Long {
        val position = positionTicks.coerceAtLeast(0)
        val offset = offsetTicks.coerceAtLeast(0)
        return if (offset >= position) 0 else (position - offset) / 10_000
    }
}

/** A moving buffer is progress even before the first frame can be presented. */
internal class VideoPlaybackWatchdog {
    enum class Action { WAIT, RETRY, FAIL }
    private var progressAt: Long? = null
    private var position = -1L
    private var buffered = -1L
    private var retried = false

    fun poll(now: Long, playing: Boolean, buffering: Boolean, positionMs: Long, bufferedMs: Long): Action {
        val moved = positionMs != position || bufferedMs > buffered
        position = positionMs
        buffered = bufferedMs
        if (!playing || !buffering || moved || progressAt == null) {
            progressAt = now
            return Action.WAIT
        }
        if (now - requireNotNull(progressAt) < 12_000) return Action.WAIT
        progressAt = now
        return if (retried) Action.FAIL else {
            retried = true
            Action.RETRY
        }
    }
}
