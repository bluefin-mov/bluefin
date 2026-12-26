package org.bluefin.android

import org.junit.Assert.*
import org.junit.Test

class VideoPlaybackPolicyTest {
    @Test fun opaqueCapabilitiesKeepTheHlsTypeAndProgressiveSourcesKeepTheirExtractor() {
        assertEquals(androidx.media3.common.MimeTypes.APPLICATION_M3U8,
            nativeStreamMimeType(org.json.JSONObject().put("remoteUrl", "https://example.invalid/Videos/fixture/master.m3u8?start=1500")))
        assertNull(nativeStreamMimeType(org.json.JSONObject().put("remoteUrl", "https://example.invalid/Videos/fixture/stream.mp4")))
        assertNull(nativeStreamMimeType(null))
    }
    @Test fun resumeUsesTheNativeTimelineAndDoesNotOverflow() {
        assertEquals(62_500L, VideoPlaybackPolicy.startPositionMs(625_000_000, 0))
        assertEquals(2_500L, VideoPlaybackPolicy.startPositionMs(625_000_000, 600_000_000))
        assertEquals(0L, VideoPlaybackPolicy.startPositionMs(625_000_000, 700_000_000))
        assertEquals(0L, VideoPlaybackPolicy.startPositionMs(-1, Long.MAX_VALUE))
        assertEquals(Long.MAX_VALUE / 10_000, VideoPlaybackPolicy.startPositionMs(Long.MAX_VALUE, -1))
    }
    @Test fun tvBufferCannotConsumeTheWholeHeap() {
        assertEquals(128L * 1024 * 1024 / 3, VideoPlaybackPolicy.targetBufferBytes(128L * 1024 * 1024).toLong())
        assertTrue(VideoPlaybackPolicy.targetBufferBytes(128L * 1024 * 1024) < 128 * 1024 * 1024 / 2)
        assertEquals(64 * 1024 * 1024, VideoPlaybackPolicy.targetBufferBytes(512L * 1024 * 1024))
    }
    @Test fun progressingBufferAndIntentionalPauseDoNotRestartTheDecoder() {
        val policy = VideoPlaybackWatchdog()
        assertEquals(VideoPlaybackWatchdog.Action.WAIT, policy.poll(0, true, true, 60_000, 60_000))
        assertEquals(VideoPlaybackWatchdog.Action.WAIT, policy.poll(11_900, true, true, 60_000, 60_900))
        assertEquals(VideoPlaybackWatchdog.Action.WAIT, policy.poll(20_000, true, true, 60_000, 61_500))
        assertEquals(VideoPlaybackWatchdog.Action.WAIT, policy.poll(40_000, false, true, 60_000, 61_500))
        assertEquals(VideoPlaybackWatchdog.Action.WAIT, policy.poll(45_000, true, true, 60_000, 61_500))
    }
    @Test fun networkStallRetriesOnceAtTheSamePositionAndThenEnds() {
        val policy = VideoPlaybackWatchdog()
        assertEquals(VideoPlaybackWatchdog.Action.WAIT, policy.poll(0, true, true, 60_000, 60_000))
        assertEquals(VideoPlaybackWatchdog.Action.RETRY, policy.poll(12_000, true, true, 60_000, 60_000))
        assertEquals(VideoPlaybackWatchdog.Action.WAIT, policy.poll(13_000, true, true, 60_000, 60_000))
        assertEquals(VideoPlaybackWatchdog.Action.FAIL, policy.poll(24_000, true, true, 60_000, 60_000))
    }
    @Test fun userSeekStartsANewWaitWindow() {
        val policy = VideoPlaybackWatchdog()
        policy.poll(0, true, true, 60_000, 60_000)
        assertEquals(VideoPlaybackWatchdog.Action.WAIT, policy.poll(11_500, true, true, 20_000, 20_000))
        assertEquals(VideoPlaybackWatchdog.Action.WAIT, policy.poll(22_000, true, true, 20_000, 20_000))
    }
    @Test fun fallbackUsesMeasuredBandwidthAndKeepsAConservativeBound() {
        assertEquals(1_400_000L, VideoPlaybackPolicy.recoveryBitrate(2_000_000, 20_000_000))
        assertEquals(1_200_000L, VideoPlaybackPolicy.recoveryBitrate(50_000_000, 2_000_000))
        assertEquals(3_000_000L, VideoPlaybackPolicy.recoveryBitrate(0, 0))
        assertEquals(320_000L, VideoPlaybackPolicy.recoveryBitrate(1, 1))
        assertEquals(12_000_000L, VideoPlaybackPolicy.recoveryBitrate(Long.MAX_VALUE, Long.MAX_VALUE))
    }
    @Test fun adaptiveFallbackPinsEditionTracksAndAbsoluteResumePosition() {
        val previous = org.json.JSONObject().put("mediaSourceId", "edition-a").put("startOffsetTicks", 60_000_000)
            .put("audioStreamIndex", 2).put("subtitleStreamIndex", -1)
            .put("source", org.json.JSONObject().put("Bitrate", 20_000_000))
        val request = recoveryPlaybackRequest("episode", previous, 5000, org.json.JSONObject(), 2_000_000, "cellular")
        assertEquals("edition-a", request.getString("mediaSourceId"))
        assertEquals(110_000_000L, request.getLong("startTicks"))
        assertEquals(2, request.getInt("audioStreamIndex")); assertEquals(-1, request.getInt("subtitleStreamIndex"))
        assertTrue(request.getBoolean("fullVideoTimeline")); assertTrue(request.getBoolean("compatibilityPlayback"))
        assertTrue(request.getBoolean("adaptivePlayback")); assertEquals(1_400_000L, request.getLong("recoveryBitrate"))
    }
    @Test fun invalidRecoveryPositionCannotWrapIntoAnotherTimeline() {
        val previous = org.json.JSONObject().put("mediaSourceId", "edition").put("startOffsetTicks", 0)
        for (position in listOf(-1L, Long.MAX_VALUE)) {
            assertThrows(IllegalArgumentException::class.java) {
                recoveryPlaybackRequest("episode", previous, position, org.json.JSONObject(), 0, "local")
            }
        }
    }
    @Test fun decoderAndRouteFailuresRecoverButDenialAndDrmNeverDo() {
        for (error in listOf(2001, 2002, 4001, 4003, 4004, 4005, 4006, 5001, 5002, 5003, 5004)) {
            assertTrue("recover $error", VideoPlaybackPolicy.canRecover(error))
        }
        for (error in listOf(2004, 2005, 2006, 6001, 6004)) assertFalse("do not retry $error", VideoPlaybackPolicy.canRecover(error))
    }
}
