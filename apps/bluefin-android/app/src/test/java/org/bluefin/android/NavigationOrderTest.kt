package org.bluefin.android

import org.junit.Assert.assertEquals
import org.junit.Test

class NavigationOrderTest {
    @Test fun preservesValidPinsAndPromotesOverflow() {
        val old = navigationOrder("Sports|Home|Home|Movies|Unknown|Music")
        assertEquals(listOf("Sports", "Home", "Movies", "Music"), old.take(4))
        val moved = moveDestination(old, "Podcasts", 3)
        assertEquals("Podcasts", moved[3])
        assertEquals(moved, navigationOrder(moved.joinToString("|")))
        assertEquals(destinations.size, moved.size)
        assertEquals(moved, moveDestination(moved, "Sports", -1))
    }
}
