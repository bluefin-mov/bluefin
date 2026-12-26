package org.bluefin.android

import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import org.junit.Assert.*
import org.junit.Test
import java.lang.reflect.Proxy

class PlaybackRecoveryTest {
    @Test fun recoveryHonorsPauseDuringPlanLookup() = checkRecovery(false)
    @Test fun recoveryContinuesAnActivePlayRequest() = checkRecovery(true)

    private fun checkRecovery(playing: Boolean) {
        var playWhenReady = playing
        val calls = mutableListOf<String>()
        val media = MediaItem.Builder().setMediaId("replacement").build()
        val player = Proxy.newProxyInstance(Player::class.java.classLoader, arrayOf(Player::class.java)) { _, method, args ->
            when (method.name) {
                "stop", "prepare" -> { calls.add(method.name); null }
                "setMediaItem" -> {
                    assertSame(media, args!![0]); assertEquals(63_250L, args[1])
                    calls.add(method.name); null
                }
                "play" -> { playWhenReady = true; null }
                "pause" -> { playWhenReady = false; null }
                "setPlayWhenReady" -> { playWhenReady = args!![0] as Boolean; null }
                else -> throw AssertionError("Unexpected player call: " + method.name)
            }
        } as Player
        prepareRecoveredPlayback(player, media, 63_250L)
        assertEquals(listOf("stop", "setMediaItem", "prepare"), calls)
        assertEquals(playing, playWhenReady)
    }
}
