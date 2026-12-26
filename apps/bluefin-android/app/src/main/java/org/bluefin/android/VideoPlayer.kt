package org.bluefin.android

import android.content.Context
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory

@OptIn(UnstableApi::class)
internal fun nativeVideoPlayer(context: Context, audio: Boolean = false): ExoPlayer =
    ExoPlayer.Builder(context, DefaultRenderersFactory(context).setEnableDecoderFallback(true))
        .setLoadControl(DefaultLoadControl.Builder()
            .setBufferDurationsMs(VideoPlaybackPolicy.minimumBufferMs, VideoPlaybackPolicy.maximumBufferMs,
                VideoPlaybackPolicy.startBufferMs, VideoPlaybackPolicy.rebufferMs)
            .setTargetBufferBytes(VideoPlaybackPolicy.targetBufferBytes(Runtime.getRuntime().maxMemory()))
            .build())
        .setMediaSourceFactory(DefaultMediaSourceFactory(DefaultDataSource.Factory(context)))
        .build().apply {
            setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA)
                .setContentType(if (audio) C.AUDIO_CONTENT_TYPE_MUSIC else C.AUDIO_CONTENT_TYPE_MOVIE).build(), true)
            setHandleAudioBecomingNoisy(true)
        }

/** The local capability intentionally hides extensions. Preserve the admitted source type. */
internal fun nativeStreamMimeType(plan: org.json.JSONObject?): String? {
    val remote = plan?.optString("remoteUrl").orEmpty().substringBefore('?').substringBefore('#')
    return if (remote.endsWith(".m3u8", ignoreCase = true)) androidx.media3.common.MimeTypes.APPLICATION_M3U8 else null
}

/** Keep the latest pause or audio-focus decision while replacing a failed stream.
 * Media3 retains playWhenReady across stop, setMediaItem and prepare. Explicitly
 * calling play here would override a pause made while the plan was loading. */
internal fun prepareRecoveredPlayback(player: androidx.media3.common.Player,
    media: androidx.media3.common.MediaItem, positionMs: Long) {
    player.stop()
    player.setMediaItem(media, positionMs)
    player.prepare()
}
