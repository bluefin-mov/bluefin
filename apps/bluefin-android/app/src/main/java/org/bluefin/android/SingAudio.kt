package org.bluefin.android

import android.content.Context
import androidx.media3.common.C
import androidx.media3.common.audio.AudioProcessor
import androidx.media3.common.audio.BaseAudioProcessor
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.audio.DefaultAudioSink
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
    @Volatile var stereo = false
        private set

    override fun onConfigure(inputAudioFormat: AudioProcessor.AudioFormat): AudioProcessor.AudioFormat {
        stereo = inputAudioFormat.encoding == C.ENCODING_PCM_16BIT && inputAudioFormat.channelCount == 2
        return if (stereo) inputAudioFormat else AudioProcessor.AudioFormat.NOT_SET
    }

    override fun queueInput(inputBuffer: ByteBuffer) {
        // Media3 drains the chain with a shared zero-length buffer.
        if (!inputBuffer.hasRemaining()) return
        val output = replaceOutputBuffer(inputBuffer.remaining()).order(inputBuffer.order())
        mixStereo(inputBuffer, output, amount)
        output.flip()
    }

    override fun onReset() {
        stereo = false
        amount = 0f
    }
}

internal class SingRenderers(context: Context, private val processor: SingProcessor) : DefaultRenderersFactory(context) {
    override fun buildAudioSink(context: Context, enableFloatOutput: Boolean, enableAudioTrackPlaybackParams: Boolean): AudioSink =
        DefaultAudioSink.Builder(context).setEnableFloatOutput(enableFloatOutput)
            .setEnableAudioTrackPlaybackParams(enableAudioTrackPlaybackParams)
            .setAudioProcessors(arrayOf(processor)).build()
}

/** Local to a single item in this service. Never expose library IDs to MediaSession clients. */
internal class SingTrack(val libraryId: String?, val startMs: Long, val artwork: List<CatalogArtwork> = emptyList())
