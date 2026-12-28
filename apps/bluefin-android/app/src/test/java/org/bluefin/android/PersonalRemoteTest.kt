package org.bluefin.android

import org.junit.Assert.*
import org.junit.Test

class PersonalRemoteTest {
    private val app = "org.bluefin.android"
    private val browser = RemoteBrowser("org.example.browser", 12001)
    private val gateway = "https://desk.example.org/stream.html?hostId=1&appId=2"

    @Test fun onlyTheDefaultBrowserCanSupplyItsOwnTabsService() {
        assertEquals(browser.name, personalRemoteProvider(app, browser) { requested ->
            assertEquals(browser.name, requested)
            browser
        })
        assertNull(personalRemoteProvider(app, browser) { null })
        assertNull(personalRemoteProvider(app, browser) { browser.copy(name = "org.example.other") })
        assertNull(personalRemoteProvider(app, browser) { browser.copy(uid = 112001) })
        for (invalid in listOf(null, browser.copy(name = ""), browser.copy(name = "android"), browser.copy(name = app))) {
            assertNull(personalRemoteProvider(app, invalid) { error("No fallback provider lookup") })
        }
    }

    @Test fun aCancelledTabNeverReopensOrHandsOffToTheGateway() {
        assertEquals("https://bluefin.mov/#remote", PERSONAL_REMOTE_URL)
        assertNull(remoteDestination(PERSONAL_REMOTE_URL))
        val session = RemoteSession()
        var opens = 0
        fun tap() = session.openPersonal({ opens++; true }) { fail("Unexpected launch failure") }
        tap()
        assertEquals(0, opens)
        session.resume()
        tap()
        tap()
        assertEquals(1, opens)
        assertNull(session.review(gateway))
        assertFalse(session.pause())
        session.resume()
        session.focusGained()
        assertEquals(1, opens)
        tap()
        assertFalse(session.focusLost())
        session.focusGained() // Multi-window return without a pause
        assertEquals(2, opens)
        val review = session.review(gateway)!!
        tap()
        assertEquals(2, opens)
        session.cancel(review)
        session.close()
        session.resume()
        tap()
        assertEquals(2, opens)
    }

    @Test fun missingAndBlockedBrowsersLeaveTheMenuReadyForAnExplicitRetry() {
        val session = RemoteSession().apply { resume() }
        var failures = 0
        session.openPersonal({ false }) { failures++ }
        session.openPersonal({ throw SecurityException() }) { failures++ }
        assertEquals(2, failures)
        var retried = false
        session.openPersonal({ retried = true; true }) { failures++ }
        assertTrue(retried)
        assertEquals(2, failures)
    }

    @Test fun aLateFailureCannotReactivateABackgroundOrClosedMenu() {
        for (close in listOf(false, true)) {
            val session = RemoteSession().apply { resume() }
            session.openPersonal({
                if (close) session.close() else session.pause()
                false
            }) { fail("The menu is no longer active") }
            session.openPersonal({ error("Unexpected retry") }) { fail("Unexpected error") }
            assertNull(session.review(gateway))
        }
    }
}
