package org.bluefin.android

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.graphics.Brush
import androidx.compose.foundation.clickable
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.Alignment
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.key.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.window.Dialog

internal val mediaSections = mapOf("Podcasts" to "rss", "Audiobooks" to "catalog", "Books" to "opds", "YouTube" to "youtube")
internal val destinations = listOf("Home", "TV Shows", "Movies", "Music", "Sports", "Live TV") + mediaSections.keys
internal fun navigationOrder(raw: String?) =
    (raw.orEmpty().split('|').filter { it in destinations } + destinations).distinct()
internal fun moveDestination(order: List<String>, name: String, index: Int): List<String> {
    if (name !in order || index !in order.indices) return order
    return order.toMutableList().apply { remove(name); add(index, name) }
}

internal fun destinationIcon(name: String): Int = when (name) {
    "Home" -> R.drawable.bluefin_nav_home
    "Sports" -> R.drawable.bluefin_nav_sports
    "TV Shows" -> R.drawable.bluefin_nav_shows
    "Movies" -> R.drawable.bluefin_nav_movies
    "Live TV" -> R.drawable.bluefin_nav_live
    "More" -> R.drawable.bluefin_more
    "Podcasts" -> R.drawable.bluefin_nav_podcasts
    "Audiobooks" -> R.drawable.bluefin_nav_audiobooks
    "Books" -> R.drawable.bluefin_nav_books
    "YouTube" -> R.drawable.bluefin_nav_video
    else -> R.drawable.bluefin_nav_music
}

@Composable private fun LandscapeDestinations(pins: List<String>, selected: String, onSection: (String) -> Unit,
    onLogo: () -> Unit, modifier: Modifier) {
    val colors = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(28.dp)
    val lens = Brush.linearGradient(listOf(
        colors.onSurface.copy(alpha = .13f), colors.onSurface.copy(alpha = .045f),
        colors.primary.copy(alpha = .09f)
    ))
    Column(modifier.fillMaxHeight().padding(horizontal = 9.dp, vertical = 14.dp)
        .clip(shape).background(lens).border(1.dp, colors.onSurface.copy(alpha = .22f), shape)
        .padding(vertical = 8.dp).verticalScroll(rememberScrollState()).focusGroup().padding(7.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            DeviceLinkLogo(onLogo, Modifier.size(44.dp))
            Text("bluefin", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
        }
        (pins + "More").forEach { name ->
            val active = selected == name || (name == "More" && selected in destinations && selected !in pins)
            var focused by remember { mutableStateOf(false) }
            val foreground = if (focused || active) colors.onPrimary else colors.onSurface
            Row(Modifier.fillMaxWidth().clip(CircleShape)
                .periwinkleSelection(focused || active)
                .onFocusChanged { focused = it.isFocused }.semantics { this.selected = active }
                .clickable(role = Role.Tab) { onSection(name) }
                .heightIn(min = 48.dp).padding(horizontal = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon(painterResource(destinationIcon(name)), null, Modifier.size(22.dp), tint = foreground)
                Text(if (name == "More") "More…" else name, color = foreground,
                    style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold)
            }
        }
    }
}

/** Keep the same destinations within reach when a window changes orientation. */
@Composable internal fun NativeNavigationScaffold(
    television: Boolean,
    selected: String,
    connected: Boolean,
    onSection: (String) -> Unit,
    onConnect: () -> Unit,
    onLogo: () -> Unit = onConnect,
    onUtility: (String) -> Unit,
    bottom: @Composable () -> Unit = {},
    content: @Composable () -> Unit
) {
    val context = LocalContext.current
    val prefs = remember(context) { context.getSharedPreferences("navigation", 0) }
    var order by remember { mutableStateOf(navigationOrder(prefs.getString("bluefin.tabOrder", null))) }
    val compactDestinations = order.take(4)
    var editing by remember { mutableStateOf(false) }
    var more by remember { mutableStateOf(false) }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val expanded = television || maxWidth > maxHeight
        val railWidth = (maxWidth * .21f).coerceIn(180.dp, 242.dp)
        val fullBrand = !expanded && maxWidth >= 438.dp
        Row(Modifier.fillMaxSize()) {
            if (expanded) {
                LandscapeDestinations(compactDestinations, selected, { if (it == "More") more = true else onSection(it) }, onLogo, Modifier.width(railWidth))
            }
            Column(Modifier.weight(1f).fillMaxHeight()) {
                Box(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), contentAlignment = Alignment.Center) {
                    if (expanded && selected == "Home") Text("Home", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold)
                    if (!expanded) Row(Modifier.align(Alignment.CenterStart), verticalAlignment = Alignment.CenterVertically) {
                        DeviceLinkLogo(onLogo, Modifier.size(48.dp))
                        if (fullBrand) Text("bluefin", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
                    }
                    Row(Modifier.align(Alignment.CenterEnd).clip(CircleShape)
                        .background(MaterialTheme.colorScheme.onSurface.copy(alpha = .1f)), verticalAlignment = Alignment.CenterVertically) {
                        if (expanded || !connected) TextButton(onClick = onConnect) { Text("Connect", color = MaterialTheme.colorScheme.onSurface) }
                        IconButton(onClick = { onUtility("Search") }) {
                            Icon(painterResource(R.drawable.bluefin_nav_search), contentDescription = "Search")
                        }
                        IconButton(onClick = { more = true }) {
                            Icon(painterResource(R.drawable.bluefin_more), contentDescription = "More")
                        }
                    }
                }
                Box(Modifier.weight(1f).fillMaxWidth()) { content() }
                bottom()
                if (!expanded) {
                    val colors = MaterialTheme.colorScheme
                    Row(Modifier.navigationBarsPadding().padding(horizontal = 12.dp, vertical = 8.dp)
                        .fillMaxWidth().clip(CircleShape).background(colors.onSurface.copy(alpha = .08f))
                        .semantics { contentDescription = "Portrait phone navigation" }.padding(5.dp)) {
                        (compactDestinations + "More").forEach { name ->
                            val active = name == selected || (name == "More" && selected !in compactDestinations)
                            val fg = if (active) colors.onPrimary else colors.onSurface
                            Column(Modifier.weight(1f).clip(CircleShape)
                                .periwinkleSelection(active)
                                .semantics { this.selected = active }
                                .clickable(role = Role.Tab) { if (name == "More") more = true else onSection(name) }
                                .heightIn(min = 52.dp).padding(vertical = 4.dp),
                                horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
                                Icon(painterResource(destinationIcon(name)), null, Modifier.size(22.dp), tint = fg)
                                Text(name, color = fg, style = MaterialTheme.typography.labelSmall,
                                    textAlign = androidx.compose.ui.text.style.TextAlign.Center, maxLines = 2)
                            }
                        }
                    }
                }
            }
        }
    }
    if (editing) {
        NavigationEditor(order, television, { editing = false }) {
            order = it
            prefs.edit().putString("bluefin.tabOrder", it.joinToString("|")).apply()
            editing = false
        }
    } else if (more) {
        val gpui = if (context.resources.getBoolean(R.bool.bluefin_gpui_bundled)) listOf("Bluefin GPUI") else emptyList()
        val options = listOf("Edit navigation", "Settings", "Remote") + gpui + order.drop(4) +
            listOf("Search", "Libraries & sources", "Collections", "Queue", "Downloads", "Bluefin Connect")
        Dialog(onDismissRequest = { more = false }) {
            Surface(shape = MaterialTheme.shapes.extraLarge) {
                Column(Modifier.padding(18.dp).verticalScroll(rememberScrollState())) {
                    Text("More", style = MaterialTheme.typography.headlineSmall)
                    options.chunked(2).forEach { pair ->
                        Row(Modifier.fillMaxWidth()) {
                            pair.forEach { name ->
                                TextButton(onClick = {
                                    if (name == "Edit navigation") editing = true
                                    else {
                                        more = false
                                        when (name) {
                                            in destinations -> onSection(name)
                                            "Bluefin Connect" -> onConnect()
                                            else -> onUtility(name)
                                        }
                                    }
                                }, modifier = Modifier.weight(1f).heightIn(min = 52.dp)) {
                                    Text(name, color = MaterialTheme.colorScheme.onSurface, modifier = Modifier.fillMaxWidth())
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable private fun NavigationEditor(order: List<String>, television: Boolean,
    cancel: () -> Unit, save: (List<String>) -> Unit) {
    var draft by remember { mutableStateOf(order) }
    var moving by remember { mutableStateOf<String?>(null) }
    var before by remember { mutableStateOf(order) }
    val step = with(LocalDensity.current) { 58.dp.toPx() }
    val scroll = rememberScrollState()
    fun move(name: String, delta: Int) {
        draft = moveDestination(draft, name, draft.indexOf(name) + delta)
    }
    Dialog(onDismissRequest = {
        if (moving != null) { draft = before; moving = null } else cancel()
    }) {
        Surface(shape = MaterialTheme.shapes.extraLarge) {
            Column(Modifier.padding(18.dp)) {
                Text("Edit navigation", style = MaterialTheme.typography.titleLarge)
                Text(if (television) "Select a section, move with ↑ or ↓ and select again to drop."
                    else "Hold and drag to reorder. The first four are pinned.")
                Column(Modifier.weight(1f, fill = false).verticalScroll(scroll)) {
                    draft.forEachIndexed { index, name ->
                        key(name) {
                            val picked = moving == name
                            Row(Modifier.height(58.dp).fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                                TextButton(onClick = {
                                    if (moving == null) { before = draft; moving = name } else moving = null
                                }, modifier = Modifier.weight(1f).fillMaxHeight().onPreviewKeyEvent { event ->
                                    if (!picked || event.key !in listOf(Key.DirectionUp, Key.DirectionDown)) false
                                    else {
                                        if (event.type == KeyEventType.KeyDown) move(name, if (event.key == Key.DirectionUp) -1 else 1)
                                        true
                                    }
                                }.pointerInput(name, step) {
                                    var distance = 0f
                                    detectDragGesturesAfterLongPress(
                                        onDragStart = { before = draft; moving = name; distance = 0f },
                                        onDragCancel = { moving = null; draft = before },
                                        onDragEnd = { moving = null },
                                        onDrag = { change, amount ->
                                            change.consume()
                                            distance += amount.y
                                            val offset = (distance / step).toInt()
                                            if (offset != 0) {
                                                move(name, offset)
                                                distance -= step * offset
                                            }
                                        }
                                    )
                                }, colors = ButtonDefaults.textButtonColors(
                                    containerColor = if (picked) MaterialTheme.colorScheme.primary else androidx.compose.ui.graphics.Color.Transparent,
                                    contentColor = if (picked) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurface)) {
                                    Text((index + 1).toString() + "  " + name, modifier = Modifier.weight(1f))
                                    if (television) Text(if (index < 4) "Pinned" else "More")
                                }
                                if (!television) for (delta in listOf(-1, 1)) {
                                    val label = "Move $name " + if (delta == -1) "up" else "down"
                                    IconButton(onClick = { move(name, delta) }, enabled = (index + delta) in draft.indices,
                                        modifier = Modifier.semantics { contentDescription = label }) {
                                        Text(if (delta == -1) "↑" else "↓")
                                    }
                                }
                            }
                            LaunchedEffect(picked, index) {
                                if (picked) scroll.scrollTo(((index - 2) * step).toInt().coerceAtLeast(0))
                            }
                        }
                    }
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                    TextButton(onClick = cancel) { Text("Cancel") }
                    Button(enabled = moving == null, onClick = { save(draft) }) { Text("Done") }
                }
            }
        }
    }
}
