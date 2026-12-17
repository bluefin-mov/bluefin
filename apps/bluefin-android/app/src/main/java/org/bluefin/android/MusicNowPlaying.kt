package org.bluefin.android

import android.content.ComponentName
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.Image
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.Alignment
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.media3.common.C
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

@Composable private fun Modifier.collapseMusic(onCollapse: () -> Unit): Modifier {
    val latest by rememberUpdatedState(onCollapse)
    val slop = LocalViewConfiguration.current.touchSlop
    val distance = with(LocalDensity.current) { 72.dp.toPx() }
    return pointerInput(slop, distance) {
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            val gesture = MusicCollapseDrag(slop, distance)
            while (true) {
                val event = awaitPointerEvent(PointerEventPass.Initial)
                if (event.changes.count { it.pressed } > 1) { gesture.cancel(); break }
                val change = event.changes.firstOrNull { it.id == down.id }
                if (change == null) { gesture.cancel(); break }
                val delta = change.position - down.position
                val owns = gesture.move(delta.x, delta.y)
                if (owns) change.consume()
                if (!change.pressed) {
                    if (gesture.finish()) latest()
                    break
                }
            }
        }
    }
}

internal fun audioQuality(mime: String?, bitrate: Int): String {
    val codec = when (mime) {
        "audio/mp4a-latm" -> "AAC"
        "audio/mpeg" -> "MP3"
        "audio/raw" -> "PCM"
        "audio/opus" -> "Opus"
        else -> mime?.takeIf { it.startsWith("audio/") }?.substringAfter('/')?.uppercase()
    }
    val rate = if (bitrate >= 1000) "${(bitrate.toLong() + 500) / 1000} kbps"
        else if (bitrate > 0) "$bitrate bps" else null
    return listOfNotNull(codec, rate).joinToString(" · ")
}

private fun Player.selectedAudioQuality(): String {
    if (!isCommandAvailable(Player.COMMAND_GET_TRACKS)) return ""
    val group = currentTracks.groups.singleOrNull { it.type == C.TRACK_TYPE_AUDIO && it.isSelected } ?: return ""
    val index = (0 until group.length).singleOrNull { group.isTrackSelected(it) } ?: return ""
    val format = group.getTrackFormat(index)
    return audioQuality(format.sampleMimeType, format.averageBitrate)
}

private data class MusicDisplay(
    val title: String = "", val artist: String = "", val playing: Boolean = false,
    val position: Long = 0, val duration: Long = 0, val volume: Float = 1f,
    val previous: Boolean = false, val next: Boolean = false, val quality: String = ""
)

@Composable private fun musicDisplay(player: Player?): MusicDisplay {
    var value by remember(player) { mutableStateOf(MusicDisplay()) }
    LaunchedEffect(player) {
        while (player != null) {
            runCatching {
                MusicDisplay(player.mediaMetadata.title?.toString().orEmpty(),
                    player.mediaMetadata.artist?.toString().orEmpty(), player.isPlaying,
                    player.currentPosition.coerceAtLeast(0),
                    player.duration.takeIf { it != C.TIME_UNSET && it > 0 } ?: 0,
                    player.volume.coerceIn(0f, 1f), MusicService.current()?.canNavigate(-1) == true,
                    MusicService.current()?.canNavigate(1) == true, player.selectedAudioQuality())
            }.onSuccess { value = it }
            delay(200)
        }
    }
    return value
}

private fun musicTime(milliseconds: Long): String {
    val seconds = milliseconds.coerceAtLeast(0) / 1000
    return java.lang.String.format(java.util.Locale.ROOT, "%d:%02d", seconds / 60, seconds % 60)
}

@Composable private fun TransportIcon(icon: Int, label: String, enabled: Boolean, primary: Boolean = false,
    compact: Boolean = false, action: () -> Unit) {
    var focused by remember { mutableStateOf(false) }
    val size = if (compact) 48.dp else if (primary) 68.dp else 56.dp
    val modifier = Modifier.size(size).onFocusChanged { focused = it.isFocused }
        .then(if (focused) Modifier.border(3.dp, MaterialTheme.colorScheme.onSurface, CircleShape) else Modifier)
    val glyph: @Composable () -> Unit = {
        Icon(painterResource(icon), label, Modifier.size(if (compact) 26.dp else 34.dp))
    }
    if (primary) FilledIconButton(onClick = action, enabled = enabled, modifier = modifier, content = glyph)
    else IconButton(onClick = action, enabled = enabled, modifier = modifier, content = glyph)
}

@Composable private fun MusicTransport(player: Player?, allowed: () -> Boolean, display: MusicDisplay, compact: Boolean) {
    fun enabled(command: Int) = allowed() && player?.isCommandAvailable(command) == true
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically) {
        TransportIcon(R.drawable.bluefin_previous, "Previous music track",
            display.previous && enabled(Player.COMMAND_SEEK_TO_PREVIOUS), compact = compact) {
            if (enabled(Player.COMMAND_SEEK_TO_PREVIOUS)) player?.seekToPrevious()
        }
        TransportIcon(if (display.playing) R.drawable.bluefin_pause else R.drawable.bluefin_play,
            if (display.playing) "Pause music" else "Play music", enabled(Player.COMMAND_PLAY_PAUSE),
            primary = true, compact = compact) {
            if (enabled(Player.COMMAND_PLAY_PAUSE)) {
                if (player?.isPlaying == true) player.pause() else player?.play()
            }
        }
        TransportIcon(R.drawable.bluefin_next, "Next music track",
            display.next && enabled(Player.COMMAND_SEEK_TO_NEXT), compact = compact) {
            if (enabled(Player.COMMAND_SEEK_TO_NEXT)) player?.seekToNext()
        }
    }
}

@Composable private fun AlbumCover(core: CoreClient, track: SingTrack?, publicItem: FreeLibraryItem?, modifier: Modifier) {
    val cover = modifier.clip(RoundedCornerShape(14.dp))
    if (publicItem != null) {
        if (publicItem.artwork == null) LibraryArtworkFallback(publicItem, cover) else FreeLibraryArtworkView(publicItem, cover)
        return
    }
    val owner = core.account
    var image by remember(track, owner) { mutableStateOf<android.graphics.Bitmap?>(null) }
    LaunchedEffect(track, owner) {
        if (owner != null && track?.libraryId != null && track === MusicService.current()?.singTrack) {
            val result = Artwork.fetch(core, owner, track.artwork)
            if (owner == core.account && track === MusicService.current()?.singTrack) image = result
        }
    }
    val art = image
    if (art != null) Image(art.asImageBitmap(), null, cover, contentScale = ContentScale.Crop)
    else Surface(cover, color = MaterialTheme.colorScheme.onSurface.copy(alpha = .07f)) {
        Box(contentAlignment = Alignment.Center) {
            Icon(painterResource(R.drawable.bluefin_nav_music), null, Modifier.fillMaxSize(.32f),
                tint = MaterialTheme.colorScheme.onSurface.copy(alpha = .6f))
        }
    }
}

@Composable private fun MusicSliders(player: Player?, allowed: () -> Boolean, display: MusicDisplay) {
    var seeking by remember(player) { mutableStateOf<Float?>(null) }
    var adjustingVolume by remember(player) { mutableStateOf<Float?>(null) }
    val duration = display.duration.coerceAtMost(7L * 24 * 60 * 60 * 1000)
    val seekable = allowed() && duration > 0 && player?.isCommandAvailable(Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM) == true
    val shown = (seeking?.toLong() ?: display.position).coerceIn(0, maxOf(1, duration))
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        Text(musicTime(shown), style = MaterialTheme.typography.bodySmall)
        if (duration > 0) Text("−" + musicTime(duration - shown), style = MaterialTheme.typography.bodySmall)
    }
    Slider(value = (seeking ?: shown.toFloat()).coerceIn(0f, maxOf(1f, duration.toFloat())),
        onValueChange = { seeking = it }, valueRange = 0f..maxOf(1f, duration.toFloat()), enabled = seekable,
        onValueChangeFinished = {
            seeking?.let { if (seekable && allowed()) player?.seekTo(it.toLong()) }
            seeking = null
        }, modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Music position" })
    Text("Volume", style = MaterialTheme.typography.bodySmall)
    Slider(value = adjustingVolume ?: display.volume, onValueChange = { adjustingVolume = it; if (allowed()) player?.volume = it },
        onValueChangeFinished = { adjustingVolume = null },
        enabled = allowed() && player?.isCommandAvailable(Player.COMMAND_SET_VOLUME) == true,
        modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Music volume" })
}

/** This surface changes presentation only. Its owner keeps the existing Media3 queue. */
@Composable internal fun ExpandedMusicPlayer(
    core: CoreClient, title: String, subtitle: String, status: String, player: Player?,
    allowed: () -> Boolean, collapse: () -> Unit, stop: () -> Unit,
    attribution: String = "", artworkItem: FreeLibraryItem? = null
) {
    val display = musicDisplay(player)
    var track by remember(player) { mutableStateOf<SingTrack?>(null) }
    val currentAllowed by rememberUpdatedState(allowed)
    LaunchedEffect(player) {
        while (player != null) {
            track = if (currentAllowed()) MusicService.current()?.singTrack else null
            delay(200)
        }
    }
    var singing by remember(track) { mutableStateOf(false) }
    BackHandler(enabled = singing) { singing = false }
    BoxWithConstraints(Modifier.fillMaxSize().then(if (singing) Modifier else Modifier.collapseMusic(collapse)).padding(16.dp)
        .semantics { contentDescription = "Expanded Now Playing" }) {
        val landscape = maxWidth > maxHeight
        val coverSize = if (landscape) minOf(maxWidth * .44f, maxHeight - 96.dp) else minOf(maxWidth, maxHeight * .38f)
        val details: @Composable () -> Unit = {
            Text(display.title.ifBlank { title }, style = MaterialTheme.typography.headlineSmall,
                fontWeight = FontWeight.Bold, maxLines = 2, overflow = TextOverflow.Ellipsis)
            val artist = display.artist.ifBlank { subtitle }
            if (artist.isNotBlank()) Text(artist, style = MaterialTheme.typography.titleMedium)
            if (display.quality.isNotBlank()) Text(display.quality, style = MaterialTheme.typography.bodyMedium)
            if (status.isNotBlank()) Text(status, style = MaterialTheme.typography.bodySmall)
        }
        Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                TransportIcon(R.drawable.bluefin_collapse, "Collapse Now Playing", true, compact = true, action = collapse)
                Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
                    if (track == null) Text("Now Playing", style = MaterialTheme.typography.titleMedium)
                    else FilledTonalButton(onClick = { singing = !singing }) { Text(if (singing) "Done" else "Karaoke") }
                }
                TransportIcon(R.drawable.bluefin_stop, "Stop music", true, compact = true, action = stop)
            }
            val active = track
            if (singing && active != null && player != null) {
                SingAlong(core, player, active, display.position, display.title.ifBlank { title }, attribution,
                    allowed, landscape, Modifier.weight(1f)) {
                    MusicTransport(player, allowed, display, false)
                }
            } else if (landscape) {
                Row(Modifier.weight(1f).fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(24.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
                        AlbumCover(core, track, artworkItem, Modifier.size(coverSize.coerceAtLeast(48.dp)))
                    }
                    Column(Modifier.weight(1f).verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        details()
                        MusicTransport(player, allowed, display, false)
                        MusicSliders(player, allowed, display)
                        if (attribution.isNotBlank()) Text(attribution, style = MaterialTheme.typography.bodySmall)
                    }
                }
            } else {
                Column(Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    AlbumCover(core, track, artworkItem, Modifier.size(coverSize).align(Alignment.CenterHorizontally))
                    details()
                    if (attribution.isNotBlank()) Text(attribution, style = MaterialTheme.typography.bodySmall)
                }
                MusicTransport(player, allowed, display, false)
                MusicSliders(player, allowed, display)
            }
        }
    }
}

@Composable private fun attachedMusicController(service: MusicService?): MediaController? {
    val context = LocalContext.current
    var controller by remember(service) { mutableStateOf<MediaController?>(null) }
    DisposableEffect(service) {
        var disposed = false
        val future = if (service == null) null else MediaController.Builder(context,
            SessionToken(context, ComponentName(context, MusicService::class.java))).buildAsync()
        future?.addListener({
            if (!disposed && MusicService.current() === service)
                runCatching { future.get() }.onSuccess { controller = it }
        }, androidx.core.content.ContextCompat.getMainExecutor(context))
        onDispose { disposed = true; future?.let(MediaController::releaseFuture) }
    }
    return controller
}

/** The bottom bar attaches only to an existing service. It never starts a queue. */
@Composable internal fun MusicNowPlaying(open: () -> Unit) {
    val context = LocalContext.current
    val core = remember(context) { BluefinRuntime.core(context) }
    var service by remember { mutableStateOf<MusicService?>(null) }
    LaunchedEffect(Unit) {
        while (true) {
            service = MusicService.current()?.takeIf { it.hasActivePlayback && !core.cleanupPending }
            delay(200)
        }
    }
    val owned = service ?: return
    val owner = remember(owned) { core.account }
    val player = attachedMusicController(owned)
    val display = musicDisplay(player)
    val allowed = { MusicService.current() === owned && owned.hasActivePlayback && core.account == owner && !core.cleanupPending }
    if (!allowed()) return
    Surface(Modifier.fillMaxWidth().semantics { contentDescription = "Bottom music mini-player" },
        tonalElevation = 0.dp, shadowElevation = 0.dp, color = MaterialTheme.colorScheme.surface) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            TextButton(onClick = { if (allowed()) open() }, modifier = Modifier.weight(1f)
                .semantics { contentDescription = "Open Now Playing" }) {
                Text(display.title.ifBlank { "Music" }, maxLines = 2)
            }
            Box(Modifier.width(152.dp)) { MusicTransport(player, allowed, display, true) }
        }
    }
}

/** Reopening the mini-player keeps the same service/session and queue position. */
@Composable internal fun CurrentMusicScreen(model: LibraryModel, done: () -> Unit) {
    val owned = remember { MusicService.current() }
    val owner = remember(owned) { model.core.account }
    val player = attachedMusicController(owned)
    val scope = rememberCoroutineScope()
    var status by remember { mutableStateOf("") }
    var publicSelection by remember { mutableStateOf<FreeLibraryPlayback?>(null) }
    val allowed = { owned != null && MusicService.current() === owned && owned.hasActivePlayback &&
        model.core.account == owner && !model.core.cleanupPending }
    LaunchedEffect(owned) {
        while (allowed()) {
            status = owned?.status.orEmpty()
            publicSelection = owned?.publicPlayback
            delay(200)
        }
        done()
    }
    BackHandler(onBack = done)
    ExpandedMusicPlayer(model.core, publicSelection?.item?.title ?: "Music", publicSelection?.item?.creator.orEmpty(), status, player, allowed,
        collapse = done, stop = { scope.launch { if (allowed()) MusicService.stopAndJoin(); done() } },
        attribution = publicSelection?.item?.let { it.attribution + "\n" + it.licenseName }.orEmpty(),
        artworkItem = publicSelection?.item)
}
