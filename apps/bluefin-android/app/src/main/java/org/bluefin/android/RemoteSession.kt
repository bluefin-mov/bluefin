package org.bluefin.android

import java.net.URI

/**
 * All transitions run on the UI thread. Only allowsRequest is also read by
 * WebView's interception thread, which needs one consistent ownership snapshot.
 * A second review of the same destination always has a different identity.
 */
internal class RemoteSession {
    class Review(val url: URI) {
        val publicViewer = url.toASCIIString() == "https://bluefin.mov/remote.html"
        val mapping = url.query?.let { "Desktop " + it.replace("&", ", ") }
            ?: "Bluefin screen viewer"
    }

    interface Viewer {
        fun load(url: URI)
        fun release(rendererGone: Boolean)
    }

    private sealed interface State
    private object Paused : State
    private object Ready : State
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

    fun allowsRequest(review: Review, url: String, mainFrame: Boolean, method: String = "GET"): Boolean {
        val current = state as? Approved ?: return false
        if (current.review !== review || !current.canLoad) return false
        if (mainFrame) return url == review.url.toString()
        if (url.startsWith("https://${review.url.rawAuthority}/")) return true
        // Only the reviewed public receiver uses the fixed Connect policy.
        // A desktop gateway or another hosted page cannot inherit these checks.
        return review.publicViewer && method == "GET" && (
            url == "https://use1-1.relay.n0.iroh.link/ping" ||
                url == "https://usw1-1.relay.n0.iroh.link/ping"
            )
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
