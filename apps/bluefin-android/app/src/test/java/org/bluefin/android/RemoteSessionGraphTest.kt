package org.bluefin.android

import java.net.URI
import java.util.ArrayDeque
import org.junit.Assert.*
import org.junit.Test

/** Finite observable state graph, including a retained previous review identity. */
class RemoteSessionGraphTest {
    private enum class Phase { PAUSED, READY, REVIEW, APPROVED, CLOSED }
    private enum class Event {
        RESUME, REVIEW_A, REVIEW_B, BAD_REVIEW, CANCEL, OLD_CANCEL,
        APPROVE_FOCUSED, APPROVE_UNFOCUSED, APPROVE_CHANGED, OLD_APPROVE,
        FOCUS, COOKIES, OLD_COOKIES, FAIL, GONE, OLD_FAIL, DISCONNECT,
        OLD_DISCONNECT, BLUR, PAUSE, CLOSE
    }
    private val links = listOf(
        "https://desk.example.org/stream.html?hostId=7&appId=9",
        "https://desk.example.org/stream.html?hostId=7&appId=10",
    )

    private class Viewer : RemoteSession.Viewer {
        val loads = mutableListOf<URI>()
        val releases = mutableListOf<Boolean>()
        val expectedLoads = mutableListOf<URI>()
        val expectedReleases = mutableListOf<Boolean>()
        override fun load(url: URI) { loads += url }
        override fun release(rendererGone: Boolean) { releases += rendererGone }
    }
    private data class Handle(val review: RemoteSession.Review, val link: Int)
    private inner class Run {
        val session = RemoteSession()
        var phase = Phase.PAUSED
        var focused = false
        var cookies = false
        var latest: Handle? = null
        var previous: Handle? = null
        var active: Viewer? = null
        val viewers = mutableListOf<Viewer>()

        // Identities are renamed by relative age. All reviewed URLs come from
        // two mappings at the same origin, so replacement cannot be inferred
        // from an origin comparison. Side effects retain their real identities.
        fun key() = listOf(phase, focused, cookies, latest?.link, previous?.link).joinToString("/")
        private fun release(gone: Boolean) {
            active?.expectedReleases?.add(gone)
            active = null
            focused = false
            cookies = false
        }
        private fun closeExpected() { release(false); phase = Phase.CLOSED }
        private fun loadExpected() {
            if (focused && cookies) active!!.expectedLoads += URI(links[latest!!.link])
        }
        private fun review(index: Int) {
            val permitted = phase == Phase.READY
            val actual = session.review(links[index])
            assertEquals(permitted, actual != null)
            if (actual != null) {
                assertNotSame(latest?.review, actual)
                assertNotSame(previous?.review, actual)
                previous = latest
                latest = Handle(actual, index)
                phase = Phase.REVIEW
            }
        }
        private fun approve(old: Boolean, focus: Boolean, changed: Boolean) {
            val handle = (if (old) previous else latest) ?: return
            val viewer = Viewer().also { viewers += it }
            val address = links[if (changed) 1 - handle.link else handle.link]
            val expected = !old && phase == Phase.REVIEW && !changed
            assertEquals(expected, session.approve(handle.review, address, viewer, focus))
            if (!old && phase == Phase.REVIEW) {
                if (changed) phase = Phase.READY else {
                    phase = Phase.APPROVED
                    focused = focus
                    cookies = false
                    active = viewer
                }
            }
        }
        fun step(event: Event) {
            when (event) {
                Event.RESUME -> { session.resume(); if (phase == Phase.PAUSED) phase = Phase.READY }
                Event.REVIEW_A -> review(0)
                Event.REVIEW_B -> review(1)
                Event.BAD_REVIEW -> assertNull(session.review("http://desk.example.org/remote.html"))
                Event.CANCEL, Event.OLD_CANCEL -> {
                    val old = event == Event.OLD_CANCEL
                    (if (old) previous else latest)?.let { session.cancel(it.review) }
                    if (!old && phase == Phase.REVIEW) phase = Phase.READY
                }
                Event.APPROVE_FOCUSED -> approve(false, true, false)
                Event.APPROVE_UNFOCUSED -> approve(false, false, false)
                Event.APPROVE_CHANGED -> approve(false, true, true)
                Event.OLD_APPROVE -> approve(true, true, false)
                Event.FOCUS -> {
                    session.focusGained()
                    if (phase == Phase.APPROVED && !focused) { focused = true; loadExpected() }
                }
                Event.COOKIES, Event.OLD_COOKIES -> {
                    val old = event == Event.OLD_COOKIES
                    (if (old) previous else latest)?.let { session.cookiesCleared(it.review) }
                    if (!old && phase == Phase.APPROVED && !cookies) { cookies = true; loadExpected() }
                }
                Event.FAIL, Event.GONE, Event.OLD_FAIL -> {
                    val old = event == Event.OLD_FAIL
                    val handle = if (old) previous else latest
                    val expected = !old && phase == Phase.APPROVED
                    if (handle != null) assertEquals(expected, session.fail(handle.review, event == Event.GONE))
                    if (expected) { release(event == Event.GONE); phase = Phase.READY }
                }
                Event.DISCONNECT, Event.OLD_DISCONNECT -> {
                    val old = event == Event.OLD_DISCONNECT
                    val handle = if (old) previous else latest
                    val expected = !old && phase == Phase.APPROVED
                    if (handle != null) assertEquals(expected, session.disconnect(handle.review))
                    if (expected) closeExpected()
                }
                Event.BLUR -> {
                    val expected = phase == Phase.APPROVED
                    assertEquals(expected, session.focusLost())
                    if (expected) closeExpected()
                }
                Event.PAUSE -> {
                    val expected = phase == Phase.APPROVED
                    assertEquals(expected, session.pause())
                    if (expected) closeExpected() else if (phase != Phase.CLOSED) phase = Phase.PAUSED
                }
                Event.CLOSE -> { session.close(); closeExpected() }
            }
            for (handle in listOfNotNull(latest, previous)) {
                for (url in links) {
                    val live = handle === latest && phase == Phase.APPROVED && focused && cookies
                    assertEquals(live && url == links[handle.link], session.allowsRequest(handle.review, url, true))
                    assertEquals(live, session.allowsRequest(handle.review, url, false))
                    assertFalse(session.allowsRequest(handle.review, "https://other.example.org/remote.html", false))
                }
            }
            for (viewer in viewers) {
                assertEquals(viewer.expectedLoads, viewer.loads)
                assertEquals(viewer.expectedReleases, viewer.releases)
                assertTrue(viewer.loads.size <= 1)
                assertTrue(viewer.releases.size <= 1)
            }
        }
    }

    @Test fun everyReachableAbstractStatePreservesReviewAndViewerOwnership() {
        val queue = ArrayDeque<List<Event>>()
        queue.add(emptyList())
        val reached = mutableSetOf(Run().key())
        var edges = 0
        var longest = 0
        while (queue.isNotEmpty()) {
            val trace = queue.removeFirst()
            for (event in Event.entries) {
                val run = Run()
                try {
                    for (prior in trace) run.step(prior)
                    run.step(event)
                } catch (failure: AssertionError) {
                    throw AssertionError("Remote transition ${trace + event}", failure)
                }
                edges++
                if (reached.add(run.key())) {
                    queue.add(trace + event)
                    longest = maxOf(longest, trace.size + 1)
                }
            }
        }
        // Detect an accidental reduction of the graph or its event alphabet.
        assertEquals(51, reached.size)
        assertEquals(1071, edges)
        assertEquals(6, longest)
        println("Remote graph checked ${reached.size} abstract states, $edges edges, representative depth $longest")
    }
}
