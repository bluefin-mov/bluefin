package org.bluefin.android

/** One foreground decoder owns its attached surface. A late disposal cannot
 * clear a surface that has already moved to another decoder. */
internal class VideoSurfaceOwner<P : Any, S : Any>(
    private val player: P,
    private val current: (S) -> P?,
    private val set: (S, P?) -> Unit
) {
    private var surface: S? = null
    private var closed = false

    fun attach(next: S) {
        if (closed) return
        if (surface !== next) surface?.let { detach(it) }
        surface = next
        if (current(next) !== player) set(next, player)
    }

    fun detach(old: S) {
        if (surface !== old) return
        if (current(old) === player) set(old, null)
        surface = null
    }

    fun close() {
        if (closed) return
        closed = true
        surface?.let { detach(it) }
    }
}
