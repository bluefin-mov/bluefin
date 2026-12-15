package org.bluefin.android

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.background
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

private val destinations = listOf("Home", "Sports", "TV Shows", "Movies", "Live TV", "Music")
private val compactDestinations = listOf("Home", "TV Shows", "Movies", "Music")
internal fun destinationIcon(name: String): Int = when (name) {
    "Home" -> R.drawable.bluefin_nav_home
    "Sports" -> R.drawable.bluefin_nav_sports
    "TV Shows" -> R.drawable.bluefin_nav_shows
    "Movies" -> R.drawable.bluefin_nav_movies
    "Live TV" -> R.drawable.bluefin_nav_live
    "More" -> R.drawable.bluefin_more
    else -> R.drawable.bluefin_nav_music
}

@Composable private fun LandscapeDestinations(selected: String, onSection: (String) -> Unit,
    onLogo: () -> Unit, modifier: Modifier) {
    val colors = MaterialTheme.colorScheme
    Column(modifier.fillMaxHeight().verticalScroll(rememberScrollState()).focusGroup().padding(10.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            DeviceLinkLogo(onLogo, Modifier.size(44.dp))
            Text("Bluefin", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
        }
        destinations.forEach { name ->
            val active = selected == name
            var focused by remember { mutableStateOf(false) }
            val foreground = if (focused) colors.surface else if (active) colors.onPrimary else colors.onSurface
            Row(Modifier.fillMaxWidth().clip(CircleShape)
                .background(if (focused) colors.onSurface else if (active) colors.primary else androidx.compose.ui.graphics.Color.Transparent)
                .onFocusChanged { focused = it.isFocused }.semantics { this.selected = active }
                .clickable(role = Role.Tab) { onSection(name) }
                .heightIn(min = 48.dp).padding(horizontal = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon(painterResource(destinationIcon(name)), null, Modifier.size(22.dp), tint = foreground)
                Text(name, color = foreground, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold)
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
    var menu by remember { mutableStateOf(false) }
    var more by remember { mutableStateOf(false) }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val expanded = television || maxWidth > maxHeight
        val railWidth = (maxWidth * .23f).coerceIn(172.dp, 320.dp)
        val fullBrand = !expanded && maxWidth >= 438.dp
        Row(Modifier.fillMaxSize()) {
            if (expanded) {
                LandscapeDestinations(selected, onSection, onLogo, Modifier.width(railWidth))
                VerticalDivider(color = MaterialTheme.colorScheme.onSurface.copy(alpha = .24f))
            }
            Column(Modifier.weight(1f).fillMaxHeight()) {
                Box(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), contentAlignment = Alignment.Center) {
                    if (expanded && selected == "Home") Text("Home", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold)
                    if (!expanded) Row(Modifier.align(Alignment.CenterStart), verticalAlignment = Alignment.CenterVertically) {
                        DeviceLinkLogo(onLogo, Modifier.size(48.dp))
                        if (fullBrand) Text("Bluefin", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
                    }
                    Row(Modifier.align(Alignment.CenterEnd).clip(CircleShape)
                        .background(MaterialTheme.colorScheme.onSurface.copy(alpha = .1f)), verticalAlignment = Alignment.CenterVertically) {
                        if (!connected && !expanded) TextButton(onClick = onConnect) { Text("Connect", color = MaterialTheme.colorScheme.onSurface) }
                        IconButton(onClick = { onUtility("Search") }) {
                            Icon(painterResource(R.drawable.bluefin_nav_search), contentDescription = "Search")
                        }
                        Box {
                            IconButton(onClick = { menu = true }) {
                                Icon(painterResource(R.drawable.bluefin_more), contentDescription = "Library tools")
                            }
                            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                                DropdownMenuItem(text = { Text("Bluefin Connect") }, onClick = { menu = false; onConnect() })
                                HorizontalDivider()
                                if (!expanded) {
                                    listOf("Sports", "Live TV").forEach { title ->
                                        DropdownMenuItem(
                                            text = { Text(title) },
                                            leadingIcon = { Icon(painterResource(destinationIcon(title)), contentDescription = null) },
                                            onClick = { menu = false; onSection(title) }
                                        )
                                    }
                                    HorizontalDivider()
                                }
                                listOf("Libraries & sources", "My library", "Queue", "Downloads", "Settings").forEach { title ->
                                    DropdownMenuItem(text = { Text(title) }, onClick = {
                                        menu = false
                                        onUtility(title)
                                    })
                                }
                            }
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
                                .background(if (active) colors.primary else androidx.compose.ui.graphics.Color.Transparent)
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
                    if (more) AlertDialog(onDismissRequest = { more = false }, title = { Text("More") },
                        text = { Column {
                            listOf("Sports", "Live TV", "My library", "Search", "Libraries & sources", "Bluefin Connect", "Settings").forEach { name ->
                                TextButton(onClick = {
                                    more = false
                                    when (name) {
                                        "Sports", "Live TV" -> onSection(name)
                                        "Bluefin Connect" -> onConnect()
                                        else -> onUtility(name)
                                    }
                                }, modifier = Modifier.fillMaxWidth()) {
                                    Text(name, color = colors.onSurface, modifier = Modifier.fillMaxWidth())
                                }
                            }
                        } }, confirmButton = { TextButton(onClick = { more = false }) { Text("Done") } })
                }
            }
        }
    }
}
