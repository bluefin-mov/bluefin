package org.bluefin.android

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.Alignment
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.collect
import java.util.Locale

private fun openFreeLibraryLink(context: Context, url: String, failed: (String) -> Unit) {
    if (!freeLibraryHttps(url) && !externalSourceHttps(url)) { failed("This source link is unavailable."); return }
    if (runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }.isFailure)
        failed("No app on this device can open this link: $url")
}

@Composable internal fun FreeLibrariesHome(core: CoreClient, television: Boolean, title: String = "Home",
    kinds: Set<String>? = null, manage: () -> Unit, search: () -> Unit, connect: () -> Unit,
    play: (FreeLibraryPlayback) -> Unit) {
    LazyColumn(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(20.dp),
        contentPadding = PaddingValues(bottom = 24.dp)) {
        if (title == "Collections") item { Text(title, style = MaterialTheme.typography.headlineMedium) }
        item { FreeLibraryShelves(core, television, kinds, manage, play, spotlight = title == "Home") }
        item {
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                val actions: @Composable () -> Unit = {
                    OutlinedButton(onClick = search) { Text("Search all media", color = MaterialTheme.colorScheme.onSurface) }
                    OutlinedButton(onClick = connect) { Text("Connect a library", color = MaterialTheme.colorScheme.onSurface) }
                }
                if (maxWidth < 380.dp) Column(verticalArrangement = Arrangement.spacedBy(8.dp)) { actions() }
                else Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { actions() }
            }
        }
    }
}

// These first pages are included in Bluefin and need no network access.
private val bundledCatalogs = setOf("blender", "incompetech", "dvids", "ccmixter", "librivox", "loc", "gutenberg", "commons")

@Composable internal fun FreeLibraryShelves(core: CoreClient, television: Boolean, kinds: Set<String>? = null,
    manage: () -> Unit, play: (FreeLibraryPlayback) -> Unit, query: String = "", spotlight: Boolean = false, podcasts: Boolean = false, sectionPage: Boolean = false) {
    val context = LocalContext.current
    val access = rememberFreeLibraryAccess()
    val owner = core.account
    var shelves by remember(access, kinds, owner, query) { mutableStateOf<List<Pair<FreeLibrarySource, List<FreeLibraryItem>>>>(emptyList()) }
    var loading by remember(access, kinds, query) { mutableStateOf(access.masterEnabled) }
    var problem by remember(access, kinds, query) { mutableStateOf<String?>(null) }
    var retry by remember { mutableIntStateOf(0) }
    var selected by remember { mutableStateOf<FreeLibraryItem?>(null) }
    fun current() = core.account == owner && FreeLibraryPreferences.read(context) == access
    LaunchedEffect(access, kinds, retry, owner, query) {
        selected = selected?.takeIf(access::permits)
        loading = access.masterEnabled; problem = null
        if (!access.masterEnabled) return@LaunchedEffect
        try {
            val sources = core.freeLibrarySources(access, ::current)
                .filter { it.eligible && access.permits(it.id) &&
                    (kinds == null || (access.customSources[it.id]?.descriptor?.kind == "rss") == podcasts && it.mediaTypes.any(kinds::contains)) }
                .sortedBy { !it.id.startsWith("custom-") }
            val loaded = mutableMapOf<String, List<FreeLibraryItem>>()
            val unavailable = mutableListOf<String>()
            fun publish(source: FreeLibrarySource, entries: List<FreeLibraryItem>, searched: Boolean) {
                if (!current()) return
                val matches = entries.filter {
                    access.permits(it) && (kinds == null || it.kind in kinds) &&
                        (searched || it.title.contains(query, true) || it.creator.contains(query, true))
                }
                loaded[source.id] = (loaded[source.id].orEmpty() + matches).distinctBy { it.key }
                shelves = sources.mapNotNull { entry -> loaded[entry.id]?.let { entry to it } }
            }
            coroutineScope {
                for (source in sources) launch {
                    try {
                        val term = query.takeIf { it.isNotBlank() && source.supportsSearch && it.toByteArray().size <= 120 }
                        if (term != null && source.id in bundledCatalogs) {
                            val local = core.freeLibraryBrowse(source.id, access, current = ::current)
                            publish(source, local.items, searched = false)
                        }
                        val shelf = when (kinds?.singleOrNull()) {
                            "book" -> "books"
                            "audiobook" -> "audiobooks"
                            else -> null
                        }
                        val page = core.freeLibraryBrowse(source.id, access, query = term, archiveShelf = shelf, current = ::current)
                        publish(source, page.items, searched = term != null)
                    } catch (cancelled: CancellationException) { throw cancelled }
                    catch (_: Exception) { unavailable.add(source.title) }
                }
            }
            currentCoroutineContext().ensureActive()
            if (current() && unavailable.isNotEmpty()) {
                problem = if (query.isNotEmpty()) "Some sources didn’t respond."
                    else unavailable.joinToString(prefix = "Could not refresh: ", postfix = ".")
            }
        } catch (cancelled: CancellationException) { throw cancelled }
        catch (error: Exception) { if (current()) problem = error.message ?: "Free libraries could not load." }
        finally { if (current()) loading = false }
    }
    if (query.isNotEmpty() && (!access.masterEnabled || (!loading && shelves.none { it.second.isNotEmpty() } && problem == null))) return
    Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
        val available = shelves.filter { access.permits(it.first.id) && it.second.isNotEmpty() }
        val feature = if (spotlight) available.asSequence().flatMap { it.second.asSequence() }
            .firstOrNull { it.playsVideoOnSelection && it.artwork != null } else null
        if (feature != null) key(feature.key) {
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                FeaturedFilm(feature, television || maxWidth > 480.dp, play = {
                    if (current() && access.permits(feature)) play(FreeLibraryPlayback(feature, access))
                }, details = { selected = feature })
            }
        }
        if (query.isNotEmpty()) Text("Free libraries", style = MaterialTheme.typography.titleLarge)
        if (!access.masterEnabled) Text("Free libraries are turned off.")
        if (loading) LinearProgressIndicator(Modifier.fillMaxWidth())
        available.forEach { (source, items) ->
            val entries = if (feature != null) items.filterNot { it.key == feature.key } else items
            if (entries.isNotEmpty()) key(source.id) {
                Text(source.title, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
                LazyRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    items(entries, key = { it.key }) { item ->
                        val width = if (television) 206.dp else 154.dp
                        FreeLibraryCard(item, access, ::current, play, details = { selected = item },
                            modifier = Modifier.width(width)) {
                            FreeLibraryTileContent(item)
                        }
                    }
                }
            }
        }
        if (!sectionPage && ((query.isEmpty() && available.isNotEmpty()) || !access.masterEnabled || problem != null)) {
            TextButton(onClick = manage) { Text("Manage sources", color = MaterialTheme.colorScheme.onSurface) }
        }
        problem?.let { message ->
            Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                Text(message, Modifier.weight(1f), style = MaterialTheme.typography.bodySmall)
                TextButton(onClick = { retry++ }) { Text("Retry", color = MaterialTheme.colorScheme.onSurface) }
            }
        }
        if (query.isEmpty() && !loading && access.masterEnabled && problem == null &&
            shelves.none { it.second.isNotEmpty() }) {
            val shows = kinds?.contains("episode") == true
            Row(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.onSurface.copy(alpha = .08f),
                RoundedCornerShape(18.dp)).padding(if (television) 32.dp else 18.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(32.dp)) {
                if (television) Icon(painterResource(destinationIcon(if (shows) "TV Shows" else "Movies")),
                    null, Modifier.size(80.dp), tint = MaterialTheme.colorScheme.primary)
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(if (shows) "Find your favorite shows" else "Build your library",
                        style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.Bold)
                    Text(if (shows) "Add a feed with episodes or connect an existing library. Your shows will appear here."
                        else "Choose the sources you want to browse on this device.")
                    Button(onClick = manage) { Text("Add a source") }
                }
            }
        }
    }
    selected?.takeIf(access::permits)?.let { item ->
        FreeLibraryItemDialog(core, item, access, television, play) { selected = null }
    }
}

@Composable private fun FreeLibraryCard(item: FreeLibraryItem, access: FreeLibraryAccess, current: () -> Boolean,
    play: (FreeLibraryPlayback) -> Unit, details: () -> Unit, modifier: Modifier, browse: () -> Unit = details,
    content: @Composable ColumnScope.() -> Unit) {
    val immediate = item.playsVideoOnSelection ||
        (item.kind == "audio" && !item.hasChildren && "play" in item.permittedActions)
    var focused by remember(item.key) { mutableStateOf(false) }
    val shape = RoundedCornerShape(14.dp)
    val colors = MaterialTheme.colorScheme
    Card(shape = shape, colors = CardDefaults.cardColors(containerColor = colors.onSurface.copy(alpha = if (focused) .18f else .055f),
        contentColor = colors.onSurface), modifier = modifier.clip(shape)
        .border(if (focused) 3.dp else 0.dp, if (focused) colors.onSurface else Color.Transparent, shape)
        .onFocusChanged { focused = it.isFocused }.combinedClickable(
        onLongClickLabel = "Details",
        onLongClick = if (immediate) details else null,
        onClickLabel = if (immediate) "Play in Bluefin" else if (item.hasChildren) "Browse" else "Details",
        onClick = {
            if (current() && access.permits(item)) {
                if (immediate) play(FreeLibraryPlayback(item, access)) else browse()
            }
        }
    ), content = content)
}

@Composable private fun FeaturedFilm(item: FreeLibraryItem, wide: Boolean, play: () -> Unit, details: () -> Unit) {
    val subtitle = listOfNotNull(item.creator.takeIf(String::isNotBlank),
        item.durationSeconds?.takeIf { it >= 60 }?.let { "${(it / 60).toInt()} min" }).joinToString("  ·  ")
    HomeFeature(item.title, subtitle, wide, false, play, details) { FreeLibraryArtworkView(item, it) }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable internal fun HomeFeature(title: String, subtitle: String, wide: Boolean, resume: Boolean,
    play: () -> Unit, details: () -> Unit, artwork: @Composable (Modifier) -> Unit) {
    val ink = MaterialTheme.colorScheme.surface
    val copy: @Composable (Modifier) -> Unit = { modifier ->
        Column(modifier, verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(title, color = MaterialTheme.colorScheme.onSurface, fontWeight = FontWeight.ExtraBold,
                style = if (wide) MaterialTheme.typography.displaySmall else MaterialTheme.typography.headlineMedium,
                maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (subtitle.isNotEmpty()) Text(subtitle, color = MaterialTheme.colorScheme.onSurface.copy(alpha = .86f),
                maxLines = 2, overflow = TextOverflow.Ellipsis)
            val actions: @Composable () -> Unit = {
                Button(onClick = play) { Text(if (resume) "▶  Resume" else "▶  Play", fontWeight = FontWeight.Bold) }
                FilledTonalButton(onClick = details, colors = ButtonDefaults.filledTonalButtonColors(
                    containerColor = MaterialTheme.colorScheme.onSurface.copy(alpha = .12f),
                    contentColor = MaterialTheme.colorScheme.onSurface)) { Text("ⓘ  Details") }
            }
            if (wide) Column(verticalArrangement = Arrangement.spacedBy(6.dp)) { actions() }
            else FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) { actions() }
        }
    }
    if (wide) {
        Box(Modifier.fillMaxWidth().heightIn(min = 222.dp).background(ink)) {
            Box(Modifier.matchParentSize(), contentAlignment = Alignment.CenterEnd) {
                artwork(Modifier.fillMaxWidth(.58f).fillMaxHeight())
                Box(Modifier.fillMaxSize().background(Brush.horizontalGradient(
                    0f to ink, .42f to ink, .71f to ink.copy(alpha = 0f))))
            }
            copy(Modifier.align(Alignment.CenterStart).fillMaxWidth(.46f).padding(10.dp))
        }
    } else {
        Column(Modifier.fillMaxWidth()) {
            Box(Modifier.fillMaxWidth().aspectRatio(16f / 9f).clip(RoundedCornerShape(14.dp))) {
                artwork(Modifier.fillMaxSize())
                Box(Modifier.fillMaxSize().background(Brush.verticalGradient(
                    .60f to ink.copy(alpha = 0f), 1f to ink)))
            }
            copy(Modifier.fillMaxWidth().padding(horizontal = 4.dp))
        }
    }
}

/** Give offline and artwork-free sources a stable cover without fetching a third-party image. */
@Composable internal fun LibraryArtworkFallback(item: FreeLibraryItem, modifier: Modifier) {
    val seed = item.key.hashCode() and Int.MAX_VALUE
    val gradient = Brush.linearGradient(listOf(Color(0xFF8088A5).copy(alpha = .72f + (seed % 27).toFloat() / 100f),
        Color(0xFF071828)))
    Box(modifier.clipToBounds().background(gradient), contentAlignment = Alignment.Center) {
        androidx.compose.foundation.Canvas(Modifier.matchParentSize()) {
            val center = androidx.compose.ui.geometry.Offset(size.width * (.25f + seed % 5 * .125f), size.height * .74f)
            repeat(9) { ring ->
                drawCircle(Color(0xFFA2ACB0).copy(alpha = .11f), size.width * (.09f + ring * .09f), center,
                    style = androidx.compose.ui.graphics.drawscope.Stroke(width = size.width * .022f))
            }
        }
        Column(Modifier.align(Alignment.BottomStart).fillMaxWidth()
            .background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = .55f)))).padding(14.dp)) {
            Text(item.title, style = MaterialTheme.typography.titleMedium, fontWeight = androidx.compose.ui.text.font.FontWeight.Bold,
                color = Color(0xFFA2ACB0), maxLines = 3, overflow = TextOverflow.Ellipsis)
            if (item.creator.isNotBlank()) Text(item.creator, style = MaterialTheme.typography.labelSmall, color = Color(0xFFA2ACB0),
                maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable private fun FreeLibraryTileContent(item: FreeLibraryItem) {
    val music = item.kind in setOf("audio", "musicVideo", "audiobook")
    val size = Modifier.fillMaxWidth().aspectRatio(if (music) 1.2f else 16f / 9f)
    FreeLibraryArtworkView(item, size)
    Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Text(item.title, style = MaterialTheme.typography.titleMedium, minLines = if (music) 1 else 2, maxLines = if (music) 1 else 2,
            overflow = TextOverflow.Ellipsis)
        Text(item.creator.ifBlank { item.licenseName }, style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurface.copy(alpha = .78f), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}


@Composable internal fun FreeLibraryManager(core: CoreClient, television: Boolean,
    connect: () -> Unit, onDevice: () -> Unit, play: (FreeLibraryPlayback) -> Unit, section: String? = null, done: () -> Unit) {
    val context = LocalContext.current
    val access = rememberFreeLibraryAccess()
    var sources by remember(access.country) { mutableStateOf<List<FreeLibrarySource>>(emptyList()) }
    var problem by remember { mutableStateOf<String?>(null) }
    var retry by remember { mutableIntStateOf(0) }
    var selectedSource by remember { mutableStateOf<FreeLibrarySource?>(null) }
    var chooseCountry by remember { mutableStateOf(false) }
    var addSource by remember { mutableStateOf(false) }
    var youtube by remember { mutableStateOf<Pair<String, String?>?>(null) }
    LaunchedEffect(access, retry) {
        selectedSource = selectedSource?.takeIf { access.permits(it.id) }
        try {
            sources = core.freeLibrarySources(access) { FreeLibraryPreferences.read(context) == access }
            problem = null
        } catch (cancelled: CancellationException) { throw cancelled }
        catch (error: Exception) { problem = error.message ?: "Sources could not load." }
    }
    youtube?.let { request ->
        YouTubeSourceScreen(core, request.first, request.second, done = { youtube = null })
        return
    }
    val source = selectedSource?.takeIf { access.permits(it.id) }
    if (source != null) {
        FreeLibraryBrowser(core, source, access, television, play = play, done = { selectedSource = null })
        return
    }
    BackHandler(onBack = done)
    var mediaQuery by remember(section) { mutableStateOf("") }
    LazyColumn(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(16.dp),
        contentPadding = PaddingValues(bottom = 24.dp)) {
        if (section != null && section != "YouTube") {
            item {
                OutlinedTextField(value = mediaQuery, onValueChange = { mediaQuery = it.take(160) },
                    singleLine = true, label = { Text("Search $section") }, modifier = Modifier.fillMaxWidth())
            }
            item {
                val types = when (section) {
                    "Audiobooks" -> setOf("audiobook")
                    "Books" -> setOf("book")
                    else -> setOf("audio", "episode")
                }
                FreeLibraryShelves(core, television, types, manage = {}, play = play,
                    query = mediaQuery.trim(), podcasts = section == "Podcasts", sectionPage = true)
            }
        }
        item {
            if (section == null) Text("Libraries & sources", style = MaterialTheme.typography.headlineMedium)
            if (section != null) {
                Button(onClick = { addSource = true }) { Text(when (section) {
                    "Podcasts" -> "Add RSS feed"
                    "YouTube" -> "Add channel or playlist"
                    "Books" -> "Add OPDS catalog"
                    else -> "Add audiobook catalog"
                }) }
                if (section == "YouTube") {
                    OutlinedButton(onClick = { youtube = "" to null }) { Text("Browse or play YouTube") }
                    TextButton(onClick = { openFreeLibraryLink(context, "https://www.youtube.com/feed/subscriptions") { problem = it } }) {
                        Text("Subscriptions and Premium in YouTube")
                    }
                }
                if (section == "Books" || section == "Audiobooks") {
                    for ((title, url) in listOf("Libby" to "https://libbyapp.com/", "hoopla" to "https://www.hoopladigital.com/")) {
                        TextButton(onClick = { openFreeLibraryLink(context, url) { problem = it } }) { Text(title) }
                    }
                }
            }
            TextButton(onClick = done) { Text("Done") }
            Text("A small catalog is ready immediately. More titles load as you browse. Media streams only when you choose it.")
        }
        item {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text("Free libraries", style = MaterialTheme.typography.titleLarge)
                Switch(checked = access.masterEnabled, onCheckedChange = { FreeLibraryPreferences.master(context, it) },
                    modifier = Modifier.semantics { contentDescription = "Show free libraries" })
            }
            TextButton(onClick = { chooseCountry = true }) {
                Text("Content country: " + if (access.country == "unselected") "Choose a country"
                    else Locale.Builder().setRegion(access.country).build().getDisplayCountry())
            }
        }
        FreeLibraryPreferences.storageError?.let { message -> item { Text(message, color = MaterialTheme.colorScheme.error) } }
        item {
            OutlinedButton(onClick = { FreeLibraryPreferences.removeSamplePack(context) }) { Text("Remove preloaded sample pack") }
            if (access.removedItems.isNotEmpty()) TextButton(onClick = { FreeLibraryPreferences.restore(context) }) {
                Text("Restore removed free titles")
            }
        }
        problem?.let { message -> item { Text(message); Button(onClick = { retry++ }) { Text("Try again") } } }
        items(sources.filter { entry ->
            val kind = access.customSources[entry.id]?.descriptor?.kind
            when (section) {
                "Podcasts" -> kind == "rss"
                "YouTube" -> kind == "youtube"
                "Books" -> kind != "rss" && "book" in entry.mediaTypes
                "Audiobooks" -> kind != "rss" && "audiobook" in entry.mediaTypes
                else -> true
            }
        }, key = { it.id }) { sourceRow ->
            Card(Modifier.fillMaxWidth()) {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                        Text(sourceRow.title, style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
                        Switch(checked = access.enabled(sourceRow.id),
                            onCheckedChange = { FreeLibraryPreferences.source(context, sourceRow.id, it) })
                    }
                    Text(sourceRow.description)
                    Text(sourceRow.mediaTypes.joinToString(" · ") + " · No account required",
                        style = MaterialTheme.typography.bodySmall)
                    Text(if (isExternalSourceId(sourceRow.id)) "Available actions follow each item's publisher permissions."
                        else if ("read" in sourceRow.permittedActions) "Complete reviewed books can be read in Bluefin."
                        else if ("play" in sourceRow.permittedActions) "Playback is available for eligible items."
                        else "Listen or download on the provider's original page.", style = MaterialTheme.typography.bodySmall)
                    if (!sourceRow.eligible) Text(sourceRow.eligibilityReason ?: "Unavailable in the selected country.")
                    val custom = access.customSources[sourceRow.id]
                    if (custom != null && custom.descriptor.kind == "youtube") {
                        Button(onClick = { youtube = custom.descriptor.url to sourceRow.id },
                            enabled = access.permits(sourceRow.id)) { Text("Review YouTube source") }
                        TextButton(onClick = { openFreeLibraryLink(context, custom.descriptor.url) { problem = it } },
                            enabled = access.permits(sourceRow.id)) { Text("Open original YouTube page") }
                    } else if (custom != null && custom.descriptor.kind == "website" &&
                        sourceRow.permittedActions == setOf("openSource")) {
                        OutlinedButton(onClick = { openFreeLibraryLink(context, custom.descriptor.url) { problem = it } },
                            enabled = access.permits(sourceRow.id)) { Text("Open original service") }
                    } else {
                        Button(onClick = { selectedSource = sourceRow },
                            enabled = sourceRow.eligible && access.permits(sourceRow.id)) { Text("Browse " + sourceRow.title) }
                    }
                    if (custom != null) TextButton(onClick = { FreeLibraryPreferences.removeExternal(context, sourceRow.id) }) {
                        Text("Remove source")
                    }
                }
            }
        }
        if (section == null) item {
            Button(onClick = { addSource = true }) { Text("Add source") }
            OutlinedButton(onClick = { youtube = "" to null }, enabled = access.masterEnabled) { Text("Browse or play YouTube") }
            Text("Add podcast RSS, OPDS books, PeerTube, M3U channels, public catalogs or YouTube sources. YouTube channels and playlists browse public videos in provider order; playback uses the official player after a fresh eligibility check.",
                style = MaterialTheme.typography.bodySmall)
        }
        if (section == null) item {
            Text("Connected libraries", style = MaterialTheme.typography.titleLarge)
            OutlinedButton(onClick = connect) { Text("Connect or manage a library") }
            Text("Connect your own library for your movies, shows, music, and channels.",
                style = MaterialTheme.typography.bodySmall)
        }
        if (section == null) item {
            Text("Music services", style = MaterialTheme.typography.titleLarge)
            MusicServicesHandoff(core.account, television)
        }
        if (section == null) item {
            Text("On this device", style = MaterialTheme.typography.titleLarge)
            OutlinedButton(onClick = onDevice) { Text("Open audio or video file") }
            Text("Choose one file with the system picker. Playback stays in this foreground screen.",
                style = MaterialTheme.typography.bodySmall)
        }
    }
    if (addSource) AddExternalSource(core, context, access, mediaSections[section] ?: "rss") { addSource = false }
    if (chooseCountry) {
        Dialog(onDismissRequest = { chooseCountry = false }) {
            Surface(shape = MaterialTheme.shapes.large) {
                val choices = remember { Locale.getISOCountries().sortedBy { Locale.Builder().setRegion(it).build().getDisplayCountry() } }
                LazyColumn(Modifier.fillMaxWidth().heightIn(max = 560.dp).padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    item {
                        Text("Content country", style = MaterialTheme.typography.titleLarge)
                        Text("Public-domain collections require an explicit country choice.")
                        val suggestion = Locale.getDefault().country.takeIf { it in Locale.getISOCountries() }
                        suggestion?.let { code ->
                            TextButton(onClick = { FreeLibraryPreferences.country(context, code); chooseCountry = false }) {
                                Text("Use " + Locale.Builder().setRegion(code).build().getDisplayCountry())
                            }
                        }
                        TextButton(onClick = { FreeLibraryPreferences.country(context, "unselected"); chooseCountry = false }) {
                            Text("Leave country unselected")
                        }
                    }
                    items(choices, key = { it }) { code ->
                        TextButton(onClick = { FreeLibraryPreferences.country(context, code); chooseCountry = false }) {
                            Text(Locale.Builder().setRegion(code).build().getDisplayCountry() + " · " + code)
                        }
                    }
                }
            }
        }
    }
}

@Composable private fun FreeLibraryBrowser(core: CoreClient, source: FreeLibrarySource, access: FreeLibraryAccess,
    television: Boolean, initialBook: FreeLibraryItem? = null, play: (FreeLibraryPlayback) -> Unit, done: () -> Unit) {
    val context = LocalContext.current
    var book by remember(source.id, initialBook?.id) { mutableStateOf(initialBook?.takeUnless { isExternalSourceId(it.sourceId) }) }
    var catalogs by remember(source.id) { mutableStateOf(listOf((initialBook?.takeIf { isExternalSourceId(it.sourceId) }?.catalogCursor) to (initialBook?.title ?: source.title))) }
    val baseCursor = catalogs.last().first
    var draft by remember(source.id) { mutableStateOf("") }
    var query by remember(source.id) { mutableStateOf<String?>(null) }
    var refresh by remember { mutableIntStateOf(0) }
    val owner = core.account
    val window = remember(source.id, book?.id, query, access, baseCursor, refresh, owner) { FreeLibraryWindow(source.id, baseCursor) }
    var point by remember(window) { mutableStateOf(window.known.first()) }
    var retryPoint by remember(window) { mutableStateOf(window.known.first()) }
    var pageRevision by remember(window) { mutableIntStateOf(0) }
    val rows = remember(window, pageRevision) { window.items }
    var loading by remember(window) { mutableStateOf(false) }
    var problem by remember(window) { mutableStateOf<String?>(null) }
    var retry by remember { mutableIntStateOf(0) }
    var selected by remember { mutableStateOf<FreeLibraryItem?>(null) }
    val listState = rememberLazyListState()
    fun current() = core.account == owner && FreeLibraryPreferences.read(context) == access && access.permits(source.id)
    fun back() { if (catalogs.size > 1) catalogs = catalogs.dropLast(1)
        else if (book != null && initialBook == null) book = null else done() }
    BackHandler(onBack = ::back)
    LaunchedEffect(window, point, retry) {
        loading = true; problem = null
        try {
            loadFreeLibraryPages(window, point, ::current,
                fetch = { cursor -> core.freeLibraryBrowse(source.id, access, cursor,
                    if (book == null) query else null, book?.id, current = ::current) },
                publish = { pageRevision++ }, retryPoint = { retryPoint = it })
        } catch (cancelled: CancellationException) { throw cancelled }
        catch (error: Exception) { if (current()) problem = error.message ?: "This library could not load." }
        finally { if (current()) loading = false }
    }
    LaunchedEffect(listState, window) {
        var previousIndex = 0; var previousOffset = 0
        snapshotFlow { Triple(listState.firstVisibleItemIndex, listState.firstVisibleItemScrollOffset, listState.isScrollInProgress) }
            .collect { (index, offset, scrolling) ->
                val backward = index < previousIndex || index == previousIndex && offset < previousOffset
                previousIndex = index; previousOffset = offset
                if (scrolling && backward && index <= 2 && !loading && problem == null && current())
                    window.earlier?.let { point = it }
            }
    }
    LazyColumn(Modifier.fillMaxSize(), state = listState, verticalArrangement = Arrangement.spacedBy(12.dp),
        contentPadding = PaddingValues(bottom = 24.dp)) {
        item {
            TextButton(onClick = ::back) { Text(if (book != null && initialBook == null) "Back to catalog" else "Back to sources") }
            Text(book?.title ?: catalogs.last().second, style = MaterialTheme.typography.headlineMedium)
            book?.let { selectedBook ->
                Text(selectedBook.attribution, style = MaterialTheme.typography.bodySmall)
                if (selectedBook.kind == "audiobook") Button(onClick = {
                    if (current() && access.permits(selectedBook)) play(FreeLibraryPlayback(selectedBook, access))
                }) { Text("Listen to all chapters") }
                TextButton(onClick = { FreeLibraryPreferences.remove(context, selectedBook); back() }) {
                    Text("Remove from free libraries")
                }
            }
            if (book == null && source.supportsSearch) {
                val submit = { query = draft.trim().takeIf(String::isNotBlank); refresh += 1 }
                TextEntry(draft, { draft = it.take(120) }, "Search " + source.title, television, Modifier.fillMaxWidth(),
                    imeAction = ImeAction.Search, submit = submit)
                Button(onClick = submit) { Text("Search") }
            }
        }
        window.earlier?.let { earlier -> item(key = "earlier") {
            TextButton(onClick = { if (!loading && current()) { point = earlier; retry++ } }, enabled = !loading) { Text("Earlier titles") }
        } }
        items(rows.filter(access::permits), key = { it.key }) { item ->
            FreeLibraryCard(item, access, ::current, play, details = { selected = item }, modifier = Modifier.fillMaxWidth(), browse = {
                if (item.hasChildren && isExternalSourceId(item.sourceId)) {
                    item.catalogCursor?.let { catalogs = catalogs + (it to item.title); query = null; draft = "" }
                } else if (item.hasChildren) book = item else selected = item
            }) {
                Row(Modifier.padding(12.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    item.displayArtwork()?.let { FreeLibraryArtworkView(item, Modifier.size(72.dp)) }
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(item.title, style = MaterialTheme.typography.titleMedium)
                        Text(item.creator, style = MaterialTheme.typography.bodySmall)
                        Text(if (item.hasChildren) { if (isExternalSourceId(item.sourceId)) "Browse catalog" else if (item.kind == "audiobook") "Browse all chapters" else "Browse all files" } else item.licenseName, style = MaterialTheme.typography.labelSmall)
                    }
                }
            }
        }
        if (loading) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
        problem?.let { message -> item {
            Text(message)
            Button(onClick = { point = retryPoint; retry++ }) { Text("Try again") }
            TextButton(onClick = { refresh++ }) { Text("Refresh source") }
        } }
        if (!loading && problem == null && rows.isEmpty()) item { Text("No matching titles were returned.") }
        window.next?.let { following ->
            item(key = "next-${following.index}") {
                Spacer(Modifier.height(1.dp))
                if (!loading && problem == null) LaunchedEffect(following) { if (current()) point = following }
            }
        }
    }
    selected?.takeIf(access::permits)?.let { item ->
        FreeLibraryItemDialog(core, item, access, television, play) { selected = null }
    }
}

@Composable private fun FreeLibraryItemDialog(core: CoreClient, item: FreeLibraryItem, access: FreeLibraryAccess,
    television: Boolean, play: (FreeLibraryPlayback) -> Unit, done: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var problem by remember(item.key) { mutableStateOf<String?>(null) }
    var busy by remember(item.key) { mutableStateOf(false) }
    var reading by remember(item.key) { mutableStateOf(false) }
    var source by remember(item.sourceId, access) { mutableStateOf<FreeLibrarySource?>(null) }
    LaunchedEffect(item.key, access) {
        if (item.hasChildren) {
            try { source = core.freeLibrarySources(access) { FreeLibraryPreferences.read(context) == access }
                .firstOrNull { it.id == item.sourceId } }
            catch (cancelled: CancellationException) { throw cancelled }
            catch (error: Exception) { problem = error.message ?: "The work’s files could not load." }
        }
    }
    Dialog(onDismissRequest = done, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
            Column(Modifier.fillMaxSize().padding(if (television) 28.dp else 16.dp)) {
                if (item.hasChildren && source != null) {
                    FreeLibraryBrowser(core, source!!, access, television, item, play, done)
                } else {
                    LazyColumn(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        item {
                            TextButton(onClick = done) { Text("Done") }
                            Text(item.title, style = MaterialTheme.typography.headlineMedium)
                            item.displayArtwork()?.let { FreeLibraryArtworkView(item, Modifier.fillMaxWidth().height(220.dp)) }
                            Text(item.creator, style = MaterialTheme.typography.titleMedium)
                            Text(item.description)
                            Text(item.attribution, style = MaterialTheme.typography.bodySmall)
                            Text(item.licenseName)
                            item.artwork?.let { Text("Artwork: " + it.attribution, style = MaterialTheme.typography.bodySmall) }
                            if (item.allowedCountries.isNotEmpty())
                                Text("Available in: " + item.allowedCountries.joinToString(), style = MaterialTheme.typography.bodySmall)
                        }
                        if ("play" in item.permittedActions && !item.hasChildren) item {
                            Button(onClick = {
                                if (FreeLibraryPreferences.read(context) == access && access.permits(item))
                                    play(FreeLibraryPlayback(item, access))
                            }, enabled = !busy) { Text("Play") }
                        }
                        if (!item.hasChildren && ("read" in item.permittedActions && item.kind == "book" ||
                            item.kind == "image" && "download" in item.permittedActions)) item {
                            Button(onClick = { reading = true }, enabled = !busy) {
                                Text(if (item.kind == "image") "View image" else "Read in Bluefin")
                            }
                        }
                        if ("download" in item.permittedActions && !item.hasChildren) item {
                            OutlinedButton(onClick = {
                                scope.launch {
                                    busy = true; problem = null
                                    try {
                                        val plan = core.freeLibraryPlan(item, access, "download") { FreeLibraryPreferences.read(context) == access }
                                        currentCoroutineContext().ensureActive()
                                        openFreeLibraryLink(context, plan.streamUrl) { problem = it }
                                    } catch (cancelled: CancellationException) { throw cancelled }
                                    catch (error: Exception) { problem = error.message ?: "The download link is unavailable." }
                                    finally { busy = false }
                                }
                            }, enabled = !busy) { Text("Open download") }
                            Text("Your browser or another installed app handles this explicit download.", style = MaterialTheme.typography.bodySmall)
                        }
                        item {
                            if ("openSource" in item.permittedActions)
                                TextButton(onClick = { openFreeLibraryLink(context, item.sourceUrl) { problem = it } }) { Text("Original source") }
                            TextButton(onClick = { openFreeLibraryLink(context, item.licenseUrl) { problem = it } }) { Text("License and credits") }
                            OutlinedButton(onClick = {
                                FreeLibraryPreferences.remove(context, item); done()
                            }) { Text("Remove from free libraries") }
                            if (item.hasChildren && source == null && problem == null) LinearProgressIndicator(Modifier.fillMaxWidth())
                            problem?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                        }
                    }
                }
            }
        }
    }
    if (reading) FreeLibraryBookReader(core, item, access) { reading = false }
}
