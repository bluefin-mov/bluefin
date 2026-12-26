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
}
