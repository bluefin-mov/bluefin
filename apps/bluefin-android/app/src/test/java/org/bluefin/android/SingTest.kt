package org.bluefin.android

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import java.nio.ByteBuffer
import java.nio.ByteOrder

class SingTest {
    private fun mix(amount: Float, vararg samples: Int): List<Int> {
        val input = ByteBuffer.allocateDirect(samples.size * 2).order(ByteOrder.nativeOrder())
        samples.forEach { input.putShort(it.toShort()) }
        input.flip()
        val output = ByteBuffer.allocateDirect(input.remaining()).order(input.order())
        mixStereo(input, output, amount)
        assertFalse(input.hasRemaining())
        output.flip()
        return List(samples.size) { output.short.toInt() }
    }

    @Test fun drainMayShareTheEmptyBuffer() {
        val empty = ByteBuffer.allocateDirect(0)
        mixStereo(empty, empty, 0f)
        mixStereo(empty, empty, 1f)
        assertFalse(empty.hasRemaining())
    }

    @Test fun offIsBitExactAndFullReductionPreservesStereoDifference() {
        assertEquals(listOf(-32768, 32767, 800, 800), mix(0f, -32768, 32767, 800, 800))
        assertEquals(listOf(0, 0, -900, 900, -32768, 32767), mix(1f, 800, 800, -900, 900, -32768, 32767))
        assertEquals(listOf(500, 500), mix(.5f, 1000, 1000))
    }

    @Test fun offsetsSeekingAndUntimedLyrics() {
        val lines = singLines(JSONObject("""{"Metadata":{"Offset":-5000000},"Lyrics":[
            {"Text":"Intro"},{"Text":"Second","Start":30000000},{"Text":"First","Start":10000000}]}"""))
        assertEquals(500L, lines[2].startMs)
        assertNull(lines.first().startMs)
        assertEquals(-1, activeLyric(lines, 0))
        assertEquals(1, activeLyric(lines, 2500))
        assertEquals(2, activeLyric(lines, 1700))
    }

    @Test fun rejectsMalformedTimingAndUnboundedText() {
        assertThrows(IllegalArgumentException::class.java) {
            singLines(JSONObject("""{"Lyrics":[{"Text":"Hello","Start":1.2}]}"""))
        }
        assertThrows(IllegalArgumentException::class.java) {
            singLines(JSONObject().put("Lyrics", org.json.JSONArray().put(JSONObject().put("Text", "a".repeat(8193)))))
        }
    }

    private fun pcm(vararg samples: Int): ByteBuffer {
        val b = ByteBuffer.allocate(44 + samples.size * 2).order(ByteOrder.LITTLE_ENDIAN)
        b.put("RIFF".toByteArray()).putInt(b.capacity() - 8).put("WAVEfmt ".toByteArray())
        b.putInt(16).putShort(1).putShort(1).putInt(8000).putInt(16000).putShort(2).putShort(16)
        b.put("data".toByteArray()).putInt(samples.size * 2)
        samples.forEach { b.putShort(it.toShort()) }
        b.flip()
        return b
    }

    @Test fun separateVocalsMixOnThePlaybackClockWithoutChangingOriginalAudio() {
        val backing = SingWave(pcm(100, 500, 32000, -32700), .0005)
        val voice = SingWave(pcm(100, 400, 3000, -3000), .0005)
        val mix = SingMix(backing, voice, 0, null)
        fun output(timeUs: Long, gain: Float): List<Int> {
            val input = ByteBuffer.allocate(8).order(ByteOrder.nativeOrder()).putInt(0).putInt(0)
            input.flip()
            val result = ByteBuffer.allocate(8).order(input.order())
            mix.render(input, result, timeUs, 8000, gain)
            assertFalse(input.hasRemaining())
            result.flip()
            return List(4) { result.short.toInt() }
        }
        assertEquals(listOf(100,100,500,500), output(0, 0f))
        assertEquals(listOf(700,700,32767,32767), output(125, .5f))
        assertEquals(listOf(32767,32767,-32768,-32768), output(250, 1f))
        assertEquals(listOf(200,200,900,900), output(0, 1f))
        assertThrows(IllegalArgumentException::class.java) { SingWave(pcm(42), 1.0) }
        assertThrows(IllegalArgumentException::class.java) { SingWave(pcm(42).putInt(40, 400), .000125) }
    }

    @Test fun separateVocalsSupportMonoWithoutChangingFrameCountOrSeekPosition() {
        val mix = SingMix(SingWave(pcm(100, 500, 900, 1200), .0005),
            SingWave(pcm(100, 400, 600, 800), .0005), 0, null)
        val input = ByteBuffer.allocate(6).order(ByteOrder.nativeOrder())
            .putShort(7).putShort(8).putShort(9)
        input.flip()
        val output = ByteBuffer.allocate(6).order(input.order())
        mix.render(input, output, 250, 8000, .5f, 1)
        assertFalse(input.hasRemaining())
        assertEquals(6, output.position())
        output.flip()
        // Two prepared frames, followed by the original sample past package end.
        assertEquals(listOf(1200, 1600, 9), List(3) { output.short.toInt() })
    }

    @Test fun monoProcessorPassesOriginalSamplesAndReservesCenterReductionForStereo() {
        val processor = SingProcessor()
        val format = androidx.media3.common.audio.AudioProcessor.AudioFormat(8000, 1,
            androidx.media3.common.C.ENCODING_PCM_16BIT)
        processor.configure(format)
        processor.flush()
        assertTrue(processor.compatible)
        assertFalse(processor.stereo)
        processor.amount = 1f
        val input = ByteBuffer.allocateDirect(6).order(ByteOrder.nativeOrder())
            .putShort(700).putShort(-300).putShort(900)
        input.flip()
        processor.queueInput(input)
        val result = processor.output.order(ByteOrder.nativeOrder())
        assertEquals(listOf(700, -300, 900), List(3) { result.short.toInt() })
        processor.reset()
        assertFalse(processor.compatible)
    }

    @Test fun stereoPackagesDownmixBothChannelsWhenTheDecoderOutputIsMono() {
        fun stereo(vararg samples: Int) = pcm(*samples).putShort(22, 2).putShort(32, 4).putInt(28, 32000)
        val mix = SingMix(SingWave(stereo(100, 300, 500, 700), .00025),
            SingWave(stereo(20, 60, 100, 140), .00025), 0, null)
        val input = ByteBuffer.allocate(4).order(ByteOrder.nativeOrder()).putInt(0)
        input.flip()
        val output = ByteBuffer.allocate(4).order(input.order())
        mix.render(input, output, 0, 8000, .5f, 1)
        output.flip()
        assertEquals(listOf(220, 660), List(2) { output.short.toInt() })
    }

    @Test fun duetPartsHighlightIndependentlyAndRespectOffset() {
        val manifest = JSONObject("""{"timingKind":"word","durationSeconds":2,"timeline":{"offsetSeconds":0.1,
            "lines":[{"id":"one","voice":"lead","tokens":[{"text":"Hi","start":0,"end":1}]},
            {"id":"two","voice":"partner","tokens":[{"text":"Hello","start":0.5,"end":1.5}]}]}}""")
        val lines = packageLines(manifest)!!
        assertEquals(listOf(SingVoice.Lead, SingVoice.Partner), lines.map { it.voice })
        assertTrue(lines[0].singing(700, false))
        assertTrue(lines[1].singing(700, true))
        assertFalse(lines[1].singing(599, false))
        assertFalse(lines[0].singing(1100, false))
        assertFalse(lines[1].singing(1600, true))
    }

    @Test fun preparedTimingRespectsOffsetsAndRejectsOverlaps() {
        val manifest = JSONObject("""{"timingKind":"word","durationSeconds":2,"timeline":{"offsetSeconds":0.1,
            "lines":[{"id":"one","tokens":[{"text":"Hi ","start":0,"end":0.5},{"text":"🎵","start":0.5,"end":1}]}]}}""")
        val line = packageLines(manifest)!!.single()
        assertEquals("Hi 🎵", line.text)
        assertEquals(SingCue(3, 5, 600, 1100), line.cues.last())
        manifest.getJSONObject("timeline").getJSONArray("lines").getJSONObject(0)
            .getJSONArray("tokens").getJSONObject(1).put("start", .25)
        assertThrows(IllegalArgumentException::class.java) { packageLines(manifest) }
    }

    @Test fun onlyPreparationActionsAcceptTheirOwnJobIdAndNeverAuthentication() {
        val fields = JSONObject().put("requestId", java.util.UUID.randomUUID().toString())
        validateAccountCall("prepareKaraoke", fields)
        assertThrows(IllegalArgumentException::class.java) { validateAccountCall("playback", fields) }
        assertThrows(IllegalArgumentException::class.java) { validateAccountCall("prepareKaraoke", fields.put("token", "other")) }
        assertThrows(IllegalArgumentException::class.java) { validateAccountCall("cancelKaraokePreparation", JSONObject().put("requestId", "../")) }
    }
}
