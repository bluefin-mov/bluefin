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
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.platform.LocalContext
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import kotlinx.coroutines.launch
import androidx.compose.ui.unit.dp
import androidx.media3.common.Player
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import org.json.JSONObject

internal data class SingCue(val from: Int, val to: Int, val startMs: Long, val endMs: Long)
internal enum class SingVoice(val title: String) {
    Lead("Voice 1"), Partner("Voice 2"), Together("Together"), Backing("Backing")
}

internal data class SingLine(
    val text: String, val startMs: Long?, val cues: List<SingCue> = emptyList(),
    val voice: SingVoice? = null
) {
    fun singing(now: Long, latest: Boolean): Boolean {
        if (voice == null || cues.isEmpty()) return latest
        return now >= cues.first().startMs && now < cues.last().endMs
    }
}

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
    var cueCount = 0
    return List(lines.length()) { index ->
        val line = lines.getJSONObject(index)
        val text = line.get("Text") as String
        total += text.length
        require(text.length <= 8192 && total <= 262144)
        val start = ticks(line.opt("Start"))?.let { (it + offset) / 10000 }
        // Broken optional word timing must never hide otherwise useful lines.
        val cues = runCatching {
            val raw = line.getJSONArray("Cues")
            cueCount += raw.length()
            require(start != null && raw.length() <= 1000 && cueCount <= 16384)
            var previous = 0
            var previousEnd = Long.MIN_VALUE
            List(raw.length()) { i ->
                val cue = raw.getJSONObject(i)
                val from = cue.getInt("Position")
                val to = cue.getInt("EndPosition")
                val begin = requireNotNull(ticks(cue.get("Start")))
                val end = requireNotNull(ticks(cue.get("End")))
                require(from >= previous && to > from && to <= text.length && begin >= previousEnd && end > begin)
                require(!text[from].isLowSurrogate() && !text[to - 1].isHighSurrogate())
                previous = to
                previousEnd = end
                SingCue(from, to, (begin + offset) / 10000, (end + offset) / 10000)
            }
        }.getOrDefault(emptyList())
        SingLine(text, start, cues)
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
    var compatible by remember(track) { mutableStateOf(false) }
    var amount by remember(track) { mutableFloatStateOf(0f) }
    var lyrics by remember(track) { mutableStateOf<List<SingLine>?>(null) }
    val cache = LocalContext.current.cacheDir
    val scope = rememberCoroutineScope()
    var preparation by remember(track) { mutableStateOf<kotlinx.coroutines.Job?>(null) }
    var mix by remember(track) { mutableStateOf<SingMix?>(null) }
    var status by remember(track) { mutableStateOf("") }
    var vocal by remember(track) { mutableFloatStateOf(.25f) }
    var following by remember(track) { mutableStateOf(true) }
    DisposableEffect(track, service) {
        onDispose {
            preparation?.cancel()
            if (service.singTrack === track) processor.restore()
        }
    }
    LaunchedEffect(track, service) {
        while (current()) {
            stereo = processor.stereo
            compatible = processor.compatible
            amount = processor.amount
            if (mix !== processor.stems) mix = processor.stems
            delay(200)
        }
        preparation?.cancel()
        if (service.singTrack === track) processor.restore()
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
        if (compatible && owner != null && track.libraryId != null && track.sourceId != null) {
            when {
                mix != null -> {
                    Text("Lead vocal  ·  " + (vocal * 100).toInt() + "%", style = MaterialTheme.typography.titleMedium)
                    Slider(value = vocal, onValueChange = {
                        if (current()) { processor.vocal = it; vocal = it }
                    }, modifier = Modifier.semantics { contentDescription = "Lead vocal level" })
                    TextButton(onClick = {
                        if (current()) { processor.restore(); mix = null; following = true }
                    }) { Text("Original recording") }
                }
                preparation != null -> {
                    LinearProgressIndicator(Modifier.fillMaxWidth())
                    TextButton(onClick = { preparation?.cancel() }) { Text("Cancel") }
                }
                else -> Button(onClick = {
                    if (preparation == null && current()) {
                        status = "Checking for vocals…"
                        preparation = scope.launch {
                            try {
                                val ready = prepareSing(core, owner, track, cache, ::current) { status = it }
                                if (current() && processor.compatible) {
                                    processor.amount = 0f
                                    processor.vocal = vocal
                                    processor.stems = ready
                                    mix = ready
                                    following = true
                                }
                                status = ""
                            } catch (cancelled: CancellationException) {
                                status = ""
                                throw cancelled
                            } catch (_: Exception) {
                                status = "Separate vocals unavailable. Try again or use center reduction."
                            } finally { preparation = null }
                        }
                    }
                }) { Text("Prepare separate vocals") }
            }
            if (status.isNotBlank()) Text(status, style = MaterialTheme.typography.bodySmall)
        }
        if (stereo && mix == null) {
            Text("Reduce center  ·  " + (amount * 100).toInt() + "%", style = MaterialTheme.typography.titleMedium)
            Slider(value = amount, onValueChange = {
                if (current() && processor.stereo) {
                    processor.amount = it
                    amount = it
                }
            }, modifier = Modifier.semantics { contentDescription = "Reduce center" })
            Text("Softens centered vocals and instruments in stereo recordings.", style = MaterialTheme.typography.bodySmall)
        } else if (!stereo && mix == null) Text("Center reduction needs stereo audio.", style = MaterialTheme.typography.bodyMedium)
        SingMicrophone(track, ::current)
        if (!following) TextButton(onClick = { following = true }) { Text("Follow lyrics") }
        if (attribution.isNotBlank()) Text(attribution, style = MaterialTheme.typography.bodySmall)
    }
    val lines: @Composable (Modifier) -> Unit = { pane ->
        val words = mix?.lines ?: lyrics
        val now = position + track.startMs
        val state = rememberLazyListState()
        val active = words?.let { activeLyric(it, position + track.startMs) } ?: -1
        val dragging by state.interactionSource.collectIsDraggedAsState()
        LaunchedEffect(dragging) { if (dragging) following = false }
        LaunchedEffect(active, following, mix) {
            if (following && active >= 0) state.animateScrollToItem((active - 1).coerceAtLeast(0))
        }
        LazyColumn(pane, state = state, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (words.isNullOrEmpty()) item {
                Text(if (words == null) "Finding lyrics…" else "No lyrics available for this track.",
                    style = MaterialTheme.typography.titleMedium)
            }
            itemsIndexed(words.orEmpty()) { index, line ->
                val target = line.startMs?.minus(track.startMs)
                val enabled = target != null && target >= 0 && player.isCommandAvailable(Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM)
                val singing = line.singing(now, index == active)
                val style = if (singing || line.startMs == null) MaterialTheme.colorScheme.onSurface
                    else MaterialTheme.colorScheme.onSurface.copy(alpha = .68f)
                val label: @Composable () -> Unit = {
                    val cue = if (singing) line.cues.firstOrNull { now >= it.startMs && now < it.endMs } else null
                    val text = buildAnnotatedString {
                        append(line.text)
                        if (cue != null) addStyle(SpanStyle(color = MaterialTheme.colorScheme.onPrimary,
                            background = MaterialTheme.colorScheme.primary), cue.from, cue.to)
                    }
                    val align = when (line.voice) {
                        SingVoice.Partner -> TextAlign.End
                        SingVoice.Together -> TextAlign.Center
                        else -> TextAlign.Start
                    }
                    Column(Modifier.fillMaxWidth()) {
                        line.voice?.let { part ->
                            Text(part.title, Modifier.fillMaxWidth(), textAlign = align,
                                style = MaterialTheme.typography.labelLarge,
                                color = if (singing) MaterialTheme.colorScheme.primary else style)
                        }
                        Text(text, Modifier.fillMaxWidth(), style = MaterialTheme.typography.headlineSmall,
                            textAlign = align, fontWeight = if (singing) FontWeight.Bold else FontWeight.Normal, color = style)
                    }
                }
                if (enabled) TextButton(onClick = {
                    if (current() && target != null && player.isCommandAvailable(Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM))
                        { following = true; player.seekTo(target) }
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
