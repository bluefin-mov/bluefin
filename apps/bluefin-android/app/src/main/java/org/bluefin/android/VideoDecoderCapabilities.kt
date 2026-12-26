package org.bluefin.android

import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import org.json.JSONArray
import org.json.JSONObject

/** Ask the codec about the complete SDR format, including its size and cadence. */
internal fun videoDecoderProfiles(codecs: Array<MediaCodecInfo>): JSONArray {
    val result = JSONArray()
    val seen = mutableSetOf<String>()
    val definitions = listOf(
        Triple("video/avc", "baseline", MediaCodecInfo.CodecProfileLevel.AVCProfileBaseline),
        Triple("video/avc", "main", MediaCodecInfo.CodecProfileLevel.AVCProfileMain),
        Triple("video/avc", "high", MediaCodecInfo.CodecProfileLevel.AVCProfileHigh),
        Triple("video/hevc", "main", MediaCodecInfo.CodecProfileLevel.HEVCProfileMain),
        Triple("video/hevc", "main 10", MediaCodecInfo.CodecProfileLevel.HEVCProfileMain10),
        Triple("video/av01", "main", MediaCodecInfo.CodecProfileLevel.AV1ProfileMain8)
    )
    for (codec in codecs.filter { !it.isEncoder }) {
        val hardware = if (Build.VERSION.SDK_INT >= 29) codec.isHardwareAccelerated else
            !codec.name.startsWith("OMX.google.") && !codec.name.startsWith("c2.android.")
        if (!hardware) continue
        for ((mime, profile, nativeProfile) in definitions) {
            if (mime !in codec.supportedTypes) continue
            val caps = runCatching { codec.getCapabilitiesForType(mime) }.getOrNull() ?: continue
            val levels = caps.profileLevels.filter { it.profile == nativeProfile }
            if (levels.isEmpty()) continue
            val video = caps.videoCapabilities ?: continue
            val maximumBitrate = video.bitrateRange.upper.toLong().takeIf { it > 0 }?.coerceAtMost(2_000_000_000) ?: continue
            val level = when (mime) {
                "video/avc" -> levels.mapNotNull { avcLevel(it.level) }.maxOrNull() ?: continue
                "video/hevc" -> levels.mapNotNull { hevcLevel(it.level) }.maxOrNull() ?: continue
                else -> 0
            }
            var found = false
            for ((width, height) in listOf(3840 to 2160, 1920 to 1080, 1280 to 720)) {
                for (fps in listOf(60, 30)) {
                    val format = MediaFormat.createVideoFormat(mime, width, height).apply {
                        setInteger(MediaFormat.KEY_PROFILE, nativeProfile)
                        setInteger(MediaFormat.KEY_FRAME_RATE, fps)
                    }
                    if (!runCatching { caps.isFormatSupported(format) &&
                                video.areSizeAndRateSupported(width, height, fps.toDouble()) }.getOrDefault(false)) continue
                    val codecName = when (mime) { "video/avc" -> "h264"; "video/hevc" -> "hevc"; else -> "av1" }
                    val key = "$codecName/$profile/$width/$height/$fps/$level"
                    if (seen.add(key) && result.length() < 32) result.put(JSONObject()
                        .put("codec", codecName).put("profile", profile).put("maximumWidth", width)
                        .put("maximumHeight", height).put("maximumFrameRate", fps)
                        .put("maximumLevel", level).put("bitDepth", if (profile == "main 10") 10 else 8)
                        .put("maximumBitrate", maximumBitrate))
                    found = true
                    break
                }
                if (found) break
            }
        }
    }
    return result
}

private fun avcLevel(value: Int): Int? {
    val levels = listOf(
        MediaCodecInfo.CodecProfileLevel.AVCLevel1 to 10, MediaCodecInfo.CodecProfileLevel.AVCLevel1b to 11,
        MediaCodecInfo.CodecProfileLevel.AVCLevel11 to 11, MediaCodecInfo.CodecProfileLevel.AVCLevel12 to 12,
        MediaCodecInfo.CodecProfileLevel.AVCLevel13 to 13, MediaCodecInfo.CodecProfileLevel.AVCLevel2 to 20,
        MediaCodecInfo.CodecProfileLevel.AVCLevel21 to 21, MediaCodecInfo.CodecProfileLevel.AVCLevel22 to 22,
        MediaCodecInfo.CodecProfileLevel.AVCLevel3 to 30, MediaCodecInfo.CodecProfileLevel.AVCLevel31 to 31,
        MediaCodecInfo.CodecProfileLevel.AVCLevel32 to 32, MediaCodecInfo.CodecProfileLevel.AVCLevel4 to 40,
        MediaCodecInfo.CodecProfileLevel.AVCLevel41 to 41, MediaCodecInfo.CodecProfileLevel.AVCLevel42 to 42,
        MediaCodecInfo.CodecProfileLevel.AVCLevel5 to 50, MediaCodecInfo.CodecProfileLevel.AVCLevel51 to 51,
        MediaCodecInfo.CodecProfileLevel.AVCLevel52 to 52, MediaCodecInfo.CodecProfileLevel.AVCLevel6 to 60,
        MediaCodecInfo.CodecProfileLevel.AVCLevel61 to 61, MediaCodecInfo.CodecProfileLevel.AVCLevel62 to 62)
    return levels.firstOrNull { it.first == value }?.second
}

private fun hevcLevel(value: Int): Int? {
    val tiers = listOf(
        MediaCodecInfo.CodecProfileLevel.HEVCMainTierLevel1 to 30, MediaCodecInfo.CodecProfileLevel.HEVCHighTierLevel1 to 30,
        MediaCodecInfo.CodecProfileLevel.HEVCMainTierLevel2 to 60, MediaCodecInfo.CodecProfileLevel.HEVCHighTierLevel2 to 60,
        MediaCodecInfo.CodecProfileLevel.HEVCMainTierLevel21 to 63, MediaCodecInfo.CodecProfileLevel.HEVCHighTierLevel21 to 63,
        MediaCodecInfo.CodecProfileLevel.HEVCMainTierLevel3 to 90, MediaCodecInfo.CodecProfileLevel.HEVCHighTierLevel3 to 90,
        MediaCodecInfo.CodecProfileLevel.HEVCMainTierLevel31 to 93, MediaCodecInfo.CodecProfileLevel.HEVCHighTierLevel31 to 93,
        MediaCodecInfo.CodecProfileLevel.HEVCMainTierLevel4 to 120, MediaCodecInfo.CodecProfileLevel.HEVCHighTierLevel4 to 120,
        MediaCodecInfo.CodecProfileLevel.HEVCMainTierLevel41 to 123, MediaCodecInfo.CodecProfileLevel.HEVCHighTierLevel41 to 123,
        MediaCodecInfo.CodecProfileLevel.HEVCMainTierLevel5 to 150, MediaCodecInfo.CodecProfileLevel.HEVCHighTierLevel5 to 150,
        MediaCodecInfo.CodecProfileLevel.HEVCMainTierLevel51 to 153, MediaCodecInfo.CodecProfileLevel.HEVCHighTierLevel51 to 153,
        MediaCodecInfo.CodecProfileLevel.HEVCMainTierLevel52 to 156, MediaCodecInfo.CodecProfileLevel.HEVCHighTierLevel52 to 156,
        MediaCodecInfo.CodecProfileLevel.HEVCMainTierLevel6 to 180, MediaCodecInfo.CodecProfileLevel.HEVCHighTierLevel6 to 180,
        MediaCodecInfo.CodecProfileLevel.HEVCMainTierLevel61 to 183, MediaCodecInfo.CodecProfileLevel.HEVCHighTierLevel61 to 183,
        MediaCodecInfo.CodecProfileLevel.HEVCMainTierLevel62 to 186, MediaCodecInfo.CodecProfileLevel.HEVCHighTierLevel62 to 186)
    return tiers.firstOrNull { it.first == value }?.second
}
