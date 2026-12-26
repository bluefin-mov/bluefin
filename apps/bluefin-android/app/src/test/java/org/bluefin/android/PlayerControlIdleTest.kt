package org.bluefin.android

import org.junit.Assert.*
import org.junit.Test

class PlayerControlIdleTest {
    @Test fun pausedAndPlayingVideoShareTheSameFourSecondDeadline() {
        assertEquals(4_000L, PlayerControlIdle.delayMs(true, false, false, false))
        assertEquals(12_000L, PlayerControlIdle.delayMs(true, true, false, false))
    }
    @Test fun dismissingAMenuAlsoRetiresTheTransportAndRevealsOnNewInput() {
        val guide = PlayerGuide()
        guide.menu = "Episodes"
        guide.interact(true)
        assertNull(PlayerControlIdle.delayMs(guide.showing, true, guide.held, false))
        guide.interact(false)
        assertEquals(12_000L, PlayerControlIdle.delayMs(guide.showing, true, guide.held, false))
        val released = guide.activity
        guide.dismiss()
        assertFalse(guide.showing)
        assertEquals("", guide.menu)
        guide.interact()
        assertTrue(guide.showing)
        assertTrue(guide.activity > released)
        assertEquals(4_000L, PlayerControlIdle.delayMs(guide.showing, false, guide.held, false))
    }
    @Test fun hiddenControlsAndActiveInputDoNotRunAnIdleDeadline() {
        assertNull(PlayerControlIdle.delayMs(false, false, false, false))
        assertNull(PlayerControlIdle.delayMs(true, false, true, false))
        assertNull(PlayerControlIdle.delayMs(true, true, false, true))
        assertEquals(4_000L, PlayerControlIdle.delayMs(true, false, false, false))
    }
}
