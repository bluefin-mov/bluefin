package org.bluefin.android

import org.junit.Assert.assertEquals
import org.junit.Test

class DisplayRefreshPolicyTest {
    @Test fun supportsTheDisplaysActualMaximumWithoutA120HzCap() {
        for (maximum in listOf(60f, 90f, 120f, 144f, 165f, 166f, 240f)) {
            assertEquals(maximum, browserRefreshRate(1440, 3200,
                listOf(DisplayRefreshMode(1440, 3200, 60f), DisplayRefreshMode(1440, 3200, maximum))), 0f)
        }
    }

    @Test fun doesNotTradePixelsForAHigherRefreshRate() {
        assertEquals(120f, browserRefreshRate(1440, 3200, listOf(
            DisplayRefreshMode(1080, 2400, 165f), DisplayRefreshMode(1440, 3200, 120f),
            DisplayRefreshMode(1440, 3200, 60f))), 0f)
    }

    @Test fun invalidAndUnavailableModesLeaveTheSystemPreference() {
        assertEquals(0f, browserRefreshRate(1440, 3200, emptyList()), 0f)
        assertEquals(0f, browserRefreshRate(1440, 3200, listOf(
            DisplayRefreshMode(1440, 3200, Float.NaN), DisplayRefreshMode(1440, 3200, Float.POSITIVE_INFINITY),
            DisplayRefreshMode(1440, 3200, 0f), DisplayRefreshMode(1440, 3200, -60f))), 0f)
    }

    @Test fun aMovedWindowReevaluatesTheNewDisplaysModes() {
        val modes = listOf(DisplayRefreshMode(1440, 3200, 165f), DisplayRefreshMode(3840, 2160, 144f))
        assertEquals(165f, browserRefreshRate(1440, 3200, modes), 0f)
        assertEquals(144f, browserRefreshRate(3840, 2160, modes), 0f)
    }
}
