package org.bluefin.android

import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import org.json.JSONArray
import org.json.JSONObject

/** Shared playback and Remote decoder selection. Android 8 and 9 lack the platform flag. */
internal fun MediaCodecInfo.isHardwareVideoDecoder(): Boolean = !isEncoder &&
    (if (Build.VERSION.SDK_INT >= 29) isHardwareAccelerated else
        !name.startsWith("OMX.google.") && !name.startsWith("c2.android."))

/** Query complete codec formats; HDR additionally requires the active display. */
internal fun videoDecoderProfiles(codecs: Array<MediaCodecInfo>, displayRanges: Set<String> = emptySet()): JSONArray {
    val result = JSONArray()
    val seen = mutableSetOf<String>()
    val definitions = listOf(
        Triple("video/avc", "baseline", MediaCodecInfo.CodecProfileLevel.AVCProfileBaseline),
        Triple("video/avc", "main", MediaCodecInfo.CodecProfileLevel.AVCProfileMain),
        Triple("video/avc", "high", MediaCodecInfo.CodecProfileLevel.AVCProfileHigh),
        Triple("video/hevc", "main", MediaCodecInfo.CodecProfileLevel.HEVCProfileMain),
        Triple("video/hevc", "main 10", MediaCodecInfo.CodecProfileLevel.HEVCProfileMain10),
        Triple("video/av01", "main", MediaCodecInfo.CodecProfileLevel.AV1ProfileMain8),
        Triple("video/av01", "main 10", MediaCodecInfo.CodecProfileLevel.AV1ProfileMain10),
        Triple("video/hevc", "main 10", MediaCodecInfo.CodecProfileLevel.HEVCProfileMain10HDR10),
        Triple("video/hevc", "main 10", MediaCodecInfo.CodecProfileLevel.HEVCProfileMain10HDR10Plus),
        Triple("video/av01", "main 10", MediaCodecInfo.CodecProfileLevel.AV1ProfileMain10HDR10),
        Triple("video/av01", "main 10", MediaCodecInfo.CodecProfileLevel.AV1ProfileMain10HDR10Plus)
    )
    val hdrProfiles = setOf(MediaCodecInfo.CodecProfileLevel.HEVCProfileMain10HDR10,
        MediaCodecInfo.CodecProfileLevel.HEVCProfileMain10HDR10Plus,
        MediaCodecInfo.CodecProfileLevel.AV1ProfileMain10HDR10, MediaCodecInfo.CodecProfileLevel.AV1ProfileMain10HDR10Plus)
    for (codec in codecs) {
        if (!codec.isHardwareVideoDecoder()) continue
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
                        if (nativeProfile in hdrProfiles) {
                            setInteger(MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT2020)
                            setInteger(MediaFormat.KEY_COLOR_TRANSFER, MediaFormat.COLOR_TRANSFER_ST2084)
                            setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED)
                        }
                    }
                    if (!runCatching { caps.isFormatSupported(format) &&
                                video.areSizeAndRateSupported(width, height, fps.toDouble()) }.getOrDefault(false)) continue
                    val codecName = when (mime) { "video/avc" -> "h264"; "video/hevc" -> "hevc"; else -> "av1" }
                    val ranges = if (nativeProfile in hdrProfiles) mutableListOf<String>() else mutableListOf("SDR")
                    if (profile == "main 10") {
                        for ((range, transfer) in listOf("HDR10" to MediaFormat.COLOR_TRANSFER_ST2084,
                            "HLG" to MediaFormat.COLOR_TRANSFER_HLG, "HDR10Plus" to MediaFormat.COLOR_TRANSFER_ST2084)) {
                            if (range !in displayRanges) continue
                            val hdrProfile = if (range == "HDR10Plus") {
                                if (mime == "video/hevc") MediaCodecInfo.CodecProfileLevel.HEVCProfileMain10HDR10Plus
                                else MediaCodecInfo.CodecProfileLevel.AV1ProfileMain10HDR10Plus
                            } else if (range == "HDR10") {
                                if (mime == "video/hevc") MediaCodecInfo.CodecProfileLevel.HEVCProfileMain10HDR10
                                else MediaCodecInfo.CodecProfileLevel.AV1ProfileMain10HDR10
                            } else nativeProfile
                            if (caps.profileLevels.none { it.profile == hdrProfile }) continue
                            val hdr = MediaFormat.createVideoFormat(mime, width, height).apply {
                                setInteger(MediaFormat.KEY_PROFILE, hdrProfile); setInteger(MediaFormat.KEY_FRAME_RATE, fps)
                                setInteger(MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT2020)
                                setInteger(MediaFormat.KEY_COLOR_TRANSFER, transfer)
                                setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED)
                            }
                            if (runCatching { caps.isFormatSupported(hdr) }.getOrDefault(false)) ranges.add(range)
                        }
                    }
                    val dolby = mutableListOf<Int>()
                    if (mime == "video/hevc" && profile == "main 10" && "DOVI" in displayRanges) {
                        for ((number, dvProfile) in listOf(5 to MediaCodecInfo.CodecProfileLevel.DolbyVisionProfileDvheStn,
                            8 to MediaCodecInfo.CodecProfileLevel.DolbyVisionProfileDvheSt)) {
                            val dv = MediaFormat.createVideoFormat("video/dolby-vision", width, height).apply {
                                setInteger(MediaFormat.KEY_PROFILE, dvProfile); setInteger(MediaFormat.KEY_FRAME_RATE, fps)
                            }
                            if (codecs.any { candidate -> !candidate.isEncoder && "video/dolby-vision" in candidate.supportedTypes &&
                                (Build.VERSION.SDK_INT < 29 || candidate.isHardwareAccelerated) && runCatching {
                                    val caps = candidate.getCapabilitiesForType("video/dolby-vision")
                                    caps.profileLevels.any { it.profile == dvProfile } && caps.isFormatSupported(dv) &&
                                        caps.videoCapabilities?.areSizeAndRateSupported(width, height, fps.toDouble()) == true
                                }.getOrDefault(false) }) dolby.add(number)
                        }
                        if (dolby.isNotEmpty()) ranges.addAll(listOf("DOVI","DOVIWithHDR10","DOVIWithHLG","DOVIWithSDR","DOVIWithHDR10Plus"))
                    }
                    if (ranges.isEmpty()) continue
                    val key = "$codecName/$profile/$width/$height/$fps/$level/${ranges.joinToString()}/${dolby.joinToString()}"
                    if (seen.add(key) && result.length() < 32) result.put(JSONObject()
                        .put("codec", codecName).put("profile", profile).put("maximumWidth", width)
                        .put("maximumHeight", height).put("maximumFrameRate", fps)
                        .put("maximumLevel", level).put("bitDepth", if (profile == "main 10") 10 else 8)
                        .put("maximumBitrate", maximumBitrate).put("videoRangeTypes", JSONArray(ranges)).put("dolbyVisionProfiles", JSONArray(dolby)))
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
