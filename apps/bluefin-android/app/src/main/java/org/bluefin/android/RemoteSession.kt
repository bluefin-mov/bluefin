package org.bluefin.android

import java.net.URI

/**
 * All transitions run on the UI thread. Only allowsRequest is also read by
 * WebView's interception thread, which needs one consistent ownership snapshot.
 * A second review of the same destination always has a different identity.
 */
internal class RemoteSession {
    class Review(val url: URI) {
        val mapping = "Desktop " + url.query.orEmpty().replace("&", ", ")
    }

    interface Viewer {
        fun load(url: URI)
        fun release(rendererGone: Boolean)
    }

    private sealed interface State
    private object Paused : State
    private object Ready : State
    private object OpeningPersonal : State
    private class Reviewing(val review: Review) : State
    private data class Approved(
        val review: Review,
        val viewer: Viewer,
        val focused: Boolean,
        val cookiesCleared: Boolean = false
    ) : State {
        val canLoad get() = focused && cookiesCleared
    }
    private object Closed : State

    @Volatile private var state: State = Paused

    fun resume() {
        if (state === Paused) state = Ready
    }

    // One explicit activation per trip to the browser. Back or cancellation
    // only resumes the menu. There is no browser result to import or replay.
    fun openPersonal(launch: () -> Boolean, unavailable: () -> Unit) {
        if (state !== Ready) return
        state = OpeningPersonal
        val opened = try {
            launch()
        } catch (_: RuntimeException) {
            // The default browser can disappear or be denied by profile policy.
            false
        }
        if (!opened && state === OpeningPersonal) {
            state = Ready
            unavailable()
        }
    }

    fun review(address: String): Review? {
        if (state !== Ready) return null
        val url = remoteDestination(address.trim()) ?: return null
        return Review(url).also { state = Reviewing(it) }
    }

    fun cancel(review: Review) {
        if ((state as? Reviewing)?.review === review) state = Ready
    }

    fun approve(review: Review, address: String, viewer: Viewer, focused: Boolean): Boolean {
        if ((state as? Reviewing)?.review !== review) return false
        if (remoteDestination(address.trim()) != review.url) {
            state = Ready
            return false
        }
        state = Approved(review, viewer, focused)
        return true
    }

    // The review dialog temporarily owns focus. Neither its dismissal nor
    // cookie removal on its own authorizes loading the approved page.
    fun focusGained() {
        // In split screen both activities may stay resumed during a tab visit.
        if (state === OpeningPersonal) state = Ready
        val current = state as? Approved ?: return
        if (!current.focused) advance(current.copy(focused = true))
    }

    fun cookiesCleared(review: Review) {
        val current = state as? Approved ?: return
        if (current.review === review && !current.cookiesCleared) advance(current.copy(cookiesCleared = true))
    }

    private fun advance(next: Approved) {
        state = next
        if (next.canLoad) next.viewer.load(next.review.url)
    }

    fun allowsRequest(review: Review, url: String, mainFrame: Boolean): Boolean {
        val current = state as? Approved ?: return false
        if (current.review !== review || !current.canLoad) return false
        if (mainFrame) return url == review.url.toString()
        return url.startsWith("https://${review.url.rawAuthority}/")
    }

    // Revoke ownership before invoking platform methods. They can synchronously
    // report another failure, and a renderer that is gone must not be stopped.
    fun fail(review: Review, rendererGone: Boolean = false): Boolean {
        val current = state as? Approved ?: return false
        if (current.review !== review) return false
        state = Ready
        current.viewer.release(rendererGone)
        return true
    }

    fun disconnect(review: Review): Boolean {
        if ((state as? Approved)?.review !== review) return false
        close()
        return true
    }

    fun focusLost(): Boolean {
        if (state !is Approved) return false
        close()
        return true
    }

    fun pause(): Boolean {
        if (focusLost()) return true
        if (state !== Closed) state = Paused
        return false
    }

    fun close() {
        val current = state
        state = Closed
        if (current is Approved) current.viewer.release(rendererGone = false)
    }
}
