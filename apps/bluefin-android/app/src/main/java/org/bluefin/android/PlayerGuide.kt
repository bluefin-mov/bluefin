package org.bluefin.android

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.compose.ui.unit.dp
import androidx.media3.common.C
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import kotlinx.coroutines.launch
import org.json.JSONObject

internal data class Cue(val title: String, val start: Long, val end: Long)
internal fun sameMedia(a: String?, b: String?): Boolean {
    if (a.isNullOrBlank() || b.isNullOrBlank()) return false
    return a == b || (a.length in setOf(32,36) && b.length in setOf(32,36) &&
        a.replace("-", "").matches(Regex("[0-9a-fA-F]{32}")) && a.replace("-", "").equals(b.replace("-", ""), true))
}
internal fun following(item: LibraryItem, rows: List<LibraryItem>): LibraryItem? {
    val index = rows.indexOfFirst { sameMedia(it.id,item.id) }
    if (index < 0 || item.type != "Episode") return null
    if (rows[index].type != "Episode" || !sameMedia(item.seriesId,rows[index].seriesId)) return null
    return rows.getOrNull(index + 1)?.takeIf {
        it.type == "Episode" && it.id.isNotBlank() && !sameMedia(item.id,it.id) && sameMedia(item.seriesId,it.seriesId)
    }
}
internal fun preceding(item: LibraryItem, rows: List<LibraryItem>): LibraryItem? {
    val index = rows.indexOfFirst { sameMedia(it.id,item.id) }
    if (index <= 0 || item.type != "Episode" || rows[index].type != "Episode" || !sameMedia(item.seriesId,rows[index].seriesId)) return null
    return rows.getOrNull(index - 1)?.takeIf {
        it.type == "Episode" && it.id.isNotBlank() && !sameMedia(item.id,it.id) && sameMedia(item.seriesId,it.seriesId)
    }
}
internal fun cues(item: LibraryItem, payload: JSONObject): List<Cue> {
    val segments = payload.optJSONArray("Items") ?: return emptyList()
    return (0 until minOf(256,segments.length())).mapNotNull { i ->
        val row = segments.optJSONObject(i) ?: return@mapNotNull null
        if (!sameMedia(row.optString("ItemId"),item.id)) return@mapNotNull null
        val title = when (row.optString("Type")) {
            "Commercial","1" -> "Skip commercial"
            "Preview","2" -> "Skip preview"
            "Recap","3" -> "Skip recap"
            "Outro","4" -> "Skip credits"
            "Intro","5" -> "Skip intro"
            else -> return@mapNotNull null
        }
        val start = row.optLong("StartTicks",-1)
        val end = row.optLong("EndTicks",-1)
        if (start < 0 || end <= start) return@mapNotNull null
        Cue(title,start / 10000,end / 10000)
    }.sortedBy { it.end }
}
internal class PlayerGuide {
    var previous by mutableStateOf<LibraryItem?>(null)
    var next by mutableStateOf<LibraryItem?>(null)
    var cues by mutableStateOf(emptyList<Cue>())
    var pending by mutableStateOf<LibraryItem?>(null)
    var plan by mutableStateOf<JSONObject?>(null)
    var zoom by mutableStateOf(false)
    var showing by mutableStateOf(true)
    var menu by mutableStateOf("")
    var activity by mutableStateOf(0L)
    var held by mutableStateOf(false)
    fun interact(pressed: Boolean = false) {
        held = pressed
        activity += 1
        showing = true
    }
    fun dismiss() { menu = ""; showing = false; held = false }

}

@Composable internal fun PlayerMenu(guide: PlayerGuide, model: LibraryModel, owner: Account, item: LibraryItem,
                                   player: Player, choose: (LibraryItem) -> Unit) {
    val scope = rememberCoroutineScope()
    var favorite by remember { mutableStateOf<Boolean?>(null) }
    var saving by remember { mutableStateOf(false) }
    LaunchedEffect(owner,item.id) {
        val detail = runCatching { model.core.callOwned(owner,"item",JSONObject().put("itemId",item.id)) }.getOrNull()
        if (detail != null && sameMedia(detail.optString("Id"),item.id)) {
            favorite = detail.optJSONObject("UserData")?.opt("IsFavorite") as? Boolean
        }
    }
    val menu = guide.menu
    if (menu.isEmpty()) return
    val prefs = LocalContext.current.getSharedPreferences("bluefin.video",Context.MODE_PRIVATE)
    var autoplay by remember { mutableStateOf(prefs.getBoolean("autoplayNext",true)) }
    var message by remember(menu) { mutableStateOf("") }
    var seasons by remember { mutableStateOf(emptyList<LibraryItem>()) }
    var season by remember { mutableStateOf(item.seasonId) }
    var rows by remember { mutableStateOf(emptyList<LibraryItem>()) }
    var credits by remember { mutableStateOf(emptyList<String>()) }
    var start by remember(season) { mutableStateOf(0) }
    var hasMore by remember { mutableStateOf(false) }
    LaunchedEffect(menu) {
        if (menu == "Episodes") {
            seasons = runCatching { model.core.callOwned(owner,"seriesSeasons",
                JSONObject().put("seriesId",item.seriesId).put("limit",200)).items() }.getOrDefault(emptyList())
        }
        if (menu == "Cast & Crew") {
            message = "Loading credits…"
            val found = mutableListOf<String>()
            for (id in listOfNotNull(item.id,item.seriesId).distinct()) {
                val detail = runCatching { model.core.callOwned(owner,"item",JSONObject().put("itemId",id).put("playerDetails",true)) }.getOrNull() ?: continue
                if (!sameMedia(id,detail.optString("Id"))) continue
                val list = detail.optJSONArray("People") ?: continue
                for (i in 0 until list.length()) {
                    val credit = list.optJSONObject(i) ?: continue
                    val name = credit.opt("Name") as? String ?: continue
                    found.add(listOfNotNull(name,credit.opt("Role") as? String ?: credit.opt("Type") as? String).joinToString("  ·  "))
                }
            }
            credits = found.distinct()
            message = if (credits.isEmpty()) "No credits available." else ""
        }
    }
    LaunchedEffect(menu,season,start) {
        if (menu != "Episodes") return@LaunchedEffect
        message = "Loading episodes…"
        hasMore = false
        rows = emptyList()
        val page = runCatching { model.core.callOwned(owner,"seriesEpisodes",JSONObject().put("seriesId",item.seriesId)
            .put("seasonId",season).put("playerPage",true).put("limit",60).put("startIndex",start)) }.getOrNull()
        rows = page?.items()?.filter { it.type == "Episode" && sameMedia(item.seriesId,it.seriesId) &&
            (season == null || sameMedia(season,it.seasonId ?: it.parentId)) }.orEmpty()
        hasMore = rows.isNotEmpty() && start+60 < (page?.optInt("TotalRecordCount") ?: 0)
        message = if (rows.isEmpty()) "No episodes available." else ""
    }
    val back = { guide.menu = if (menu == "More") "" else "More" }
    Dialog(onDismissRequest = { guide.interact(); back() },
        properties = DialogProperties(usePlatformDefaultWidth = false)) {
        val view = LocalView.current
        SideEffect { (view.parent as? DialogWindowProvider)?.window?.setDimAmount(0f) }
        Box(Modifier.fillMaxSize().padding(20.dp), contentAlignment = Alignment.CenterEnd) {
            Surface(modifier = Modifier.widthIn(max = 560.dp).fillMaxWidth().fillMaxHeight(.85f)
                .playerActivity(guide), shape = RoundedCornerShape(28.dp),
                color = playerGlassColor(), contentColor = PlayerWhite, tonalElevation = 0.dp) {
                Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        Text(menu, Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
                        PlayerMenuButton(onClick = { guide.interact(); back() }) { Text(if (menu == "More") "Done" else "Back") }
                    }
                    LazyColumn(Modifier.weight(1f), verticalArrangement=Arrangement.spacedBy(6.dp)) {
                        if (message.isNotEmpty()) item { Text(message) }
                        when(menu) {
                            "More" -> {
                                if (item.type == "Episode" && item.seriesId != null) {
                                    item { PlayerMenuButton(onClick = { guide.menu = "Episodes" }) { Text("Episodes") } }
                                    item { PlayerMenuButton(onClick = {
                                        autoplay = !autoplay
                                        prefs.edit().putBoolean("autoplayNext",autoplay).apply()
                                    }) { Text("Play next automatically  ·  " + if (autoplay) "On" else "Off") } }
                                }
                                favorite?.let { current ->
                                    item {
                                        PlayerMenuButton(enabled=!saving, onClick={
                                            saving=true
                                            scope.launch {
                                                try {
                                                    model.core.callOwned(owner,"favorite",JSONObject().put("itemId",item.id).put("favorite",!current))
                                                    favorite = !current
                                                } catch (_: Exception) { message = "Couldn’t update favorites." }
                                                finally { saving=false }
                                            }
                                        }) { Text(if (current) "Remove favorite" else "Add favorite") }
                                    }
                                }
                                item { PlayerMenuButton(onClick={guide.zoom = !guide.zoom;guide.menu=""}) {
                                    Text(if (guide.zoom) "Fit to screen" else "Zoom to fill")
                                } }
                                items(listOf("Cast & Crew","Audio","Subtitles","Quality","Playback speed","Playback Information")) { name ->
                                    PlayerMenuButton(onClick = { guide.menu = name }) { Text(name) }
                                }
                            }
                            "Playback speed" -> items(listOf(0.5f,0.75f,1f,1.25f,1.5f,2f)) { rate ->
                                PlayerMenuButton(onClick={ player.setPlaybackSpeed(rate); guide.menu="" }) {
                                    Text((if (player.playbackParameters.speed==rate) "✓  " else "") + "$rate×")
                                }
                            }
                            "Audio","Subtitles","Quality" -> {
                                val type = when (menu) {
                                    "Audio" -> C.TRACK_TYPE_AUDIO
                                    "Subtitles" -> C.TRACK_TYPE_TEXT
                                    else -> C.TRACK_TYPE_VIDEO
                                }
                                val groups = player.currentTracks.groups.filter { it.type == type }
                                val current = player.trackSelectionParameters
                                item {
                                    PlayerMenuButton(onClick={
                                        player.trackSelectionParameters=current.buildUpon().clearOverridesOfType(type)
                                            .setTrackTypeDisabled(type,false).build()
                                        guide.menu=""
                                    }) { Text("Automatic") }
                                }
                                if (type == C.TRACK_TYPE_TEXT) item {
                                    PlayerMenuButton(onClick={
                                        player.trackSelectionParameters=current.buildUpon().clearOverridesOfType(type)
                                            .setTrackTypeDisabled(type,true).build()
                                        guide.menu=""
                                    }) { Text("Off") }
                                }
                                if (groups.isEmpty()) item { Text("No tracks are available in this stream.") }
                                for (group in groups) {
                                    for (i in 0 until group.length) {
                                        val format=group.getTrackFormat(i)
                                        val name=listOfNotNull(format.label,format.language,
                                            format.height.takeIf { it>0 }?.let { "${it}p" },
                                            format.channelCount.takeIf { it>0 }?.let { "$it channels" },
                                            format.sampleMimeType?.substringAfter('/')).distinct().joinToString(" · ")
                                        item {
                                            PlayerMenuButton(enabled=group.isTrackSupported(i),onClick={
                                                player.trackSelectionParameters=current.buildUpon().setTrackTypeDisabled(type,false)
                                                    .setOverrideForType(TrackSelectionOverride(group.mediaTrackGroup,i)).build()
                                                guide.menu=""
                                            }) { Text((if (group.isTrackSelected(i)) "✓  " else "") + name.ifBlank { "Track ${i+1}" }) }
                                        }
                                    }
                                }
                            }
                            "Playback Information" -> item {
                                val plan = guide.plan
                                val video = player.videoSize
                                val source = plan?.optJSONObject("source")
                                Text(listOfNotNull("Media3 · " + (plan?.optString("playMethod") ?: "Local"),
                                    plan?.opt("conversionReasons") as? String,
                                    if (video.width > 0) "${video.width} × ${video.height}" else null,
                                    source?.optString("Container")?.uppercase(),
                                    source?.optLong("Bitrate")?.takeIf { it > 0 }?.let { "%.1f Mbps".format(it/1e6) },
                                    plan?.opt("fileName") as? String).joinToString("\n"))
                            }
                            "Cast & Crew" -> items(credits) { name -> Text(name, Modifier.padding(6.dp)) }
                            "Episodes" -> {
                                item {
                                    Row(Modifier.horizontalScroll(rememberScrollState())) {
                                        seasons.forEach { s -> FilterChip(selected = sameMedia(s.id,season),
                                            colors = FilterChipDefaults.filterChipColors(containerColor = Color.Transparent,
                                                labelColor = PlayerWhite, selectedContainerColor = PlayerPeriwinkle.copy(alpha = .42f),
                                                selectedLabelColor = PlayerWhite),
                                            onClick = { season = s.id; start = 0 },label = { Text(s.name) }) }
                                    }
                                }
                                if (start > 0) item { PlayerMenuButton(onClick={start -= 60}) { Text("Earlier episodes") } }
                                items(rows) { episode ->
                                    PlayerMenuButton(onClick={ if (sameMedia(episode.id,item.id)) guide.menu="" else choose(episode) },
                                        modifier=Modifier.fillMaxWidth().background(if (sameMedia(episode.id,item.id)) PlayerPeriwinkle.copy(alpha = .42f)
                                            else Color.Transparent,RoundedCornerShape(12.dp))) {
                                        ItemArtwork(episode,model,Modifier.size(78.dp,54.dp))
                                        Column(Modifier.weight(1f).padding(start=8.dp)) {
                                            Text(episode.name, maxLines=2)
                                            Text(episode.overview, style=MaterialTheme.typography.bodySmall,maxLines=2)
                                        }
                                    }
                                }
                                if (hasMore) item { PlayerMenuButton(onClick={start += 60}) { Text("More episodes") } }
                            }
                        }
                    }
                }
            }
        }
    }
}
