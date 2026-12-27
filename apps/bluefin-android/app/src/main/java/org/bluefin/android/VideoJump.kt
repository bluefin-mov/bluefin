package org.bluefin.android

internal object VideoJump {
    const val backKey = "bluefin.playback.jump-back-seconds"
    const val forwardKey = "bluefin.playback.jump-forward-seconds"
    const val defaultSeconds = 10L
    fun seconds(raw: String?): Long? = raw?.takeIf { it.isNotEmpty() && it.all { c -> c in '0'..'9' } }
        ?.toLongOrNull()?.takeIf { it in 1..Long.MAX_VALUE / 1000 }
    fun position(current: Long, duration: Long, seconds: Long, forward: Boolean): Long {
        require(seconds in 1..Long.MAX_VALUE / 1000)
        val at = current.coerceAtLeast(0)
        val delta = seconds * 1000
        return (if (forward) if (at > Long.MAX_VALUE - delta) Long.MAX_VALUE else at + delta
            else if (at < delta) 0 else at - delta).let { if (duration > 0) it.coerceAtMost(duration) else it }
    }
}

internal class VideoJumpSettings(private val read: (String) -> String?, private val write: (String, String) -> Unit) {
    fun get(forward: Boolean): Long = VideoJump.seconds(read(key(forward))) ?: VideoJump.defaultSeconds
    fun save(forward: Boolean, value: String): Long? = VideoJump.seconds(value)?.also { write(key(forward), it.toString()) }
    private fun key(forward: Boolean) = if (forward) VideoJump.forwardKey else VideoJump.backKey
}
