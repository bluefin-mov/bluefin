package org.bluefin.android

import org.junit.Assert.assertEquals
import org.junit.Test

class MusicQualityTest {
    @Test fun selectedAudioIsNotAnAssumedCodec() {
        assertEquals("", audioQuality(null, -1))
        assertEquals("FLAC · 928 kbps", audioQuality("audio/flac", 927503))
        assertEquals("Opus", audioQuality("audio/opus", 0))
        assertEquals("AAC · 128 kbps", audioQuality("audio/mp4a-latm", 128000))
        assertEquals("MP3", audioQuality("audio/mpeg", -1))
    }
}
