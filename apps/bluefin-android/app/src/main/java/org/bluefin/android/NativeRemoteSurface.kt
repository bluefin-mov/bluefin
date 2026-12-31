package org.bluefin.android

import android.content.Context
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import java.nio.ByteBuffer
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/** A fresh binding is required after losing focus, visibility or the Surface.
 * The browser and gateway have no access to this view or its renderer. */
internal class NativeRemoteSurface(context: Context) : SurfaceView(context), SurfaceHolder.Callback {
    @Volatile private var current: NativeRemoteVideo? = null

    init {
        setSecure(true)
        holder.addCallback(this)
    }

    // Bind on the UI thread. The call worker owns and closes the returned receiver.
    fun bind(onLost: () -> Unit = {}, onPicture: (Int, Int) -> Unit = { _, _ -> }, audio: (Long, ByteArray) -> Boolean = { _, _ -> false }): NativeRemoteVideo? {
        check(Looper.myLooper() == Looper.getMainLooper())
        val target = holder.surface
        if (!hasWindowFocus() || !isShown || windowVisibility != VISIBLE || !target.isValid) return null
        // Reuse playback's identity check so a worker finishing after a replacement
        // cannot clear the new decoder. All ownership changes run on the UI thread.
        lateinit var owner: VideoSurfaceOwner<NativeRemoteVideo, NativeRemoteSurface>
        lateinit var receiver: NativeRemoteVideo
        val ui = Handler(Looper.getMainLooper())
        receiver = NativeRemoteVideo(onRevoked = onLost, onClosed = { ui.post { owner.close() } }, audio = audio) { format ->
            SurfaceDecoder(target, format, {
                ui.post { if (current === receiver) onPicture(format.width, format.height) }
            }) { current === receiver && target.isValid }
        }
        owner = VideoSurfaceOwner(receiver, { it.current }) { view, next ->
            view.unbind()
            view.current = next
        }
        owner.attach(this)
        return receiver
    }

    fun unbind() {
        current?.revoke()
        current = null
    }

    override fun surfaceCreated(holder: SurfaceHolder) = Unit
    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) = Unit
    override fun surfaceDestroyed(holder: SurfaceHolder) = unbind()

    override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
        if (!hasWindowFocus) unbind()
        super.onWindowFocusChanged(hasWindowFocus)
    }

    override fun onVisibilityAggregated(isVisible: Boolean) {
        if (!isVisible) unbind()
        super.onVisibilityAggregated(isVisible)
    }
}

private class SurfaceDecoder(
    surface: Surface,
    format: NativeRemoteVideo.Format,
    private val firstPicture: () -> Unit,
    private val active: () -> Boolean,
) : NativeRemoteVideo.Decoder {
    private val codec: MediaCodec
    private var presented = false
    private var index = -1
    private val info = MediaCodec.BufferInfo()
    private val handler = Handler(Looper.getMainLooper())

    init {
        check(Looper.myLooper() != Looper.getMainLooper() && active())
        val mime = MediaFormat.MIMETYPE_VIDEO_AVC
        val media = MediaFormat.createVideoFormat(mime, format.width, format.height).apply {
            setInteger(MediaFormat.KEY_PROFILE, when (format.profile) {
                66 -> MediaCodecInfo.CodecProfileLevel.AVCProfileBaseline
                77 -> MediaCodecInfo.CodecProfileLevel.AVCProfileMain
                100 -> MediaCodecInfo.CodecProfileLevel.AVCProfileHigh
                else -> error("Unsupported AVC profile")
            })
        }
        val decoder = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.first { candidate ->
            candidate.isHardwareVideoDecoder() && mime in candidate.supportedTypes &&
                candidate.getCapabilitiesForType(mime).isFormatSupported(media)
        }
        if (Build.VERSION.SDK_INT >= 30 && decoder.getCapabilitiesForType(mime)
                .isFeatureSupported(MediaCodecInfo.CodecCapabilities.FEATURE_LowLatency)) {
            media.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
        }
        media.setByteBuffer("csd-0", avcCodecData(format.sps))
        media.setByteBuffer("csd-1", avcCodecData(format.pps))
        codec = MediaCodec.createByCodecName(decoder.name)
        try {
            codec.configure(media, surface, null, 0)
            codec.start()
        } catch (failure: Exception) {
            codec.release()
            throw failure
        }
    }

    override fun input(): ByteBuffer {
        check(active())
        index = codec.dequeueInputBuffer(100_000)
        check(index >= 0)
        return checkNotNull(codec.getInputBuffer(index))
    }

    override fun present(ptsUs: Long, size: Int, key: Boolean): Boolean {
        if (!active()) return false
        codec.queueInputBuffer(index, 0, size, ptsUs, if (key) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0)
        // A queued sample isn't a receipt. Only the exact frame reaching this
        // surface may release credit. Buffering/reordering decoders fail closed.
        repeat(3) {
            val output = codec.dequeueOutputBuffer(info, 250_000)
            if (output == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) return@repeat
            if (output < 0 || info.presentationTimeUs != ptsUs || info.size <= 0 ||
                info.flags and (MediaCodec.BUFFER_FLAG_END_OF_STREAM or MediaCodec.BUFFER_FLAG_CODEC_CONFIG) != 0 ||
                !active()) return false
            val rendered = CountDownLatch(1)
            codec.setOnFrameRenderedListener({ _, timestamp, _ ->
                if (timestamp == ptsUs) rendered.countDown()
            }, handler)
            codec.releaseOutputBuffer(output, true)
            if (!rendered.await(500, TimeUnit.MILLISECONDS) || !active()) return false
            if (!presented) {
                presented = true
                firstPicture()
            }
            return true
        }
        return false
    }

    override fun close() = codec.release()
}
