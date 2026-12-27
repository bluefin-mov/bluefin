package org.bluefin.android

import java.net.URI
import org.junit.Assert.*
import org.junit.Test

class RemoteSessionTest {
    private val link = "https://desk.example.org/stream.html?hostId=7&appId=9"
    private val viewerLink = "https://desk.example.org/remote.html"

    private class Viewer : RemoteSession.Viewer {
        val loads = mutableListOf<URI>()
        val releases = mutableListOf<Boolean>()
        var onRelease: () -> Unit = {}

        override fun load(url: URI) {
            check(releases.isEmpty())
            loads.add(url)
        }

        override fun release(rendererGone: Boolean) {
            releases.add(rendererGone)
            onRelease()
        }
    }

    @Test fun relayChecksBelongOnlyToTheActivePublicViewer() {
        val publicPage = "https://bluefin.mov/remote.html"
        val pings = listOf("https://use1-1.relay.n0.iroh.link/ping", "https://usw1-1.relay.n0.iroh.link/ping")
        val session = RemoteSession().apply { resume() }
        for (page in listOf(publicPage, publicPage, viewerLink, link, publicPage.replace(".mov", ".mov.example.org"),
                publicPage.replace(".mov", ".mov:8443"), link.replace("desk.example.org", "bluefin.mov"))) {
            val review = session.review(page)!!
            assertFalse(session.allowsRequest(review, pings.first(), false))
            assertTrue(session.approve(review, page, Viewer(), false))
            session.cookiesCleared(review)
            assertFalse(session.allowsRequest(review, pings.first(), false))
            session.focusGained()
            for (ping in pings) {
                assertEquals(page == publicPage, session.allowsRequest(review, ping, false, "GET"))
                assertFalse(session.allowsRequest(review, ping, true))
                assertFalse(session.allowsRequest(review, ping, false, "POST"))
                for (other in listOf("$ping?device=1", "$ping/", "$ping#frag",
                        ping.replace("/ping", "/"), ping.replace(".link/", ".link.example.org/"))) {
                    assertFalse(session.allowsRequest(review, other, false))
                }
            }
            assertTrue(session.fail(review))
            assertFalse(session.allowsRequest(review, pings.first(), false))
        }
    }

    @Test fun exactReviewMustStillBeCurrentAtConsent() {
        val session = RemoteSession()
        val viewer = Viewer()
        assertNull(session.review(link))
        session.resume()
        assertNull(session.review("http://desk.example.org/remote.html"))
        val cancelled = session.review(link)!!
        assertNull(session.review(link))
        session.cancel(cancelled)
        val same = session.review(link)!!
        assertFalse(session.approve(cancelled, link, viewer, true))
        session.cancel(cancelled)
        assertEquals("Desktop hostId=7, appId=9", same.mapping)
        assertFalse(session.approve(same, link.dropLast(1) + "8", viewer, true))
        assertFalse(session.approve(same, link, viewer, true))
        for (changed in listOf(viewerLink, link.replace("desk.", "other."), link + "&token=x")) {
            assertFalse(session.approve(session.review(link)!!, changed, viewer, true))
        }
        val hosted = session.review(viewerLink)!!
        assertEquals("Bluefin screen viewer", hosted.mapping)
        assertFalse(session.pause())
        session.resume()
        assertFalse(session.approve(hosted, viewerLink, viewer, true))
        session.cookiesCleared(hosted)
        session.close()
        assertTrue(viewer.loads.isEmpty() && viewer.releases.isEmpty())
    }

    @Test fun onlyTheActiveReviewedPageAndItsOriginCanLoad() {
        val session = RemoteSession().apply { resume() }
        val review = session.review(link.replace("desk.example.org", "DESK.Example.org:443"))!!
        val viewer = Viewer()
        assertEquals("desk.example.org", review.url.rawAuthority)
        assertTrue(session.approve(review, link, viewer, focused = true))
        session.cancel(review) // Dialog dismissal after Connect
        assertFalse(session.allowsRequest(review, link, true))
        session.cookiesCleared(review)
        assertTrue(session.allowsRequest(review, link, true))
        assertFalse(session.allowsRequest(review, viewerLink, true))
        assertTrue(session.allowsRequest(review, viewerLink, false))
        for (target in listOf("http://desk.example.org/", "https://desk.example.org.evil.example/",
            "https://desk.example.org@other.example/", "https://desk.example.org:9443/", "file:///tmp")) {
            assertFalse(session.allowsRequest(review, target, false))
        }
        assertEquals(listOf(URI(link)), viewer.loads)
        assertTrue(session.disconnect(review))
        assertFalse(session.allowsRequest(review, link, true))
        assertFalse(session.allowsRequest(review, viewerLink, false))
        session.resume()
        assertNull(session.review(link))
    }

    @Test fun releaseRevokesOwnershipBeforeReentrantCallbacksAndSameAddressRetry() {
        val session = RemoteSession().apply { resume() }
        val stale = session.review(link)!!
        val first = Viewer()
        first.onRelease = {
            session.cookiesCleared(stale)
            assertFalse(session.fail(stale))
            assertFalse(session.disconnect(stale))
            assertFalse(session.allowsRequest(stale, link, true))
        }
        assertTrue(session.approve(stale, link, first, focused = true))
        assertTrue(session.fail(stale, rendererGone = true))
        val current = session.review(link)!!
        val second = Viewer()
        assertTrue(session.approve(current, link, second, focused = true))
        session.cookiesCleared(stale)
        assertTrue(second.loads.isEmpty())
        session.cookiesCleared(current)
        assertFalse(session.fail(stale, rendererGone = true))
        assertFalse(session.disconnect(stale))
        assertFalse(session.allowsRequest(stale, link, true))
        assertTrue(session.allowsRequest(current, link, true))
        assertTrue(first.loads.isEmpty())
        assertEquals(listOf(true), first.releases)
        assertEquals(listOf(URI(link)), second.loads)
        assertTrue(second.releases.isEmpty())
        session.close()
        assertEquals(listOf(false), second.releases)
    }

    private enum class Event { FOCUS, COOKIES, FAIL, RENDERER_GONE, DISCONNECT, PAUSE, LOST_FOCUS, CLOSE }

    @Test fun allFiveEventTracesAfterConsent() {
        // Every ordering, including repeats and missing events. The first stop
        // wins. Loading is legal once iff both prerequisites precede that stop.
        val events = Event.entries
        val traces = events.size * events.size * events.size * events.size * events.size
        repeat(traces) { code ->
            var remaining = code
            val trace = List(5) {
                events[remaining % events.size].also { remaining /= events.size }
            }
            val session = RemoteSession().apply { resume() }
            val review = session.review(viewerLink)!!
            val viewer = Viewer()
            check(session.approve(review, viewerLink, viewer, focused = false))
            for ((index, event) in trace.withIndex()) {
                when (event) {
                    Event.FOCUS -> session.focusGained()
                    Event.COOKIES -> session.cookiesCleared(review)
                    Event.FAIL -> session.fail(review)
                    Event.RENDERER_GONE -> session.fail(review, rendererGone = true)
                    Event.DISCONNECT -> session.disconnect(review)
                    Event.PAUSE -> session.pause()
                    Event.LOST_FOCUS -> session.focusLost()
                    Event.CLOSE -> session.close()
                }
                val prefix = trace.take(index + 1)
                val beforeStop = prefix.takeWhile { it == Event.FOCUS || it == Event.COOKIES }
                val stop = prefix.getOrNull(beforeStop.size)
                val loaded = Event.FOCUS in beforeStop && Event.COOKIES in beforeStop
                check(viewer.loads.size == (if (loaded) 1 else 0)) { prefix }
                check(viewer.releases == listOfNotNull(stop?.let { it == Event.RENDERER_GONE })) { prefix }
                check(session.allowsRequest(review, viewerLink, true) == (loaded && stop == null)) { prefix }
            }
            session.close()
            check(viewer.releases.size == 1) { trace }
        }
    }
}
