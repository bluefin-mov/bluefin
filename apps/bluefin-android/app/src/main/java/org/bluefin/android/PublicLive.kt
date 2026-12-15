package org.bluefin.android

import android.content.Context
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.foundation.combinedClickable
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.input.key.*
import androidx.compose.ui.semantics.clearAndSetSemantics
import kotlinx.coroutines.launch
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import org.json.JSONObject
import java.net.URI
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import kotlinx.coroutines.delay

/** Anonymous records from the released shared catalog, never a library media plan. */
data class PublicLiveChannel(val id: String, val name: String, val description: String,
    val streamUrl: String, val sourceUrl: String, val licenseUrl: String, val credit: String, val artworkUrl: String? = null) {
    val item get() = LibraryItem(id, name, "TvChannel", description)
    companion object {
        private val streams = mapOf("public-live-ebs" to "ebs", "public-live-ebsplus" to "ebsplus")
        private val radio = listOf("aac", "rock", "global", "mellow").associateBy { "public-live-rp-$it" }
        fun isFixed(id: String) = id in streams || id in radio
        fun isIdentity(id: String) = isFixed(id) || publicDirectoryIdentity(id)
        private fun text(value: JSONObject, key: String, limit: Int): String = value.getString(key).also {
            require(it.isNotBlank() && it.length <= limit && it.none { c -> c.code < 32 || c.code == 127 }) { "Invalid free TV metadata" }
        }
        private fun reference(value: JSONObject, key: String): String = text(value, key, 2048).also {
            val url = URI(it)
            require(url.scheme == "https" && url.host == "audiovisual.ec.europa.eu" &&
                url.port in listOf(-1, 443) && url.rawUserInfo == null && url.rawQuery == null && url.rawFragment == null) { "Invalid free TV source" }
        }
        private fun artwork(value: JSONObject) = value.optString("artworkUrl").takeIf {
            it.isNotBlank() && it.length <= 3072 && catalogPublicHttps(it)
        }
        fun parse(value: JSONObject): PublicLiveChannel {
            val id = text(value, "id", 64)
            radio[id]?.let { mix ->
                val target = "https://stream.radioparadise.com/$mix-320"
                require(value.getString("streamUrl") == target)
                require(value.getString("sourceUrl") == "https://radioparadise.com/")
                require(value.getString("licenseUrl") == "https://radioparadise.com/listen/stream-links")
                return PublicLiveChannel(id, text(value, "name", 128), text(value, "description", 2048),
                    target, value.getString("sourceUrl"), value.getString("licenseUrl"), text(value, "credit", 2048), artwork(value))
            }
            val slug = requireNotNull(streams[id]) { "This free TV channel is unavailable" }
            val stream = text(value, "streamUrl", 2048)
            require(stream == "https://streams.prd.commavservices.eu/live/$slug/index.m3u8") { "Invalid free TV stream" }
            return PublicLiveChannel(id, text(value, "name", 128), text(value, "description", 2048), stream,
                reference(value, "sourceUrl"), reference(value, "licenseUrl"), text(value, "credit", 2048), artwork(value))
        }
        internal fun parseDirectory(value: JSONObject): PublicLiveChannel {
            val id = text(value, "id", 64); require(publicDirectoryIdentity(id))
            require(listOf("headers", "token", "server", "account", "referrer", "userAgent").none(value::has))
            val stream = text(value, "streamUrl", 3072)
            require(catalogPublicHttps(stream) && URI(stream).path.lowercase().endsWith(".m3u8"))
            val source = text(value, "sourceUrl", 3072); require(catalogPublicHttps(source))
            val rights = text(value, "licenseUrl", 256); require(rights == "https://github.com/iptv-org/iptv#legal")
            require(text(value, "country", 2).matches(Regex("[A-Z]{2}")))
            val categories = value.getJSONArray("categories"); require(categories.length() <= 16)
            repeat(categories.length()) { require(categories.getString(it).length <= 64 && categories.getString(it).none(Char::isISOControl)) }
            return PublicLiveChannel(id, text(value, "name", 200), text(value, "description", 4096), stream,
                source, rights, text(value, "credit", 2048), artwork(value))
        }
        fun parseCatalog(value: JSONObject): List<PublicLiveChannel> {
            val entries = value.getJSONArray("Items")
            require(entries.length() in 1..32) { "The free TV catalog is unavailable" }
            return (0 until entries.length()).map { parse(entries.getJSONObject(it)) }.also {
                require(it.map { channel -> channel.id }.distinct().size == it.size) { "Duplicate free TV channel" }
            }
        }
    }
}

internal data class PublicProgramme(val title: String, val start: Instant, val end: Instant, val description: String)
internal fun publicProgrammes(data: JSONObject, ids: List<String>): Map<String, List<PublicProgramme>> {
    val output = mutableMapOf<String, MutableList<PublicProgramme>>()
    val rows = data.getJSONArray("programs")
    require(rows.length() <= 4096)
    repeat(rows.length()) { index ->
        val row = rows.optJSONObject(index) ?: return@repeat
        val id = row.optString("channelId")
        if (id !in ids) return@repeat
        val title = row.optString("title").trim().takeIf { it.isNotEmpty() && it.length <= 1024 } ?: return@repeat
        val start = runCatching { Instant.parse(row.getString("start")) }.getOrNull() ?: return@repeat
        val end = runCatching { Instant.parse(row.getString("end")) }.getOrNull() ?: return@repeat
        if (end > start) output.getOrPut(id) { mutableListOf() }.add(PublicProgramme(title, start, end,
            row.optString("description").takeUnless { it == "null" }.orEmpty().take(4096)))
    }
    return output
}

object PublicLivePreference {
    private const val KEY = "freeTV.enabled"
    internal fun store(context: Context) = context.getSharedPreferences("bluefin.public-media", Context.MODE_PRIVATE)
    internal fun read(context: Context): PublicLiveAccess = runCatching {
        val values = store(context)
        PublicLiveAccess(values.getBoolean(KEY, true), values.getBoolean("freeTV.iptv-org.enabled", true),
            FreeLibraryPreferences.read(context).country, values.getLong("freeTV.revision", 0))
    }.getOrElse { PublicLiveAccess(false, false, "unselected", 0) }
    fun enabled(context: Context) = read(context).enabled
    private fun save(context: Context, key: String, enabled: Boolean) {
        val values = store(context)
        check(values.edit().putBoolean(key, enabled).putLong("freeTV.revision", values.getLong("freeTV.revision", 0) + 1).commit()) {
            "Free TV settings could not be saved."
        }
    }
    fun set(context: Context, enabled: Boolean) = save(context, KEY, enabled)
    internal fun directory(context: Context, enabled: Boolean) = save(context, "freeTV.iptv-org.enabled", enabled)
}

@Composable internal fun PublicLiveScreen(model: LibraryModel, television: Boolean,
    connect: () -> Unit, library: (LibraryItem) -> Unit, play: (PublicLivePlayback) -> Unit) {
    val context = LocalContext.current
    val uri = LocalUriHandler.current
    val access = rememberPublicLiveAccess()
    val owner = model.core.account
    var revision by remember { mutableIntStateOf(0) }
    var channels by remember(access, owner) { mutableStateOf<List<PublicLiveChannel>>(emptyList()) }
    var loading by remember(access) { mutableStateOf(false) }
    var problem by remember(access) { mutableStateOf<String?>(null) }
    var draft by remember { mutableStateOf("") }
    var query by remember { mutableStateOf<String?>(null) }
    val window = remember(access, query, revision, owner) { PublicLiveDirectoryWindow() }
    var point by remember(window) { mutableStateOf(window.known.first()) }
    var pageRevision by remember(window) { mutableIntStateOf(0) }
    var directoryLoading by remember(window) { mutableStateOf(false) }
    var directoryError by remember(window) { mutableStateOf<String?>(null) }
    var notice by remember(window) { mutableStateOf("Public streams supplied by IPTV.org. Broadcasters retain their rights, advertising and regional restrictions.") }
    val entries = remember(window, pageRevision) { window.items }
    fun current() = model.core.account == owner && PublicLivePreference.read(context) == access
    LaunchedEffect(access, revision, owner) {
        channels = emptyList(); problem = null; loading = access.enabled
        if (access.enabled) try {
            val result = model.core.publicLiveChannels()
            currentCoroutineContext().ensureActive()
            if (current()) channels = result
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { if (current()) problem = "Free channels could not load. Try again." }
        finally { if (current()) loading = false }
    }
    LaunchedEffect(window, point) {
        if (!access.enabled || !access.directoryEnabled) return@LaunchedEffect
        directoryLoading = true; directoryError = null
        try {
            var nextPoint = point
            for (attempt in 0 until 5) {
                val page = model.core.publicLiveDirectory(access, query, nextPoint.cursor, ::current)
                if (!current()) throw CancellationException("Channel settings changed.")
                window.accept(nextPoint, page); notice = page.notice; pageRevision++
                val next = window.known.getOrNull(nextPoint.index + 1)
                if (page.items.isNotEmpty() || next == null) break
                if (attempt == 4) error("The directory returned five empty pages. Refresh channels to retry.")
                nextPoint = next
            }
        } catch (e: CancellationException) { throw e }
        catch (e: Exception) { if (current()) directoryError = e.message ?: "The channel directory could not load." }
        finally { if (current()) directoryLoading = false }
    }
    fun setting(change: () -> Unit) { runCatching(change).onFailure { problem = it.message ?: "The setting could not be saved." } }
    val listState = rememberLazyListState()
    val firstStation = remember { FocusRequester() }
    val visibleIds by remember(listState, access) { derivedStateOf {
        listState.layoutInfo.visibleItemsInfo.mapNotNull { it.key as? String }.filter(access::permits).distinct().take(40)
    } }
    var programmes by remember(access, owner) { mutableStateOf<Map<String, List<PublicProgramme>>>(emptyMap()) }
    var clock by remember { mutableStateOf(Instant.now()) }
    LaunchedEffect(visibleIds, access, owner) {
        if (visibleIds.isEmpty()) return@LaunchedEffect
        val ids = visibleIds
        delay(180)
        while (current()) {
            try {
                val result = model.core.publicLiveGuide(ids)
                currentCoroutineContext().ensureActive()
                if (current()) programmes = result
            } catch (e: CancellationException) { throw e }
            catch (_: Exception) { /* Channel playback remains available during guide outages. */ }
            delay(300_000)
        }
    }
    LaunchedEffect(Unit) { while (true) { clock = Instant.now(); delay(30_000) } }
    val scope = rememberCoroutineScope()
    var offset by remember { mutableIntStateOf(0) }
    var searching by remember { mutableStateOf(false) }
    var settings by remember { mutableStateOf(false) }
    var favorites by remember { mutableStateOf(false) }
    val prefs = remember(context) { PublicLivePreference.store(context) }
    var stars by remember { mutableStateOf(prefs.getStringSet("guideStars", emptySet()).orEmpty().toSet()) }
    var changed by remember(owner) { mutableStateOf(emptyMap<String, Boolean>()) }
    var savedStations by remember(owner) { mutableStateOf(emptyList<LibraryItem>()) }
    var selected by remember(owner, access) { mutableStateOf<GuideStation?>(null) }
    var airing by remember(owner, access) { mutableStateOf<GuideShow?>(null) }
    var busy by remember(owner) { mutableStateOf(false) }
    var message by remember(owner) { mutableStateOf<String?>(null) }
    val start = Instant.ofEpochSecond(clock.epochSecond / 1800 * 1800 + offset * 7200L)
    val fmt = remember { DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT).withZone(ZoneId.systemDefault()) }
    val date = remember { DateTimeFormatter.ofPattern("EEE, MMM d").withZone(ZoneId.systemDefault()) }
    var shows by remember(owner, start, query) { mutableStateOf(emptyMap<String, List<GuideShow>>()) }
    var results by remember(owner, query, revision) { mutableStateOf(emptyList<Pair<GuideStation, GuideShow>>()) }
    LaunchedEffect(owner, revision, favorites) {
        if (owner == null) return@LaunchedEffect
        try {
            val saved = model.core.callOwned(owner, "liveChannels", JSONObject().put("limit", 200).put("isFavorite", true))
            savedStations = saved.items()
            if (!query.isNullOrEmpty()) {
                val hits = model.core.callOwned(owner, "livePrograms", JSONObject().put("searchTerm", query)
                    .put("minEndDate", clock.toString()).put("limit", 32)).getJSONArray("Items")
                results = (0 until hits.length()).mapNotNull { i ->
                    val row = hits.getJSONObject(i)
                    val id = row.optString("ChannelId").takeIf { it.isNotBlank() } ?: return@mapNotNull null
                    val show = parseGuideShow(row) ?: return@mapNotNull null
                    GuideStation(LibraryItem(id, row.optString("ChannelName", "Live TV"), "TvChannel")) to show
                }
            }
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { problem = "Favorites or program search could not refresh." }
    }
    val visibleLibrary by remember(listState) { derivedStateOf {
        listState.layoutInfo.visibleItemsInfo.mapNotNull { it.key as? String }
            .filter { it.startsWith("tuner:") }.map { it.removePrefix("tuner:") }.take(32)
    } }
    LaunchedEffect(owner, start, visibleLibrary, revision) {
        if (owner == null || visibleLibrary.isEmpty()) return@LaunchedEffect
        delay(150)
        try {
            val rows = model.core.callOwned(owner, "livePrograms", JSONObject().put("channelIds", org.json.JSONArray(visibleLibrary))
                .put("minEndDate", start.toString()).put("maxStartDate", start.plusSeconds(7200).toString()).put("limit", 200)).getJSONArray("Items")
            val byId = (0 until rows.length()).map { rows.getJSONObject(it) }.groupBy { it.optString("ChannelId").replace("-", "").lowercase() }
            shows = visibleLibrary.associateWith { id -> byId[id.replace("-", "").lowercase()].orEmpty().mapNotNull(::parseGuideShow) }
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { problem = "Your program schedule could not refresh." }
    }
    fun starred(s: GuideStation): Boolean = if (s.external != null) s.item.id in stars
        else changed[s.item.id] ?: savedStations.any { it.id == s.item.id }
    fun favorite(s: GuideStation) {
        val id = s.item.id
        val value = !starred(s)
        if (s.external != null) {
            stars = if (value) stars + id else stars - id
            prefs.edit().putStringSet("guideStars", stars).apply()
        } else if (owner != null && !busy) scope.launch {
            busy = true
            try {
                model.core.callOwned(owner, "favorite", JSONObject().put("itemId", id).put("favorite", value))
                if (current()) changed = changed + (id to value)
            } catch (e: CancellationException) { throw e }
            catch (_: Exception) { message = "Couldn’t update favorites." }
            finally { busy = false }
        }
    }
    fun watch(s: GuideStation) {
        if (!current()) return
        if (s.external != null) play(PublicLivePlayback(s.external, access)) else library(s.item)
    }
    fun search() {
        query = draft.trim().takeIf(String::isNotBlank)
        if (owner != null) model.browse("Live TV", query.orEmpty())
        revision++
    }
    val stations = if (owner == null) emptyList() else if (favorites) savedStations.filter { it.name.contains(query.orEmpty(), true) } else model.rows
    // Saved directory stations can be outside the retained guide pages.
    var recovered by remember(access, owner, stars, favorites) { mutableStateOf<List<PublicLiveChannel>>(emptyList()) }
    LaunchedEffect(access, owner, stars, favorites) {
        if (!favorites || !access.directoryEnabled || !access.enabled) return@LaunchedEffect
        for (id in stars.filter(::publicDirectoryIdentity)) {
            val channel = try {
                model.core.publicLiveChannel(id, access, ::current)
            } catch (e: CancellationException) { throw e }
            catch (_: Exception) { continue }
            if (current()) recovered = recovered + channel
        }
    }
    val fixed = channels.filter { it.name.contains(query.orEmpty(), true) }
    val publicRows = (fixed.filterNot { it.id.startsWith("public-live-rp-") } + entries +
        recovered.filter { it.name.contains(query.orEmpty(), true) } + fixed.filter { it.id.startsWith("public-live-rp-") })
        .distinctBy { it.id }
        .filter { c -> access.permits(c.id) && (!favorites || c.id in stars) && stations.none { it.name.equals(c.name, true) } }
    Column(Modifier.fillMaxSize()) {
        LazyRow(Modifier.onPreviewKeyEvent { event ->
            if (event.key == Key.DirectionDown && event.type == KeyEventType.KeyDown && !searching && !settings &&
                (stations.isNotEmpty() || publicRows.isNotEmpty())) {
                scope.launch {
                    listState.scrollToItem(0)
                    withFrameNanos { }
                    runCatching { firstStation.requestFocus() }
                }
                true
            } else false
        }, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            item { TextButton(onClick = { offset-- }) { Text("Earlier") } }
            item { TextButton(onClick = { offset = 0 }) { Text("Now") } }
            item { TextButton(onClick = { offset++ }) { Text("Later") } }
            item { FilterChip(selected = favorites, onClick = { favorites = !favorites }, label = { Text("Favorites") }) }
            item { TextButton(onClick = { searching = !searching; if (!searching) { draft = ""; search() } }) { Text(if (searching) "Clear search" else "Search") } }
            item { TextButton(onClick = { settings = !settings }) { Text("Sources") } }
        }
        directoryError?.let { text -> TextButton(onClick = { revision++ }) { Text("$text Retry") } }
        if (settings) {
            Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Free TV")
                Switch(access.enabled, { setting { PublicLivePreference.set(context, it) } })
                Text("IPTV.org")
                Switch(access.directoryEnabled, { setting { PublicLivePreference.directory(context, it) } })
            }
            Text(notice, style = MaterialTheme.typography.bodySmall)
            if (owner == null) TextButton(onClick = connect) { Text("Bluefin Connect") }
        }
        if (searching) TextEntry(draft, { draft = it.take(120) }, "Find channels or programs", television, Modifier.fillMaxWidth(),
            imeAction = ImeAction.Search, submit = { search() })
        Row(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
            Text(date.format(start), Modifier.fillMaxWidth(.28f), style = MaterialTheme.typography.labelMedium)
            repeat(4) { i -> Text(fmt.format(start.plusSeconds(i * 1800L)), Modifier.weight(1f), style = MaterialTheme.typography.labelSmall, maxLines = 1) }
        }
        LazyColumn(Modifier.fillMaxSize(), state = listState, verticalArrangement = Arrangement.spacedBy(4.dp), contentPadding = PaddingValues(bottom = 24.dp)) {
            if (loading) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
            problem?.let { text -> item { TextButton(onClick = { revision++ }) { Text("$text Retry") } } }
            items(results) { (s, show) -> TextButton(onClick = { selected = s; airing = show }) { Text(show.title + " · " + date.format(show.start) + " " + fmt.format(show.start)) } }
            items(stations, key = { "tuner:" + it.id }) { item ->
                val s = GuideStation(item.copy(type = "TvChannel"))
                if (!favorites || starred(s)) GuideLine(s, model, starred(s), shows[item.id].orEmpty(), start, clock,
                    firstStation.takeIf { stations.firstOrNull()?.id == item.id },
                    { favorite(s) }, { selected = s; airing = it }, { offset++ })
            }
            if (!favorites && owner != null && stations.size < model.total && !model.busy) item {
                LaunchedEffect(stations.size) { model.more() }
            }
            window.earlier?.let { earlier -> item {
                TextButton(onClick = { if (current() && !directoryLoading) point = earlier }) { Text("Earlier channels") }
            } }
            items(publicRows, key = { it.id }) { channel ->
                val s = GuideStation(channel.item, channel)
                val rows = programmes[channel.id].orEmpty().map { GuideShow(null, it.title, it.start, it.end, it.description.orEmpty()) }
                GuideLine(s, model, starred(s), rows, start, clock,
                    firstStation.takeIf { stations.isEmpty() && publicRows.firstOrNull()?.id == channel.id }, { favorite(s) }, { selected = s; airing = it }, { offset++ })
            }
            if (directoryLoading) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }

            if (favorites && stations.isEmpty() && publicRows.isEmpty()) item { Text("Hold a channel to add it to Favorites.") }
            if (!favorites) window.next?.let { next -> item(key = "directory-next-" + next.index) {
                Spacer(Modifier.height(1.dp))
                if (!directoryLoading && directoryError == null) LaunchedEffect(next) { if (current()) point = next }
            } }
        }
    }
    selected?.let { station ->
        val show = airing
        fun dismiss() { selected = null; airing = null; message = null }
        AlertDialog(onDismissRequest = { dismiss() }, title = { Text(show?.title ?: station.item.name) },
            text = { Column {
                if (show != null) {
                    Text(station.item.name + " · " + date.format(show.start) + " " + fmt.format(show.start) + " – " + fmt.format(show.end))
                    Text(show.description, maxLines = 4)
                }
                station.external?.let { channel ->
                    Text(channel.credit, style = MaterialTheme.typography.bodySmall)
                    if (!television) TextButton(onClick = { runCatching { uri.openUri(channel.sourceUrl) } }) { Text("Broadcaster") }
                }
                TextButton(onClick = { favorite(station) }, enabled = !busy) {
                    Text(if (starred(station)) "Remove from favorites" else "Add to favorites")
                }
                if (owner != null && station.external == null && show?.id != null && show.end > clock) {
                    TextButton(enabled = !busy && message != "Recording scheduled", onClick = {
                        scope.launch {
                            busy = true
                            try {
                                val result = model.core.callOwned(owner, "recordProgram", JSONObject()
                                    .put("programId", show.id).put("channelId", station.item.id))
                                if (selected == station && current()) message = if (result.optBoolean("scheduled")) "Recording scheduled" else "Check your DVR schedule."
                            } catch (e: CancellationException) { throw e }
                            catch (_: Exception) { if (selected == station) message = "Couldn’t confirm the recording. Check your DVR schedule." }
                            finally { busy = false }
                        }
                    }) { Text("Record") }
                }
                message?.let { Text(it) }
            } }, confirmButton = { Button(onClick = { dismiss(); watch(station) }) {
                Text(if (station.item.id.startsWith("public-live-rp-")) "Listen" else "Watch channel")
            } }, dismissButton = { TextButton(onClick = { dismiss() }) { Text("Close") } })
    }
}

private data class GuideStation(val item: LibraryItem, val external: PublicLiveChannel? = null)
private data class GuideShow(val id: String?, val title: String, val start: Instant, val end: Instant, val description: String)

private fun parseGuideShow(row: JSONObject): GuideShow? = runCatching {
    val start = Instant.parse(row.getString("StartDate"))
    val end = Instant.parse(row.getString("EndDate"))
    require(end > start)
    GuideShow(row.getString("Id"), row.getString("Name"), start, end, row.optString("Overview"))
}.getOrNull()

@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable private fun GuideLine(station: GuideStation, model: LibraryModel, favorite: Boolean, schedule: List<GuideShow>,
    start: Instant, now: Instant, entry: FocusRequester?, toggle: () -> Unit, select: (GuideShow?) -> Unit, later: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    var focused by remember { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth().height(68.dp)) {
        Row(Modifier.fillMaxWidth(.28f).fillMaxHeight()
            .then(if (entry == null) Modifier else Modifier.focusRequester(entry))
            .onFocusChanged { focused = it.isFocused }
            .padding(end = 5.dp).clip(RoundedCornerShape(12.dp))
            .background(colors.onSurface.copy(alpha = .055f)).periwinkleSelection(focused, false)
            .combinedClickable(onClick = { select(null) }, onLongClick = toggle)
            .padding(4.dp), verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
            if (station.external != null) PublicChannelArtwork(station.external, Modifier.size(32.dp))
            else ItemArtwork(station.item, model, Modifier.size(32.dp))
            Text((if (favorite) "★ " else "") + station.item.name, Modifier.padding(start = 7.dp),
                maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelMedium,
                color = if (focused) colors.onPrimary else colors.onSurface)
        }
        BoxWithConstraints(Modifier.weight(1f).fillMaxHeight()) {
            val width = maxWidth
            val elapsed = ((now.epochSecond - start.epochSecond) / 7200f).coerceIn(0f, 1f)
            val visible = schedule.filter { it.end > start && it.start < start.plusSeconds(7200) && it.end > it.start }.sortedBy { it.start }
            fun position(at: Instant) = ((at.epochSecond - start.epochSecond) / 7200f).coerceIn(0f, 1f)
            // Fill gaps explicitly, including an unscheduled start of the window.
            val cells = mutableListOf<Pair<GuideShow?, Pair<Float, Float>>>()
            var end = 0f
            for (show in visible) {
                val from = maxOf(end, position(show.start))
                val until = position(show.end)
                if (until <= from) continue
                if (from > end) cells += null to (end to from)
                cells += show to (from to until)
                end = until
            }
            if (end < 1f) cells += null to (end to 1f)
            cells.forEachIndexed { i, (program, interval) ->
                val (from, until) = interval
                var active by remember { mutableStateOf(false) }
                val label = program?.title ?: if (station.item.id.startsWith("public-live-rp-")) "Live radio" else "Watch " + station.item.name
                val local = ((elapsed - from) / (until - from).coerceAtLeast(.0001f)).coerceIn(0f, 1f)
                val span = width * (until - from)
                val short = span < 76.dp
                val shape = RoundedCornerShape(10.dp)
                Box(Modifier.offset(x = width * from).width(span).fillMaxHeight()
                    .padding(end = if (span > 10.dp) 3.dp else 0.dp)
                    .clip(shape).background(colors.onSurface.copy(alpha = if (program == null) .08f else .15f))
                    .semantics { contentDescription = label }
                    .onFocusChanged { active = it.isFocused }
                    .onPreviewKeyEvent {
                        if (i == cells.lastIndex && it.key == Key.DirectionRight && it.type == KeyEventType.KeyDown) {
                            later(); true
                        } else false
                    }.then(if (active) Modifier.periwinkleSelection(true, false).border(2.dp, colors.onPrimary, shape) else Modifier)
                    .combinedClickable(onClick = { select(program) }, onLongClick = toggle),
                    contentAlignment = androidx.compose.ui.Alignment.CenterStart) {
                    if (!active && local > 0f) {
                        Box(Modifier.fillMaxHeight().fillMaxWidth(local).periwinkleSelection(true, false))
                    }
                    // A short airing keeps its exact slot and full accessible title.
                    // Select it to read the full description, even if only the icon fits.
                    val caption = if (short) "…" else label
                    val placement = Modifier.fillMaxWidth().clearAndSetSemantics {}
                    @Composable fun title(modifier: Modifier, selected: Boolean) {
                        Text(caption, modifier.padding(horizontal = if (short) 2.dp else 9.dp),
                            textAlign = if (short) androidx.compose.ui.text.style.TextAlign.Center else androidx.compose.ui.text.style.TextAlign.Start,
                            overflow = TextOverflow.Ellipsis, maxLines = 2,
                            style = MaterialTheme.typography.bodyMedium,
                            color = if (selected) colors.onPrimary else colors.onSurface)
                    }
                    title(placement, active)
                    if (!active && local > 0f) title(placement.drawWithContent {
                        clipRect(right = size.width * local) { this@drawWithContent.drawContent() }
                    }, true)
                }
            }
        }
    }
}

@Composable internal fun PublicChannelResults(core: CoreClient, query: String, play: (PublicLivePlayback) -> Unit) {
    val context = LocalContext.current
    val access = rememberPublicLiveAccess()
    if (!access.enabled || query.isBlank()) return
    val owner = core.account
    fun current() = core.account == owner && PublicLivePreference.read(context) == access
    var results by remember(access, owner, query) { mutableStateOf(emptyList<PublicLiveChannel>()) }
    var notice by remember(access, owner, query) { mutableStateOf("") }
    LaunchedEffect(access, owner, query) {
        val builtIn = try {
            core.publicLiveChannels().filter { access.permits(it.id) &&
                (it.name.contains(query, true) || it.description.contains(query, true)) }
        } catch (cancelled: CancellationException) { throw cancelled }
        catch (_: Exception) { emptyList() }
        if (!current()) return@LaunchedEffect
        results = builtIn
        if (access.directoryEnabled && query.toByteArray().size <= 120) {
            try {
                val page = core.publicLiveDirectory(access, query, null, ::current)
                currentCoroutineContext().ensureActive()
                if (current() && page.items.isNotEmpty()) {
                    results = (builtIn + page.items.filter { access.permits(it.id) }).distinctBy { it.id }
                    notice = page.notice
                }
            } catch (cancelled: CancellationException) { throw cancelled }
            catch (_: Exception) { /* Keep any matching built-in channels. */ }
        }
    }
    if (results.isEmpty()) return
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("Free live channels", style = MaterialTheme.typography.titleLarge)
        LazyRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            items(results, key = { it.id }) { channel ->
                Card(onClick = { if (current() && access.permits(channel.id)) play(PublicLivePlayback(channel, access)) },
                    modifier = Modifier.width(200.dp)) {
                    Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        PublicChannelArtwork(channel, Modifier.size(84.dp, 56.dp))
                        Text("Watch " + channel.name, style = MaterialTheme.typography.titleMedium)
                        Text(channel.credit, style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
        }
        if (notice.isNotBlank()) Text(notice, style = MaterialTheme.typography.bodySmall)
    }
}
