package org.bluefin.android

import android.content.Context
import android.hardware.display.DisplayManager
import android.hardware.display.HdrConversionMode
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTrack
import android.media.AudioDeviceInfo
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.os.Build
import android.view.Display
import android.view.WindowManager
import org.json.JSONArray
import org.json.JSONObject

/** Current presentation display, not the largest display attached to the box. */
internal fun displayHdrRanges(context: Context?): Set<String> {
    if (context == null) return emptySet()
    return runCatching {
        val display = if (Build.VERSION.SDK_INT >= 30) context.display
            else context.getSystemService(WindowManager::class.java)?.defaultDisplay
        if (display == null || !display.isHdr) return@runCatching emptySet<String>()
        if (Build.VERSION.SDK_INT >= 34) {
            val conversion = context.getSystemService(DisplayManager::class.java)?.hdrConversionMode
            if (conversion?.conversionMode == HdrConversionMode.HDR_CONVERSION_FORCE &&
                conversion.preferredHdrOutputType == Display.HdrCapabilities.HDR_TYPE_INVALID) return@runCatching emptySet<String>()
        }
        val advertised = display.hdrCapabilities.supportedHdrTypes.toSet()
        // API 34 exposes per-mode HDR. Intersect it with enabled display
        // capabilities so a different refresh mode or disabled HDR setting
        // cannot qualify the currently presented picture.
        val supported = if (Build.VERSION.SDK_INT >= 34) display.mode.supportedHdrTypes.filter { it in advertised } else advertised.toList()
        supported.mapNotNull { type -> when (type) {
            Display.HdrCapabilities.HDR_TYPE_HDR10 -> "HDR10"
            Display.HdrCapabilities.HDR_TYPE_HLG -> "HLG"
            Display.HdrCapabilities.HDR_TYPE_HDR10_PLUS -> "HDR10Plus"
            Display.HdrCapabilities.HDR_TYPE_DOLBY_VISION -> "DOVI"
            else -> null
        } }.toSet()
    }.getOrDefault(emptySet())
}

/** Older TV releases have no public attributes-to-route query. Briefly route
 * silence at zero volume rather than assuming every plugged-in HDMI sink is
 * active. This runs with the off-main-thread capability read and always retires
 * its AudioTrack, without requesting audio focus or playing media. */
private fun legacyAudioOutput(attributes: AudioAttributes): AudioDeviceInfo? {
    val format = AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT)
        .setSampleRate(48_000).setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).build()
    val bytes = AudioTrack.getMinBufferSize(48_000, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_16BIT)
        .coerceIn(4096, 32_768)
    val track = AudioTrack.Builder().setAudioAttributes(attributes).setAudioFormat(format)
        .setBufferSizeInBytes(bytes).setTransferMode(AudioTrack.MODE_STREAM).build()
    return try {
        track.setVolume(0f)
        track.write(ByteArray(bytes), 0, bytes, AudioTrack.WRITE_NON_BLOCKING)
        track.play()
        var route = track.routedDevice
        repeat(8) { if (route == null) { Thread.sleep(5); route = track.routedDevice } }
        route
    } finally { runCatching { track.stop() }; track.release() }
}

/** API 33 asks the routing policy which sinks serve this exact usage. Merely
 * enumerating attached HDMI devices would incorrectly admit a disconnected AVR
 * while Bluetooth or the built-in speaker is actually selected. */
internal fun audioOutputProfiles(context: Context?, codecs: Array<MediaCodecInfo> = emptyArray()): JSONArray {
    val result = JSONArray()
    if (context == null || Build.VERSION.SDK_INT < 29) return result
    return runCatching {
        val manager = context.getSystemService(AudioManager::class.java) ?: return@runCatching result
        val attributes = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE).build()
        val routes = if (Build.VERSION.SDK_INT >= 33) manager.getAudioDevicesForAttributes(attributes).filter { it.isSink }
            else listOfNotNull(legacyAudioOutput(attributes)).filter { it.isSink }
        if (routes.isEmpty()) return@runCatching result
        for ((codec, encoding) in listOf(
            "ac3" to AudioFormat.ENCODING_AC3, "eac3" to AudioFormat.ENCODING_E_AC3,
            "eac3" to AudioFormat.ENCODING_E_AC3_JOC, "truehd" to AudioFormat.ENCODING_DOLBY_TRUEHD,
            "dts" to AudioFormat.ENCODING_DTS, "dts_hd" to AudioFormat.ENCODING_DTS_HD,
        )) {
            for ((channels, mask) in listOf(8 to AudioFormat.CHANNEL_OUT_7POINT1_SURROUND,
                6 to AudioFormat.CHANNEL_OUT_5POINT1, 2 to AudioFormat.CHANNEL_OUT_STEREO)) {
                // Every simultaneously selected sink must expose this format.
                if (routes.any { encoding !in it.encodings || it.channelCounts.maxOrNull()?.let { max -> max < channels } == true }) continue
                val format = AudioFormat.Builder().setEncoding(encoding).setSampleRate(48_000).setChannelMask(mask).build()
                val direct = if (Build.VERSION.SDK_INT >= 33) {
                    AudioManager.getDirectPlaybackSupport(format, attributes) and AudioManager.DIRECT_PLAYBACK_BITSTREAM_SUPPORTED != 0
                } else AudioTrack.isDirectPlaybackSupported(format, attributes)
                if (!direct) continue
                result.put(JSONObject().put("codec", codec).put("maximumChannels", channels)
                    .put("sampleRate", 48_000).put("direct", true)
                    // This is transport support, never a claim that the current
                    // receiver actually rendered an Atmos speaker layout.
                    .put("jocTransport", encoding == AudioFormat.ENCODING_E_AC3_JOC))
                break
            }
        }
        // AAC surround is decoded to PCM. It needs both a real multichannel
        // decoder format and an unmodified multichannel path to every sink.
        for ((channels, mask) in listOf(8 to AudioFormat.CHANNEL_OUT_7POINT1_SURROUND, 6 to AudioFormat.CHANNEL_OUT_5POINT1)) {
            if (routes.any { AudioFormat.ENCODING_PCM_16BIT !in it.encodings || (it.channelCounts.maxOrNull() ?: 0) < channels }) continue
            val pcm = AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(48_000).setChannelMask(mask).build()
            if (!AudioTrack.isDirectPlaybackSupported(pcm, attributes)) continue
            val aac = MediaFormat.createAudioFormat("audio/mp4a-latm", 48_000, channels).apply {
                setInteger(MediaFormat.KEY_AAC_PROFILE, MediaCodecInfo.CodecProfileLevel.AACObjectLC)
            }
            if (codecs.none { !it.isEncoder && "audio/mp4a-latm" in it.supportedTypes && runCatching {
                it.getCapabilitiesForType("audio/mp4a-latm").isFormatSupported(aac)
            }.getOrDefault(false) }) continue
            result.put(JSONObject().put("codec", "aac").put("maximumChannels", channels).put("sampleRate", 48_000)
                .put("direct", false).put("decodedPcm", true).put("audioProfile", "LC"))
            break
        }
        result
    }.getOrDefault(result)
}

internal fun playbackNetworkClass(context: Context): String = runCatching {
    val manager = context.getSystemService(android.net.ConnectivityManager::class.java)
    val network = manager?.getNetworkCapabilities(manager.activeNetwork)
    if (network?.hasTransport(android.net.NetworkCapabilities.TRANSPORT_CELLULAR) == true) "cellular" else "local"
}.getOrDefault("unknown")
