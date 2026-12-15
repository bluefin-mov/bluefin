package org.bluefin.android

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.media3.common.Player
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import org.json.JSONObject

internal data class SingLine(val text: String, val startMs: Long?)

private fun ticks(value: Any?): Long? {
    if (value == null || value === JSONObject.NULL) return null
    require(value is Long || value is Int)
    return (value as Number).toLong().also { require(it in -9007199254740991L..9007199254740991L) }
}

internal fun singLines(value: JSONObject): List<SingLine> {
    val lines = value.getJSONArray("Lyrics")
    require(lines.length() <= 4096)
    val offset = ticks(value.optJSONObject("Metadata")?.opt("Offset")) ?: 0L
    var total = 0
    return List(lines.length()) { index ->
        val line = lines.getJSONObject(index)
        val text = line.get("Text") as String
        total += text.length
        require(text.length <= 8192 && total <= 262144)
        SingLine(text, ticks(line.opt("Start"))?.let { (it + offset) / 10000 })
    }
}

internal fun activeLyric(lines: List<SingLine>, timeMs: Long): Int {
    var best = -1
    var latest = Long.MIN_VALUE
    lines.forEachIndexed { index, line ->
        val start = line.startMs
        if (start != null && start in latest..timeMs) {
            latest = start
            best = index
        }
    }
    return best
}

@Composable internal fun SingAlong(core: CoreClient, player: Player, track: SingTrack, position: Long,
    title: String, attribution: String, allowed: () -> Boolean, wide: Boolean, modifier: Modifier,
    transport: @Composable () -> Unit) {
    val service = MusicService.current() ?: return
    val owner = remember(track) { core.account }
    val permission by rememberUpdatedState(allowed)
    fun current() = permission() && service === MusicService.current() && track === service.singTrack &&
        core.account == owner && !core.cleanupPending
    val processor = service.singProcessor
    var stereo by remember(track) { mutableStateOf(false) }
    var amount by remember(track) { mutableFloatStateOf(0f) }
    var lyrics by remember(track) { mutableStateOf<List<SingLine>?>(null) }
    DisposableEffect(track, service) {
        onDispose { if (service.singTrack === track) processor.amount = 0f }
    }
    LaunchedEffect(track, service) {
        while (current()) {
            stereo = processor.stereo
            amount = processor.amount
            delay(200)
        }
        if (service.singTrack === track) processor.amount = 0f
    }
    LaunchedEffect(track, owner) {
        if (!current()) return@LaunchedEffect
        val result = try {
            if (track.libraryId == null || owner == null) emptyList()
            else singLines(core.callOwned(owner, "lyrics", JSONObject().put("itemId", track.libraryId)))
        } catch (cancelled: CancellationException) { throw cancelled }
        catch (_: Exception) { emptyList() }
        if (current()) lyrics = result
    }
    if (!current()) return
    val controls: @Composable () -> Unit = {
        Text(title, style = MaterialTheme.typography.headlineSmall, maxLines = 2)
        transport()
        if (stereo) {
            Text("Reduce center  ·  " + (amount * 100).toInt() + "%", style = MaterialTheme.typography.titleMedium)
            Slider(value = amount, onValueChange = {
                if (current() && processor.stereo) {
                    processor.amount = it
                    amount = it
                }
            }, modifier = Modifier.semantics { contentDescription = "Reduce center" })
            Text("Softens centered vocals and instruments in stereo recordings.", style = MaterialTheme.typography.bodySmall)
        } else Text("Center reduction needs stereo audio.", style = MaterialTheme.typography.bodyMedium)
        if (attribution.isNotBlank()) Text(attribution, style = MaterialTheme.typography.bodySmall)
    }
    val lines: @Composable (Modifier) -> Unit = { pane ->
        val words = lyrics
        val state = rememberLazyListState()
        val active = words?.let { activeLyric(it, position + track.startMs) } ?: -1
        LaunchedEffect(active) {
            if (active >= 0) state.animateScrollToItem((active - 1).coerceAtLeast(0))
        }
        LazyColumn(pane, state = state, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (words.isNullOrEmpty()) item {
                Text(if (words == null) "Finding lyrics…" else "No lyrics available for this track.",
                    style = MaterialTheme.typography.titleMedium)
            }
            itemsIndexed(words.orEmpty()) { index, line ->
                val target = line.startMs?.minus(track.startMs)
                val enabled = target != null && target >= 0 && player.isCommandAvailable(Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM)
                val style = if (active == index || line.startMs == null) MaterialTheme.colorScheme.onSurface
                    else MaterialTheme.colorScheme.onSurface.copy(alpha = .68f)
                val label: @Composable () -> Unit = {
                    Text(line.text, Modifier.fillMaxWidth(), style = MaterialTheme.typography.headlineSmall,
                        fontWeight = if (active == index) FontWeight.Bold else FontWeight.Normal, color = style)
                }
                if (enabled) TextButton(onClick = {
                    if (current() && target != null && player.isCommandAvailable(Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM))
                        player.seekTo(target)
                }) { label() } else label()
            }
        }
    }
    if (wide) Row(modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(24.dp)) {
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) { controls() }
        lines(Modifier.weight(1.3f).fillMaxHeight())
    } else Column(modifier.fillMaxWidth()) {
        lines(Modifier.weight(1f).fillMaxWidth())
        Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) { controls() }
    }
}
