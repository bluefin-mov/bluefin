package org.bluefin.android

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import java.io.Closeable

/** Timestamp validation and backlog reset are independent of the Android sink. */
internal class RemotePcm(private val write: (ByteArray, Boolean) -> Boolean) {
    private var last = -1L
    fun receive(ptsUs: Long, bytes: ByteArray): Boolean {
        if (ptsUs < 0 || ptsUs <= last || bytes.size !in 4..1920 || bytes.size % 4 != 0) return false
        val reset = last >= 0 && ptsUs - last > 100_000
        last = ptsUs
        return write(bytes, reset)
    }
}

/** Call-worker-owned 48 kHz stereo signed little-endian PCM, bounded to 40 ms.
 * No microphone is requested. A slow sink drops whole packets without blocking video. */
internal class NativeRemoteSound : Closeable {
    private var track: AudioTrack? = null
    private var writtenFrames = 0L
    private var closed = false
    private val pcm = RemotePcm { bytes, reset ->
        check(!closed)
        val output = track ?: AudioTrack.Builder()
            .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE).build())
            .setAudioFormat(AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                .setSampleRate(48_000).setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).build())
            .setTransferMode(AudioTrack.MODE_STREAM)
            .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
            .setBufferSizeInBytes(maxOf(7680, AudioTrack.getMinBufferSize(48_000,
                AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_16BIT)))
            .build().also {
                try { check(it.state == AudioTrack.STATE_INITIALIZED); it.play(); track = it }
                catch (failure: Exception) { it.release(); throw failure }
            }
        val played = output.playbackHeadPosition.toLong() and 0xffffffffL
        if (reset || writtenFrames - played > 1920 || played > writtenFrames) {
            output.pause(); output.flush(); writtenFrames = 0; output.play()
        }
        val count = output.write(bytes, 0, bytes.size, AudioTrack.WRITE_NON_BLOCKING)
        if (count < 0 || count % 4 != 0) false else {
            writtenFrames += count / 4
            true
        }
    }
    fun receive(ptsUs: Long, bytes: ByteArray): Boolean = !closed && pcm.receive(ptsUs, bytes)
    override fun close() {
        if (closed) return
        closed = true
        val old = track; track = null
        try { old?.pause(); old?.flush() } finally { old?.release() }
    }
}
