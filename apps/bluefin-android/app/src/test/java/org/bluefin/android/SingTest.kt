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
}
