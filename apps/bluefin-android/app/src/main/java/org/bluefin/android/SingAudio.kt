package org.bluefin.android

import android.content.Context
import androidx.media3.common.C
import androidx.media3.common.audio.AudioProcessor
import androidx.media3.common.audio.BaseAudioProcessor
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.audio.DefaultAudioSink
import androidx.media3.exoplayer.audio.ForwardingAudioSink
import java.nio.ByteBuffer

/** Remove a proportion of the shared signal from both stereo channels.
 * Centered instruments can fade too. The user's original recording is never modified. */
internal fun mixStereo(input: ByteBuffer, output: ByteBuffer, amount: Float) {
    if (!input.hasRemaining()) return
    if (amount <= 0f || !amount.isFinite()) {
        output.put(input)
        return
    }
    val scale = amount.coerceAtMost(1f) * .5f
    while (input.remaining() >= 4) {
        val left = input.short.toInt()
        val right = input.short.toInt()
        val center = ((left + right) * scale).toInt()
        output.putShort((left - center).coerceIn(-32768, 32767).toShort())
        output.putShort((right - center).coerceIn(-32768, 32767).toShort())
    }
    output.put(input)
}

internal class SingProcessor : BaseAudioProcessor() {
    @Volatile var amount = 0f
    @Volatile var stems: SingMix? = null
    @Volatile var vocal = .25f
    var timeUs = C.TIME_UNSET
    fun restore() {
        amount = 0f
        stems = null
        vocal = .25f
    }
    @Volatile var stereo = false
        private set
    @Volatile var compatible = false
        private set

    override fun onConfigure(inputAudioFormat: AudioProcessor.AudioFormat): AudioProcessor.AudioFormat {
        stereo = inputAudioFormat.encoding == C.ENCODING_PCM_16BIT && inputAudioFormat.channelCount == 2
        compatible = inputAudioFormat.encoding == C.ENCODING_PCM_16BIT && inputAudioFormat.channelCount in 1..2
        return if (compatible) inputAudioFormat else AudioProcessor.AudioFormat.NOT_SET
    }

    override fun queueInput(inputBuffer: ByteBuffer) {
        // Media3 drains the chain with a shared zero-length buffer.
        if (!inputBuffer.hasRemaining()) return
        val output = replaceOutputBuffer(inputBuffer.remaining()).order(inputBuffer.order())
        val mix = stems
        if (mix == null || timeUs == C.TIME_UNSET) mixStereo(inputBuffer, output, if (stereo) amount else 0f)
        else mix.render(inputBuffer, output, timeUs, inputAudioFormat.sampleRate, vocal, inputAudioFormat.channelCount)
        output.flip()
    }

    override fun onReset() {
        stereo = false
        compatible = false
        restore()
    }
}

internal class SingRenderers(context: Context, private val processor: SingProcessor) : DefaultRenderersFactory(context) {
    override fun buildAudioSink(context: Context, enableFloatOutput: Boolean, enableAudioTrackPlaybackParams: Boolean): AudioSink {
        val sink = DefaultAudioSink.Builder(context).setEnableFloatOutput(enableFloatOutput)
            .setEnableAudioTrackPlaybackParams(enableAudioTrackPlaybackParams)
            .setAudioProcessors(arrayOf(processor)).build()
        // Use the decoder's clock, including discontinuities and seeks. No second player to drift.
        return object : ForwardingAudioSink(sink) {
            private var offset = 0L
            override fun setOutputStreamOffsetUs(outputStreamOffsetUs: Long) {
                offset = outputStreamOffsetUs
                super.setOutputStreamOffsetUs(outputStreamOffsetUs)
            }
            override fun handleBuffer(buffer: ByteBuffer, presentationTimeUs: Long, encodedAccessUnitCount: Int): Boolean {
                processor.timeUs = if (presentationTimeUs == C.TIME_UNSET) C.TIME_UNSET else presentationTimeUs - offset
                return super.handleBuffer(buffer, presentationTimeUs, encodedAccessUnitCount)
            }
        }
    }
}

/** Local to a single item in this service. Never expose library IDs to MediaSession clients. */
internal class SingTrack(val libraryId: String?, val startMs: Long, val artwork: List<CatalogArtwork> = emptyList(),
    val sourceId: String? = null)
