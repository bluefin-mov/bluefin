package org.bluefin.android

/** Keep native decoding responsive on phones and low-memory TV boxes alike. */
internal object VideoPlaybackPolicy {
    const val minimumBufferMs = 15_000
    const val maximumBufferMs = 45_000
    const val startBufferMs = 500
    const val rebufferMs = 2_500

    fun targetBufferBytes(maxHeapBytes: Long): Int = (maxHeapBytes / 3)
        .coerceIn(4L * 1024 * 1024, 64L * 1024 * 1024).toInt()

    fun canRecover(error: Int): Boolean = error in setOf(
        androidx.media3.common.PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED,
        androidx.media3.common.PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT,
        androidx.media3.common.PlaybackException.ERROR_CODE_DECODER_INIT_FAILED,
        androidx.media3.common.PlaybackException.ERROR_CODE_DECODING_FAILED,
        androidx.media3.common.PlaybackException.ERROR_CODE_DECODING_FORMAT_EXCEEDS_CAPABILITIES,
        androidx.media3.common.PlaybackException.ERROR_CODE_DECODING_FORMAT_UNSUPPORTED,
        androidx.media3.common.PlaybackException.ERROR_CODE_DECODING_RESOURCES_RECLAIMED,
        androidx.media3.common.PlaybackException.ERROR_CODE_AUDIO_TRACK_INIT_FAILED,
        androidx.media3.common.PlaybackException.ERROR_CODE_AUDIO_TRACK_WRITE_FAILED,
        androidx.media3.common.PlaybackException.ERROR_CODE_AUDIO_TRACK_OFFLOAD_INIT_FAILED,
        androidx.media3.common.PlaybackException.ERROR_CODE_AUDIO_TRACK_OFFLOAD_WRITE_FAILED,
    )

    /** Recover below both observed delivery speed and the stalled source.
     * HLS continues adapting normally; this is for a single direct rendition. */
    fun recoveryBitrate(estimatedBitsPerSecond: Long, sourceBitsPerSecond: Long): Long {
        val delivery = if (estimatedBitsPerSecond > 0) estimatedBitsPerSecond.coerceAtMost(200_000_000) * 7 / 10 else 3_000_000
        val source = if (sourceBitsPerSecond > 0) sourceBitsPerSecond.coerceAtMost(200_000_000) * 6 / 10 else 12_000_000
        return minOf(delivery, source, 12_000_000).coerceIn(320_000, 12_000_000)
    }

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

/** Capture source-specific selections before retiring a stalled decoder. */
internal fun recoveryPlaybackRequest(itemId: String, previous: org.json.JSONObject, positionMs: Long,
    observed: org.json.JSONObject, estimate: Long, network: String): org.json.JSONObject {
    val offset = previous.optLong("startOffsetTicks")
    require(positionMs >= 0 && offset >= 0 && positionMs <= (Long.MAX_VALUE - offset) / 10_000) { "Invalid playback position" }
    val request = org.json.JSONObject().put("itemId", itemId).put("mediaType", "Video")
        .put("mediaSourceId", previous.getString("mediaSourceId"))
        .put("startTicks", positionMs * 10_000 + offset).put("fullVideoTimeline", true)
        .put("adaptivePlayback", true).put("compatibilityPlayback", true).put("networkClass", network)
        .put("recoveryBitrate", VideoPlaybackPolicy.recoveryBitrate(estimate, previous.optJSONObject("source")?.optLong("Bitrate") ?: 0))
        .put("androidCapabilities", observed)
    for (key in listOf("audioStreamIndex", "subtitleStreamIndex")) {
        if (previous.has(key) && !previous.isNull(key)) request.put(key, previous.get(key))
    }
    return request
}
