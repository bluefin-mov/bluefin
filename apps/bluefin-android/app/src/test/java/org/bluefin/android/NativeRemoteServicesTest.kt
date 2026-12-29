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

    @Test fun onlyTheLastPhysicalOwnerReleasesAGameKey() {
        val sent = mutableListOf<List<Int>>()
        val input = NativeRemoteInput { sent.add(it.map(Byte::toInt)); true }
        val space = remoteGamepadUsage(96)!!
        assertEquals(44, space)
        assertTrue(input.key(44, true, 12))
        assertTrue(input.key(space, true, 14))
        assertTrue(input.key(space, true, 16))
        assertTrue(input.removeDevice(14))
        assertTrue(input.key(space, false, 16))
        assertTrue(input.key(space, false, 99))
        assertEquals(listOf(listOf(2, 44, 1)), sent)
        assertTrue(input.removeDevice(12))
        assertEquals(listOf(2, 44, 0), sent.last())
        assertTrue(input.removeDevice(12))
        input.close()
        assertEquals(2, sent.size)
        assertNull(remoteGamepadUsage(3))
        assertNull(remoteGamepadUsage(4))
        assertEquals(listOf(82, 81, 80, 79, 44, 41, 27, 28, 20, 8, 40),
            listOf(19,20,21,22,96,97,99,100,102,103,108).map(::remoteGamepadUsage))
    }
    @Test fun stickRequiresNeutralAndReleasesBeforeItReverses() {
        val sent = mutableListOf<List<Int>>()
        val input = NativeRemoteInput { sent.add(it.map(Byte::toInt)); true }
        fun move(x: Float, hat: Float = 0f) = input.directions(8, x, 0f, hat, 0f)
        assertTrue(move(1f))
        assertTrue(move(0f))
        assertTrue(move(0.4f))
        assertTrue(sent.isEmpty())
        assertTrue(move(0.6f))
        assertTrue(move(0.4f))
        assertTrue(move(0.6f, -1f))
        assertEquals(listOf(listOf(2,79,1),listOf(2,79,0),listOf(2,80,1)), sent)
        assertTrue(input.key(80, true, 8))
        assertTrue(move(0f))
        assertEquals(3, sent.size)
        assertTrue(input.key(80, false, 8))
        assertEquals(listOf(2,80,0), sent.last())
        assertTrue(input.release())
        assertTrue(move(1f))
        assertEquals(listOf(1), sent.last())
    }
    @Test fun unplugInvalidValuesAndQueueFailureCannotLeaveControllerEdges() {
        val sent = mutableListOf<List<Int>>()
        val input = NativeRemoteInput { sent.add(it.map(Byte::toInt)); sent.size < 5 }
        fun move(x: Float, y: Float) = input.directions(1, x, y, 0f, 0f)
        assertTrue(move(0f, 0f))
        assertTrue(move(1f, -1f))
        assertFalse(move(0f, Float.NaN))
        assertEquals(listOf(listOf(2,79,1),listOf(2,82,1),listOf(2,79,0),listOf(2,82,0)), sent)
        assertTrue(move(0f, 0f))
        assertFalse(move(0f, 1f))
        assertFalse(input.key(44, true, 2))
        assertFalse(input.removeDevice(1))
        input.close()
        assertEquals(5, sent.size)
    }
}
