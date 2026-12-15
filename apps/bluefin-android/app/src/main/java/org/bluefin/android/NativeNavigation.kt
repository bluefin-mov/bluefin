package org.bluefin.android

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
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

private val destinations = listOf("Home", "Movies", "TV Shows", "Live TV", "Sports", "Music")
private val compactDestinations = listOf("Home", "TV Shows", "Movies", "Music")
internal fun destinationIcon(name: String): Int = when (name) {
    "Home" -> R.drawable.bluefin_nav_home
    "Sports" -> R.drawable.bluefin_nav_sports
    "TV Shows" -> R.drawable.bluefin_nav_shows
    "Movies" -> R.drawable.bluefin_nav_movies
    "Live TV" -> R.drawable.bluefin_nav_live
    else -> R.drawable.bluefin_nav_music
}

@Composable private fun LandscapeDestinations(selected: String, onSection: (String) -> Unit, modifier: Modifier) {
    val colors = MaterialTheme.colorScheme
    Box(modifier, contentAlignment = Alignment.Center) {
        Row(Modifier.clip(CircleShape).background(colors.onSurface.copy(alpha = .08f))
            .horizontalScroll(rememberScrollState()).focusGroup()
            .semantics { contentDescription = "Landscape television navigation" }.padding(4.dp)) {
            destinations.forEach { name ->
                val active = selected == name
                var focused by remember { mutableStateOf(false) }
                val foreground = if (focused) colors.surface else colors.onSurface
                Row(Modifier.clip(CircleShape)
                    .background(colors.onSurface.copy(alpha = if (focused) 1f else if (active) .2f else 0f))
                    .onFocusChanged { focused = it.isFocused }.semantics { this.selected = active }
                    .clickable(role = Role.Tab) { onSection(name) }
                    .heightIn(min = 42.dp).padding(horizontal = 13.dp),
                    horizontalArrangement = Arrangement.spacedBy(7.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(painterResource(destinationIcon(name)), null, Modifier.size(18.dp), tint = foreground)
                    Text(name, color = foreground, style = MaterialTheme.typography.titleSmall, maxLines = 1)
                }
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
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val expanded = television || maxWidth > maxHeight
        val fullBrand = !expanded && maxWidth >= 438.dp
        Row(Modifier.fillMaxSize()) {
            Column(Modifier.weight(1f).fillMaxHeight()) {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = if (expanded) 28.dp else 16.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(if (fullBrand) 12.dp else 4.dp)
                ) {
                    DeviceLinkLogo(onLogo, Modifier.size(48.dp))
                    if (fullBrand) Text("Bluefin", style = MaterialTheme.typography.titleLarge, maxLines = 1)
                    if (expanded) LandscapeDestinations(selected, onSection, Modifier.weight(1f))
                    else Spacer(Modifier.weight(1f))
                    if (!connected && !expanded) TextButton(onClick = onConnect) { Text("Connect", color = MaterialTheme.colorScheme.onSurface) }
                    IconButton(onClick = { onUtility("Search") }) {
                        Icon(painterResource(R.drawable.bluefin_nav_search), contentDescription = "Search")
                    }
                    Box {
                        TextButton(onClick = { menu = true }) { Text("More", color = MaterialTheme.colorScheme.onSurface) }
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
                Box(Modifier.weight(1f).fillMaxWidth()) { content() }
                bottom()
                if (!expanded) {
                    NavigationBar(Modifier.semantics { contentDescription = "Portrait phone navigation" }) {
                        compactDestinations.forEach { name ->
                            NavigationBarItem(
                                selected = selected == name,
                                onClick = { onSection(name) },
                                icon = { Icon(painterResource(destinationIcon(name)), contentDescription = null) },
                                label = { Text(name, maxLines = 2) },
                                alwaysShowLabel = true
                            )
                        }
                    }
                }
            }
        }
    }
}
