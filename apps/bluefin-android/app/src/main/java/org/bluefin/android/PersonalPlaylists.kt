package org.bluefin.android

import android.content.Context
import android.util.AtomicFile
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import java.io.File
import kotlinx.coroutines.*
import org.json.JSONArray
import org.json.JSONObject
import org.json.JSONTokener

internal data class ExportSong(val name: String, val artists: List<String>, val id: String = "")
internal data class ExportList(val name: String, val songs: List<ExportSong>)

private fun JSONArray.objects() = (0 until length()).mapNotNull { optJSONObject(it) }
private fun normalized(text: String) = text.trim().lowercase().replace(Regex("\\s+"), " ")
private fun readSong(o: JSONObject, saved: Boolean = false): ExportSong? {
    val t = o.optJSONObject("track") ?: o
    val title = (t.opt("trackName") ?: t.opt("title") ?: t.opt("name")) as? String ?: return null
    val names = t.optJSONArray("artists")?.let { a ->
        (0 until a.length()).mapNotNull { (a.optJSONObject(it)?.opt("name") ?: a.opt(it)) as? String }
    } ?: listOfNotNull((t.opt("artistName") ?: t.opt("artist")) as? String)
    if (title.isBlank() || title.length > 256 || names.size !in 1..16 || names.any { it.isBlank() || it.length > 512 }) return null
    val id = if (saved) (t.opt("id") as? String)?.takeIf { it.matches(Regex("[A-Za-z0-9_-]{1,128}")) } ?: return null else ""
    return ExportSong(title.trim(), names, id)
}

internal fun parseMusicExport(text: String): List<ExportList> {
    val data = text.trim().removePrefix("\uFEFF")
    if (!data.startsWith("{") && !data.startsWith("[")) {
        val lines = data.lineSequence().filter { it.isNotBlank() }
        val sep = if (lines.first().contains('\t')) '\t' else ','
        fun fields(line: String): List<String> {
            val fields = mutableListOf<String>()
            val value = StringBuilder()
            var quoted = false
            var i = 0
            while (i < line.length) {
                val ch = line[i++]
                when {
                    ch == '"' && quoted && line.getOrNull(i) == '"' -> { value.append(ch); i++ }
                    ch == '"' -> quoted = !quoted
                    !quoted && ch == sep -> { fields.add(value.toString()); value.clear() }
                    else -> value.append(ch)
                }
                require(fields.size <= 256)
            }
            require(!quoted)
            return fields + value.toString()
        }
        val header = fields(lines.first()).map { normalized(it) }
        val t = header.indexOfFirst { it in listOf("title","name","track name","song","song title","track title") }
        val a = header.indexOfFirst { it in listOf("artist","artists","artist name","artist name(s)","artist(s)") }
        require(t >= 0 && a >= 0)
        val songs = lines.drop(1).mapNotNull { line ->
            val cols = fields(line)
            if (maxOf(t,a) >= cols.size) null else readSong(JSONObject().put("name", cols[t]).put("artists", JSONArray(cols[a].split(';'))))
        }.take(3001).toList()
        require(songs.size in 1..3000)
        return listOf(ExportList("Imported playlist", songs))
    }
    val parsed = JSONTokener(data).nextValue()
    val root = parsed as? JSONObject ?: JSONObject().put("tracks", parsed)
    return (root.optJSONArray("playlists")?.objects() ?: listOf(root)).mapNotNull { list ->
        val items = list.optJSONArray("items") ?: list.optJSONArray("tracks")
            ?: list.optJSONObject("tracks")?.optJSONArray("items") ?: return@mapNotNull null
        val songs = items.objects().mapNotNull { readSong(it) }
        if (songs.isEmpty()) return@mapNotNull null
        require(songs.size <= 3000)
        ExportList(list.optString("name").trim().ifBlank { "Imported playlist" }.take(200), songs)
    }.also { require(it.isNotEmpty()) }
}

// A provider export cannot supply a trusted playback id.
internal fun matchMusicSong(song: ExportSong, results: JSONArray): ExportSong? {
    val choices = results.objects().filter { row ->
        val names = row.optJSONArray("Artists") ?: JSONArray()
        val artists = (0 until names.length()).map { normalized(names.optString(it)) }.toSet()
        row.optString("Type") == "Audio" && normalized(row.optString("Name")) == normalized(song.name) &&
            song.artists.all { normalized(it) in artists } && row.optString("Id").isNotBlank()
    }
    return choices.singleOrNull()?.let { song.copy(id = it.getString("Id")) }
}

internal class PersonalLists(context: Context, owner: Account) {
    private val file = AtomicFile(File(context.noBackupFilesDir, "music-" + owner.scope + ".json"))
    fun load(): List<ExportList> {
        if (!file.baseFile.exists()) return emptyList()
        val bytes=file.openRead().use { stream ->
            val out=java.io.ByteArrayOutputStream()
            val buffer=ByteArray(8192)
            while(true) {
                val n=stream.read(buffer)
                if(n<0)break
                require(n>0 && out.size()+n<=4*1024*1024) { "The saved playlist file is too large." }
                out.write(buffer,0,n)
            }
            out.toByteArray()
        }
        return JSONArray(String(bytes, Charsets.UTF_8)).objects().map { list ->
            ExportList(list.getString("name"), list.getJSONArray("songs").objects().mapNotNull { readSong(it, true) })
        }
    }
    fun save(lists: List<ExportList>) {
        val bytes = JSONArray(lists.map { list ->
            JSONObject().put("name", list.name).put("songs", JSONArray(list.songs.map { song ->
                JSONObject().put("id", song.id).put("title", song.name).put("artists", JSONArray(song.artists))
            }))
        }).toString().toByteArray()
        require(bytes.size <= 4 * 1024 * 1024)
        val out = file.startWrite()
        try { out.write(bytes); file.finishWrite(out) }
        catch (e: Exception) { file.failWrite(out); throw e }
    }
}

@Composable internal fun PersonalPlaylists(model: LibraryModel, owner: Account) = key(owner) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val local = remember { PersonalLists(context, owner) }
    var saved by remember { mutableStateOf<List<ExportList>>(emptyList()) }
    var ready by remember { mutableStateOf(false) }
    var lists by remember { mutableStateOf<List<ExportList>>(emptyList()) }
    var preview by remember { mutableStateOf<ExportList?>(null) }
    var playing by remember { mutableStateOf<ExportList?>(null) }
    var notice by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf<Job?>(null) }
    fun work(action: suspend () -> Unit) {
        if (busy != null || model.core.account != owner) return
        val job = scope.launch(start = CoroutineStart.LAZY) {
            try { action() }
            catch (cancel: CancellationException) { notice = ""; throw cancel }
            catch (_: Exception) { notice = "Couldn’t complete this step. Check the file and your library connection." }
            finally { busy = null }
        }
        busy = job
        job.start()
    }
    LaunchedEffect(owner) {
        work { saved = withContext(Dispatchers.IO) { local.load() }; ready = true }
    }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null && uri.scheme == "content") work {
            preview = null; lists = emptyList(); notice = ""
            lists = withContext(Dispatchers.IO) {
                val data = checkNotNull(context.contentResolver.openInputStream(uri)).use { stream ->
                    val out = java.io.ByteArrayOutputStream()
                    val buf = ByteArray(8192)
                    while (true) {
                        val n = stream.read(buf)
                        if (n < 0) break
                        require(n > 0 && out.size() + n <= 8 * 1024 * 1024)
                        out.write(buf, 0, n)
                    }
                    out.toByteArray()
                }
                val encoding = if (data.size > 1 && data[0].toInt() in -2..-1 && data[1].toInt() in -2..-1) Charsets.UTF_16 else Charsets.UTF_8
                parseMusicExport(String(data, encoding))
            }
        }
    }
    fun persist(items: List<ExportList>) = work {
        withContext(Dispatchers.IO) { local.save(items) }
        saved = items; lists = emptyList(); preview = null; playing = null; notice = ""
    }
    fun play(songs: List<ExportSong>) {
        if (model.core.account != owner) return
        try {
            val queue = songs.take(200).map { LibraryItem(it.id, it.name, "Audio") }
            MusicService.start(context, queue, false, model.irohConfig())
            playing = null
        } catch (_: Exception) { notice = "Playback could not start." }
    }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        OutlinedButton(enabled = ready && busy == null, onClick = {
            try { picker.launch(arrayOf("application/json", "text/*", "application/vnd.ms-excel")) }
            catch (_: android.content.ActivityNotFoundException) { notice = "No file picker is available on this device." }
        }) { Text("Import playlist") }
        Text("Playlist exports from Spotify, Apple Music and other services as JSON, CSV or tab-separated text. The file stays on this device. Only song titles are searched in your library.", style = MaterialTheme.typography.bodySmall)
        if (notice.isNotEmpty()) Text(notice)
        if (busy != null && ready) TextButton(onClick = { busy?.cancel() }) { Text("Cancel") }
        preview?.let { list ->
            var name by remember(list) { mutableStateOf(list.name) }
            OutlinedTextField(value = name, onValueChange = { name = it.take(200) }, label = { Text("Playlist name") })
            Button(onClick = {
                if (saved.any { it.songs.map(ExportSong::id) == list.songs.map(ExportSong::id) }) {
                    notice = "Already saved on this device."; preview = null
                } else persist(listOf(list.copy(name = name.trim())) + saved)
            }, enabled = busy == null && name.isNotBlank()) { Text("Save on this device") }
            TextButton(onClick = { preview = null; notice = "" }) { Text("Discard") }
        }
        saved.forEach { list ->
            TextButton(onClick = { playing = list }) { Text(list.name + " · " + list.songs.size + " songs") }
        }
    }
    if (lists.isNotEmpty()) AlertDialog(onDismissRequest = { lists = emptyList() },
        title = { Text("Match a playlist") }, text = {
            LazyColumn { itemsIndexed(lists) { _, list ->
                TextButton(onClick = {
                    lists = emptyList()
                    work {
                        val matched = linkedMapOf<String, ExportSong>()
                        var missing = 0
                        list.songs.forEachIndexed { i, song ->
                            notice = "Matching " + (i + 1) + " of " + list.songs.size
                            val page = model.core.callOwned(owner, "items", JSONObject().put("includeItemTypes", "Audio")
                                .put("searchTerm", song.name).put("limit", 60))
                            val result = matchMusicSong(song, page.getJSONArray("Items"))
                            if (result == null) missing++ else matched.putIfAbsent(result.id, result)
                        }
                        if (matched.isNotEmpty()) preview = list.copy(songs = matched.values.toList())
                        notice = "Matched " + matched.size + " · Unmatched or ambiguous " + missing +
                            " · Duplicates " + (list.songs.size - matched.size - missing)
                    }
                }) { Text(list.name + " · " + list.songs.size + " songs") }
            } }
        }, confirmButton = { TextButton(onClick = { lists = emptyList() }) { Text("Cancel") } })
    playing?.let { list ->
        AlertDialog(onDismissRequest = { playing = null }, title = { Text(list.name) },
            text = { LazyColumn {
                item { Button(onClick = { play(list.songs.shuffled()) }) { Text("Shuffle") } }
                itemsIndexed(list.songs) { i, song ->
                    TextButton(onClick = { play(list.songs.drop(i)) }) { Text(song.name + " · " + song.artists.joinToString()) }
                }
            } },
            confirmButton = { TextButton(onClick = { playing = null }) { Text("Close") } },
            dismissButton = { TextButton(onClick = { persist(saved - list) }, enabled = busy == null) { Text("Remove playlist") } })
    }
}

/** A saved match is a library selector, never an exporter-provided URL. */
internal fun personalCarSongs(list: ExportList): List<LibraryItem> = list.songs.asSequence()
    .filter { it.id.matches(Regex("[A-Za-z0-9_-]{1,128}")) && it.name.isNotBlank() }
    .distinctBy { it.id }.take(3000).map { LibraryItem(it.id,it.name,"Audio") }.toList()
