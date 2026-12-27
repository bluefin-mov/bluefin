package org.bluefin.android

import android.app.AlertDialog
import android.content.Context
import android.widget.EditText
import java.io.IOException
import java.net.URI
import java.net.Proxy
import javax.net.ssl.HttpsURLConnection
import java.security.MessageDigest
import java.util.Base64
import java.util.concurrent.atomic.AtomicReference
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.*
import org.json.JSONArray
import org.json.JSONObject

internal fun gameDigest(bytes: ByteArray): String =
    MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

private fun gameJson(text:String):JSONObject {
    var depth=0;var quoted=false;var escaped=false
    for(c in text){
        if(quoted){if(escaped)escaped=false else if(c=='\\')escaped=true else if(c=='"')quoted=false}
        else when(c){'"'->quoted=true;'[','{'->{depth++;require(depth<=8)};']','}'->{depth--;require(depth>=0)}}
    }
    require(depth==0&&!quoted)
    return JSONObject(text)
}
internal fun gpuiGameSourceAddress(raw: String): URI? = runCatching {
    val uri = URI(raw)
    uri.takeIf { raw.length in 1..2048 && raw.none { it.isWhitespace() || it.isISOControl() || it == '\\' } &&
        it.scheme == "https" && it.host?.isNotEmpty() == true && it.rawUserInfo == null && it.rawQuery == null && it.rawFragment == null && it.port in -1..65535 }
}.getOrNull()
internal data class GpuiGameEntry(val title: String, val uri: URI, val digest: String, val kind: String, val limit: Int)
internal fun gpuiGamePlan(base: URI, bytes: ByteArray): List<GpuiGameEntry> {
    require(bytes.size <= 65536)
    val text=bytes.toString(Charsets.UTF_8)
    require(text.toByteArray(Charsets.UTF_8).contentEquals(bytes))
    val source = gameJson(text)
    require(source.length() == 2 && source.getInt("version") == 1)
    val games = source.getJSONArray("games")
    require(games.length() <= 128)
    val seen = mutableSetOf<String>()
    return (0 until games.length()).map { i ->
        val row = games.getJSONObject(i)
        val title = row.getString("title").trim()
        val digest = row.getString("sha256")
        require(row.length() == 3 && title.codePointCount(0,title.length) in 1..72 && title.toByteArray(Charsets.UTF_8).toString(Charsets.UTF_8)==title && title.none { it.isISOControl() || it in '\u202a'..'\u202e' || it in '\u2066'..'\u2069' })
        require(digest.matches(Regex("[a-f0-9]{64}")))
        val uri = gpuiGameSourceAddress(base.resolve(row.getString("url")).toASCIIString()) ?: error("Invalid game address")
        require(uri.scheme == base.scheme && uri.host == base.host && effectivePort(uri) == effectivePort(base))
        val (kind, limit) = when (uri.path.substringAfterLast('.').lowercase()) {
            "ch8" -> "chip" to 3584
            "sc8", "sch8" -> "schip" to 3584
            "nes" -> "nes" to 2097168
            "gb", "gbc" -> "handheld" to 8388608
            "sms" -> "sms" to 4194304
            "gg" -> "gamegear" to 4194304
            "sg", "sg1000" -> "sg1000" to 4194304
            "pce" -> "pce" to 4194304
            "bluefin-level" -> "level" to 4096
            else -> error("Unsupported game format")
        }
        GpuiGameEntry(title, uri, digest, kind, limit)
    }.filter { seen.add(it.kind + ":" + it.digest) }
}
private fun effectivePort(uri: URI) = if (uri.port == -1) 443 else uri.port
internal fun gpuiGameLevel(text: String): Boolean = runCatching {
    require(text.toByteArray(Charsets.UTF_8).size <= 4096)
    val level = gameJson(text)
    require(level.length() == 4 && level.getInt("version") == 1 && level.getString("kind") == "bluefin-maze")
    val title = level.getString("title")
    require(title.trim().isNotEmpty() && title.codePointCount(0,title.length) <= 48 && title.toByteArray(Charsets.UTF_8).toString(Charsets.UTF_8)==title && title.none { it.isISOControl() || it in '\u202a'..'\u202e' || it in '\u2066'..'\u2069' })
    val rows = level.getJSONArray("rows")
    require(rows.length() == 8)
    val board = (0 until 8).joinToString("") { i -> rows.getString(i).also { require(it.length == 8 && it.all { c -> c in ".#*SE" }) } }
    require(board.count { it == 'S' } == 1 && board.count { it == 'E' } == 1 && '*' in board)
    val seen = mutableSetOf(board.indexOf('S')); val todo = java.util.ArrayDeque<Int>(); todo.add(board.indexOf('S'))
    while (todo.isNotEmpty()) { val i = todo.removeFirst(); for (j in listOf(i - 8, i + 8, i - 1, i + 1)) if (j in 0..63 && kotlin.math.abs(i % 8 - j % 8) <= 1 && board[j] != '#' && seen.add(j)) todo.add(j) }
    require(board.indices.all { board[it] !in "*E" || it in seen })
    true
}.getOrDefault(false)

/** One foreground operation, owned by the host's existing private message port. */
internal class GpuiGames(private val context: Context, private val scope: CoroutineScope,
    private val foreground: () -> Boolean, private val respond: (String) -> Unit,
    private val export: (String, (Boolean) -> Unit) -> Unit) {
    private var serial = 0L
    private var task: Job? = null
    private var dialog: AlertDialog? = null
    private var pending: String? = null
    private class Operation {val connection=AtomicReference<HttpsURLConnection?>();val cancelled=AtomicBoolean(false)}
    private var operation:Operation?=null
    private fun send(id: String, value: JSONObject) {
        val text=value.toString()
        if(text.length<=65536){respond("games:$id:$text");return}
        val chunks=text.chunked(65536)
        chunks.forEachIndexed {index,chunk->respond("games:$id:"+JSONObject().put("sequence",index).put("segment",chunk).put("last",index==chunks.lastIndex))}
    }
    fun cancel() {
        if(serial<Long.MAX_VALUE)serial++; task?.cancel(); task = null; dialog?.dismiss(); dialog = null
        operation?.let {it.cancelled.set(true);it.connection.getAndSet(null)?.disconnect()};operation=null
        pending?.let { send(it, JSONObject().put("error", "Game operation cancelled")) }; pending = null
    }
    fun receive(payload: String) {
        val match = Regex("games:([1-9][0-9]{0,9}):(.*)", RegexOption.DOT_MATCHES_ALL).matchEntire(payload) ?: return
        val id = match.groupValues[1]
        if (payload.length > 8192 || !foreground()) return
        val request = runCatching { gameJson(match.groupValues[2]) }.getOrNull() ?: return
        if (request.optString("op") == "cancel") { cancel(); send(id, JSONObject().put("ok", true)); return }
        cancel(); if(serial==Long.MAX_VALUE){send(id,JSONObject().put("error","Game session expired. Reopen Bluefin."));return}; pending = id
        when (request.optString("op")) {
            "allowSync", "stopSync", "sync" -> syncRequest(id, request)
            "source" -> {
                val address = (request.opt("address") as? String)?.takeIf { it.isNotBlank() }
                if (address == null) {
                    val field = EditText(context).apply { hint = "https://games.example.org/games.bluefin-games"; inputType = android.text.InputType.TYPE_CLASS_TEXT or android.text.InputType.TYPE_TEXT_VARIATION_URI; maxLines = 3; filters=arrayOf(android.text.InputFilter.LengthFilter(2048)) }
                    dialog = AlertDialog.Builder(context).setTitle("Add game source").setView(field)
                        .setNegativeButton("Cancel") { _, _ -> cancel() }.setOnCancelListener { cancel() }
                        .setPositiveButton("Continue") { _, _ -> review(id, field.text.toString()) }.show()
                } else review(id, address)
            }
            "export" -> {
                val data = request.optString("data")
                if (!gpuiGameLevel(data)) { pending = null; send(id, JSONObject().put("error", "Choose a complete playable maze")); return }
                val current = serial
                export(data) { ok -> if (current == serial && pending == id) { pending = null; send(id, JSONObject().put("ok", ok)) } }
            }
            else -> { pending = null; send(id, JSONObject().put("error", "Unsupported game operation")) }
        }
    }
    private val grants by lazy { context.getSharedPreferences("game-sync-grants",Context.MODE_PRIVATE) }

    private fun syncRequest(id: String, request: JSONObject) {
        val op = request.optString("op")
        val uri = (request.opt("address") as? String)?.let { gpuiGameSourceAddress(it) }
        val revision = request.opt("revision") as? String
        val expectsRevision = op == "sync" && request.has("revision")
        if (uri == null || request.length() != (if (expectsRevision) 3 else 2) ||
            expectsRevision && (revision == null || !revision.matches(Regex("[0-9a-f]{64}")))) {
            pending = null
            send(id, JSONObject().put("error", "Invalid game sync request"))
            return
        }
        val key = gameDigest(uri.toASCIIString().toByteArray())
        fun record(enable: Boolean) {
            if (pending != id || !foreground()) { cancel(); return }
            pending = null
            if (enable) grants.edit().putBoolean(key,true).apply() else grants.edit().remove(key).apply()
            send(id, JSONObject().put("approved",true))
        }
        when (op) {
            "allowSync" -> {
                dialog = AlertDialog.Builder(context).setTitle("Sync this game source automatically?")
                    .setMessage(uri.toASCIIString() + "\n\nCheck when you open Games and every five minutes while browsing. Download up to 64 MiB per change.")
                    .setNegativeButton("Cancel") { _, _ -> cancel() }.setOnCancelListener { cancel() }
                    .setPositiveButton("Allow") { _, _ -> record(true) }.show()
                dialog?.getButton(AlertDialog.BUTTON_NEGATIVE)?.requestFocus()
            }
            "stopSync" -> record(false)
            "sync" -> {
                if (grants.getBoolean(key,false)) start(id, uri, revision)
                else { pending = null; send(id,JSONObject().put("error","Sync needs your approval on this device")) }
            }
        }
    }
    private fun review(id: String, address: String) {
        if (!foreground() || pending != id) { cancel(); return }
        val uri = gpuiGameSourceAddress(address)
        if (uri == null) { pending = null; send(id, JSONObject().put("error", "Choose an HTTPS source without credentials or query parameters")); return }
        dialog = AlertDialog.Builder(context).setTitle("Import games from this source?")
            .setMessage(uri.host + "\n\nImport up to 64 MiB of verified game files. Use only games you have permission to play.")
            .setNegativeButton("Cancel") { _, _ -> cancel() }.setOnCancelListener { cancel() }
            .setPositiveButton("Import") { _, _ -> start(id, uri) }.show()
    }
    private fun start(id: String, uri: URI, revision: String? = null) {
        if (!foreground() || pending != id) { cancel(); return }
        val current = serial
        val operation=Operation();this.operation=operation
        task = scope.launch {
            val deadline=scope.launch {delay(45000);operation.cancelled.set(true);operation.connection.getAndSet(null)?.disconnect()}
            try {
                val result = withTimeout(45000) { withContext(Dispatchers.IO) {
                    val bytes = read(uri, 65536, operation)
                    val digest = gameDigest(bytes)
                    val reply = JSONObject().put("sourceAddress",uri.toASCIIString()).put("sourceRevision",digest)
                    if (revision == digest) return@withContext reply.put("unchanged",true).put("games",JSONArray())
                    val plan = gpuiGamePlan(uri, bytes)
                    val games = JSONArray(); var remaining = 64 * 1024 * 1024
                    for (entry in plan) {
                        ensureActive()
                        val bytes = read(entry.uri, minOf(remaining, entry.limit),operation)
                        require(bytes.size >= 2)
                        val digest = gameDigest(bytes)
                        require(digest == entry.digest)
                        remaining -= bytes.size
                        games.put(JSONArray().put(entry.title).put(Base64.getEncoder().encodeToString(bytes)).put(entry.kind))
                    }
                    reply.put("games",games)
                } }
                if (current == serial && pending == id && foreground()) { pending = null; send(id, result) }
            } catch (cancelled: CancellationException) { if (current == serial && pending == id) { pending = null; send(id, JSONObject().put("error", "Game operation cancelled or timed out")) }; throw cancelled
            } catch (_: Exception) { if (current == serial && pending == id) { pending = null; send(id, JSONObject().put("error", "Source unavailable or failed verification. Nothing imported.")) } }
            finally { deadline.cancel();operation.connection.getAndSet(null)?.disconnect() }
        }
    }
    private fun read(uri: URI, limit: Int, operation:Operation): ByteArray {
        require(limit >= 0)
        val request = uri.toURL().openConnection(Proxy.NO_PROXY) as HttpsURLConnection
        operation.connection.set(request)
        try {
            if(operation.cancelled.get())throw IOException("cancelled")
            request.instanceFollowRedirects = false; request.connectTimeout = 10000; request.readTimeout = 10000; request.requestMethod = "GET"
            request.setRequestProperty("Accept", "application/octet-stream, application/json")
            require(request.responseCode in 200..299)
            require(request.contentLengthLong <= limit || request.contentLengthLong < 0)
            return request.inputStream.use { input ->
                val out = java.io.ByteArrayOutputStream(); val buffer = ByteArray(16384)
                while (true) { if (operation.cancelled.get() || Thread.currentThread().isInterrupted) throw IOException("cancelled"); val n = input.read(buffer); if (n < 0) break; require(n <= limit - out.size()); out.write(buffer, 0, n) }
                out.toByteArray()
            }
        } finally { operation.connection.compareAndSet(request, null); request.disconnect() }
    }
}
