package org.bluefin.android

import org.junit.Assert.*
import org.junit.Test

class VideoSurfaceOwnerTest {
    private class Surface(var player: Any? = null, var detachments: Int = 0)
    private fun owner(player: Any) = VideoSurfaceOwner<Any, Surface>(player, { it.player }, { view, next ->
        if (next == null) view.detachments++
        view.player = next
    })
    @Test fun replacingTheSurfaceDetachesThePreviousOneAndCloseIsTerminal() {
        val player = Any(); val lease = owner(player)
        val first = Surface(); val next = Surface()
        lease.attach(first); assertSame(player, first.player)
        lease.attach(next); assertNull(first.player); assertSame(player, next.player)
        lease.close(); lease.close(); lease.attach(first)
        assertNull(next.player); assertNull(first.player)
        assertEquals(1, first.detachments); assertEquals(1, next.detachments)
    }
    @Test fun aLateDisposeDoesNotDetachTheReplacementDecoder() {
        val first = owner(Any()); val replacement = Any(); val second = owner(replacement)
        val view = Surface()
        first.attach(view); second.attach(view)
        first.close(); assertSame(replacement, view.player)
        second.close(); assertNull(view.player); assertEquals(1, view.detachments)
    }
    @Test fun aLateViewReleaseCannotDetachTheActiveReplacementSurface() {
        val player = Any(); val lease = owner(player)
        val first = Surface(); val next = Surface()
        lease.attach(first); lease.attach(next); lease.detach(first)
        assertSame(player, next.player)
        lease.close(); assertNull(next.player)
    }
}
