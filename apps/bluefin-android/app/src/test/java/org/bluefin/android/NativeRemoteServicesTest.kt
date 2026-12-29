package org.bluefin.android

import org.junit.Assert.*
import org.junit.Test

class NativeRemoteServicesTest {
    @Test fun audioCanArriveBeforeVideoAndStopsOnRevocation() {
        var calls = 0
        val video = NativeRemoteVideo(audio = { _, _ -> calls++; true }) { error("no video") }
        assertTrue(video.renderAudio(0, ByteArray(4)))
        video.revoke()
        assertFalse(video.renderAudio(1, ByteArray(4)))
        video.close()
        assertFalse(video.renderAudio(2, ByteArray(4)))
        assertEquals(1, calls)
    }
    @Test fun inputRetainsOnlyItsOwnEdgesAndReleasesOnClose() {
        val sent = mutableListOf<List<Byte>>()
        val input = NativeRemoteInput { sent.add(it.toList()); true }
        assertTrue(input.key(4, true)); assertTrue(input.key(4, true))
        assertTrue(input.button(0, true)); assertTrue(input.motion(50f, 25f, 100, 50))
        assertFalse(input.key(70, true)); assertFalse(input.button(3, true))
        input.close(); input.close()
        assertEquals(listOf(2.toByte(), 4.toByte(), 1.toByte()), sent.first())
        assertEquals(listOf(1.toByte()), sent.last())
        assertEquals(4, sent.size)
        assertFalse(input.key(4, false))
    }
    @Test fun refusedEdgeIsTerminalAndCannotReleaseIntoAnotherCall() {
        var calls = 0
        val input = NativeRemoteInput { ++calls; false }
        assertFalse(input.key(4, true)); assertFalse(input.button(0, true))
        input.close(); assertEquals(1, calls)
    }
    @Test fun coordinatesAndWheelUseBoundedProtocol() {
        val sent = mutableListOf<List<Byte>>()
        val input = NativeRemoteInput { sent.add(it.toList()); true }
        assertFalse(input.motion(Float.NaN, 0f, 1, 1))
        assertFalse(input.motion(0f, 0f, 0, 1))
        assertTrue(input.motion(-1f, 100f, 1, 1))
        assertEquals(listOf(4.toByte(), 0.toByte(), 0.toByte(), (-1).toByte(), (-1).toByte()), sent.last())
        assertFalse(input.wheel(0)); assertTrue(input.wheel(-100)); assertEquals(1.toByte(), sent.last()[1])
        assertTrue(input.wheel(100)); assertEquals(15.toByte(), sent.last()[1])
        assertEquals(225, remoteKeyUsage(59)); assertEquals(79, remoteKeyUsage(22))
        assertEquals(40, remoteKeyUsage(66)); assertNull(remoteKeyUsage(3))
    }
    @Test fun pcmRejectsReplayMalformedTimeAndResetsOnlyAfterGap() {
        val resets = mutableListOf<Boolean>()
        val pcm = RemotePcm { _, reset -> resets.add(reset); true }
        assertFalse(pcm.receive(-1, ByteArray(4)))
        assertFalse(pcm.receive(0, ByteArray(3)))
        assertFalse(pcm.receive(0, ByteArray(1924)))
        assertTrue(pcm.receive(0, ByteArray(1920)))
        assertFalse(pcm.receive(0, ByteArray(4)))
        assertTrue(pcm.receive(10_000, ByteArray(1920)))
        assertTrue(pcm.receive(200_001, ByteArray(1920)))
        assertEquals(listOf(false, false, true), resets)
    }
}
