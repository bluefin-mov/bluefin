package org.bluefin.android

import java.nio.ByteBuffer
import org.junit.Assert.*
import org.junit.Test

class NativeRemoteVideoTest {
    private fun hex(value: String) = value.chunked(2).map { it.toInt(16).toByte() }.toByteArray()
    // Synthetic solid-color AVC headers, parsed by the same Media3 code as the app.
    private val sps = hex("6764000dacb20283f60220000003002000000791e28549")
    private val pps = hex("68ebc3cb22c0")
    private val idr = hex("0000000209f000000003658884")
    private val delta = hex("000000024180")
    private val none = byteArrayOf()

    private class Output(val format: NativeRemoteVideo.Format) : NativeRemoteVideo.Decoder {
        val buffer = ByteBuffer.allocate(4096)
        val frames = mutableListOf<Triple<Long, Boolean, List<Byte>>>()
        var releases = 0
        var display: () -> Boolean = { true }
        override fun input() = buffer
        override fun present(ptsUs: Long, size: Int, key: Boolean): Boolean {
            assertEquals(size, buffer.position())
            frames += Triple(ptsUs, key, buffer.array().take(size))
            return display()
        }
        override fun close() { releases++ }
    }

    private val outputs = mutableListOf<Output>()
    private fun receiver() = NativeRemoteVideo { Output(it).also(outputs::add) }

    @Test fun revocationStopsTransportEvenBeforeTheFirstPictureAndOnlyOnce() {
        var stops = 0
        val video = NativeRemoteVideo(onRevoked = { stops++ }) { error("Retired") }
        video.revoke()
        assertEquals(1, stops)
        assertFalse(video.render(0, sps, pps, idr))
        video.close()
        assertEquals(1, stops)
    }

    @Test fun realParameterSetsAndMultiNalPicturesPreserveTimingAndCallerBytes() {
        val source = sps.copyOf()
        val sample = idr.copyOf()
        receiver().use { view ->
            assertTrue(view.render(0, source, pps, sample))
            source.fill(0)
            assertTrue(view.render(33333, none, none, delta))
            assertTrue(view.render(66666, sps, pps, idr))
            val first = outputs.single()
            assertArrayEquals(idr, sample)
            assertArrayEquals(sps, first.format.sps)
            assertEquals(320, first.format.width)
            assertEquals(240, first.format.height)
            assertEquals(100, first.format.profile)
            assertEquals(Triple(0L, true, hex("0000000109f000000001658884").toList()), first.frames[0])
            assertEquals(Triple(33333L, false, hex("000000014180").toList()), first.frames[1])
            val larger = hex("6764001eacb201405ff2e022000003000200000300791e2c5c90")
            assertTrue(view.render(99999, larger, pps, idr))
            assertEquals(1, first.releases)
            assertEquals(640, outputs.last().format.width)
            assertEquals(360, outputs.last().format.height)
        }
        assertEquals(listOf(1, 1), outputs.map { it.releases })
    }

    @Test fun rejectsMissingOrInvalidConfigurationBeforeOpeningDecoder() {
        assertFalse(receiver().render(1, none, none, delta))
        assertFalse(receiver().render(1, none, pps, idr))
        assertFalse(receiver().render(1, sps, none, idr))
        assertFalse(receiver().render(-1, sps, pps, idr))
        for (bad in listOf(pps, hex("6764"), ByteArray(65536),
            hex("6764002aacb2002082360220000003002000000791e30649"), // 4160 x 128
            hex("6764003cacb200200024760220000003002000000791e1008490"))) { // 4096 x 2320
            assertFalse(receiver().render(1, bad, pps, idr))
        }
        assertTrue(outputs.isEmpty())
    }

    @Test fun rejectsAmbiguousAvccAndNeverSubmitsPartialInput() {
        for (bad in listOf(none, hex("ffffffff6588"), hex("000000036588"), hex("00000002e588"),
            hex("0000000209f0"), hex("000000056500000180"), idr + sps, idr + delta,
            idr + hex("000000026780"), idr + byteArrayOf(1), hex("000000026588".repeat(257)),
            ByteArray(2 * 1024 * 1024), ByteArray(4097))) {
            val view = receiver()
            assertFalse(view.render(0, sps, pps, bad))
            assertFalse(view.render(1, sps, pps, idr))
        }
        assertTrue(outputs.all { it.frames.isEmpty() && it.releases == 1 })
    }

    @Test fun aReplayOrUnexpectedKeyframeTerminatesTheCall() {
        for ((pts, bytes) in listOf(2L to delta, 1L to delta, 3L to idr)) {
            val view = receiver()
            assertTrue(view.render(2, sps, pps, idr))
            assertFalse(view.render(pts, none, none, bytes))
            assertFalse(view.render(4, sps, pps, idr))
            assertEquals(1, outputs.last().frames.size)
            assertEquals(1, outputs.last().releases)
        }
    }

    @Test fun lateCloseCannotRetireANewerSurfaceOwner() {
        class Target(var current: NativeRemoteVideo? = null)
        val target = Target()
        val releases = mutableListOf<() -> Unit>()
        fun bind(): NativeRemoteVideo {
            lateinit var owner: VideoSurfaceOwner<NativeRemoteVideo, Target>
            val view = NativeRemoteVideo(onClosed = { releases += owner::close }) { Output(it) }
            owner = VideoSurfaceOwner(view, { it.current }) { surface, next ->
                surface.current?.revoke()
                surface.current = next
            }
            owner.attach(target)
            return view
        }
        val old = bind()
        val next = bind()
        assertFalse(old.render(1, sps, pps, idr))
        old.close()
        releases.single().invoke()
        assertSame(next, target.current)
        assertTrue(next.render(1, sps, pps, idr))
        next.close()
        assertEquals(2, releases.size)
        releases.last().invoke()
        assertNull(target.current)
    }

    @Test fun droppedFramesAndRevocationDuringDisplayNeverEarnReceipts() {
        for (mode in 0..2) {
            val view = receiver()
            assertTrue(view.render(1, sps, pps, idr))
            outputs.last().display = {
                when (mode) {
                    0 -> false
                    1 -> { view.revoke(); true }
                    else -> error("Surface lost")
                }
            }
            assertFalse(view.render(2, none, none, delta))
            assertFalse(view.render(3, sps, pps, idr))
            view.close()
            assertEquals(1, outputs.last().releases)
        }
    }
}
