package org.bluefin.android

import androidx.annotation.OptIn
import androidx.media3.common.util.UnstableApi
import androidx.media3.container.NalUnitUtil
import java.io.Closeable
import java.nio.ByteBuffer
import java.util.concurrent.atomic.AtomicBoolean

private const val MAX_PACKET = 2 * 1024 * 1024

/** One serial, blocking BFRender consumer. Only the protected Rust viewer may
 * supply samples. This adapter cannot establish a call or grant any rights.
 * Close on the same worker after the call returns, including cancellation. */
internal class NativeRemoteVideo(
    private val onRevoked: () -> Unit = {},
    private val onClosed: () -> Unit = {},
    private val audio: (Long, ByteArray) -> Boolean = { _, _ -> false },
    private val open: (Format) -> Decoder,
) : Closeable {
    class Format(val width: Int, val height: Int, val profile: Int, val sps: ByteArray, val pps: ByteArray)

    interface Decoder : Closeable {
        fun input(): ByteBuffer
        fun present(ptsUs: Long, size: Int, key: Boolean): Boolean
    }

    private var format: Format? = null
    private var decoder: Decoder? = null
    private var lastPts = -1L
    private var closed = false
    private val stopped = AtomicBoolean()
    private val revoked get() = stopped.get()

    // UI-thread revocation never waits for decoder output.
    fun revoke() { if (stopped.compareAndSet(false, true)) onRevoked() }

    override fun close() {
        if (closed) return
        closed = true
        revoke()
        try {
            releaseDecoder()
        } finally {
            onClosed()
        }
    }

    private fun releaseDecoder() {
        val old = decoder
        decoder = null
        format = null
        old?.close()
    }

    fun renderAudio(ptsUs: Long, bytes: ByteArray): Boolean =
        !closed && !revoked && audio(ptsUs, bytes)

    fun render(ptsUs: Long, sps: ByteArray, pps: ByteArray, avcc: ByteArray): Boolean {
        try {
            check(!revoked)
            require(ptsUs > lastPts && sps.size <= 65535 && pps.size <= 65535)
            val key = sps.isNotEmpty()
            require(key == pps.isNotEmpty())
            val header = if (key) 18 + sps.size + pps.size else 10
            require(avcc.size in 6..(MAX_PACKET - header))
            if (key) configure(sps, pps)
            val active = checkNotNull(decoder)
            val input = active.input()
            copyPicture(avcc, input, key)
            if (!revoked && active.present(ptsUs, avcc.size, key) && !revoked) {
                lastPts = ptsUs
                return true
            }
        } catch (_: InterruptedException) {
            Thread.currentThread().interrupt()
        } catch (_: Exception) {
            // Malformed data, unavailable codec or surface loss ends this call.
        }
        try {
            close()
        } catch (_: RuntimeException) {
            // Even a failed codec teardown must not escape the render callback.
        }
        return false
    }

    @OptIn(UnstableApi::class)
    private fun configure(sps: ByteArray, pps: ByteArray) {
        val previous = format
        if (previous != null && previous.sps.contentEquals(sps) && previous.pps.contentEquals(pps)) return
        require(nalType(sps, 0, sps.size) == 7 && nalType(pps, 0, pps.size) == 8)
        val sequence = NalUnitUtil.parseSpsNalUnit(sps, 0, sps.size)
        val picture = NalUnitUtil.parsePpsNalUnit(pps, 0, pps.size)
        require(sequence.seqParameterSetId == picture.seqParameterSetId)
        require(sequence.width in 1..4096 && sequence.height in 1..4096 &&
            sequence.width * sequence.height <= 4096 * 2304)
        val next = Format(sequence.width, sequence.height, sequence.profileIdc, sps.copyOf(), pps.copyOf())
        releaseDecoder()
        decoder = open(next)
        format = next
    }
}

// Reject embedded start codes before converting a length-delimited unit to Annex B.
private fun nalType(bytes: ByteArray, offset: Int, length: Int): Int {
    require(length >= 2 && length <= bytes.size - offset && bytes[offset] >= 0)
    for (i in offset + 3 until offset + length) {
        if (bytes[i].toInt() == 1) require(bytes[i - 1].toInt() != 0 || bytes[i - 2].toInt() != 0)
    }
    return bytes[offset].toInt() and 31
}

private fun copyPicture(packet: ByteArray, input: ByteBuffer, key: Boolean) {
    val src = ByteBuffer.wrap(packet)
    input.clear()
    require(input.remaining() >= packet.size)
    var count = 0
    var picture = false
    while (src.hasRemaining()) {
        require(++count <= 256 && src.remaining() >= 4)
        val length = src.int
        val offset = src.position()
        when (nalType(packet, offset, length)) {
            1 -> { require(!key); picture = true }
            5 -> { require(key); picture = true }
            6, 9, 12 -> Unit
            else -> error("Unexpected AVC unit")
        }
        input.put(START_CODE).put(packet, offset, length)
        src.position(offset + length)
    }
    require(picture)
}

private val START_CODE = byteArrayOf(0, 0, 0, 1)

internal fun avcCodecData(unit: ByteArray): ByteBuffer = ByteBuffer.wrap(START_CODE + unit)
