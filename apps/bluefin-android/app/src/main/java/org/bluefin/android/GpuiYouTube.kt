package org.bluefin.android

import java.io.ByteArrayOutputStream
import java.io.StringReader
import java.net.URI
import java.net.URL
import java.net.URLDecoder
import javax.net.ssl.HttpsURLConnection
import javax.xml.parsers.DocumentBuilderFactory
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONArray
import org.json.JSONObject
import org.w3c.dom.Element
import org.xml.sax.InputSource
import org.xml.sax.SAXException

internal enum class GpuiYouTubeRoute { ACCOUNT, WATCH, PAGE }

private fun publicHandle(encoded: String): Boolean {
    val handle = URLDecoder.decode(encoded, "UTF-8")
    return handle.codePointCount(0, handle.length) in 1..30 &&
        handle.matches(Regex("""[\p{L}\p{N}](?:[\p{L}\p{N}._-]*[\p{L}\p{N}])?"""))
}

// The Rust selector emits canonical HTTPS links. Recheck the complete
// destination before leaving the packaged rendering context.
internal fun gpuiYouTubeRoute(url: String): GpuiYouTubeRoute? = runCatching {
    if (url.length > 2048 || !url.startsWith("https://www.youtube.com/") || !catalogPublicHttps(url)) return null
    val uri = URI(url)
    val query = uri.rawQuery
    when (val path = uri.rawPath) {
        "/feed/subscriptions", "/feed/you", "/feed/history", "/paid_memberships" ->
            if (query == null) GpuiYouTubeRoute.ACCOUNT else null
        "/" -> if (query == null) GpuiYouTubeRoute.PAGE else null
        "/watch" -> {
            val fields = Regex("""v=([A-Za-z0-9_-]{11})(?:&t=([1-9][0-9]{0,9})s)?""").matchEntire(query ?: return null)
                ?: return null
            if (fields.groupValues[2].isNotEmpty() && fields.groupValues[2].toIntOrNull() == null) return null
            GpuiYouTubeRoute.WATCH
        }
        "/results" -> {
            if (query == null || !query.startsWith("search_query=") || '&' in query) return null
            val term = URLDecoder.decode(query.substringAfter('='), "UTF-8")
            if (term.codePointCount(0, term.length) in 2..160 && term.none { it.isISOControl() })
                GpuiYouTubeRoute.PAGE else null
        }
        "/playlist" -> if (query?.startsWith("list=") == true &&
            youtubeSelectionId("playlist", query.substringAfter('='))) GpuiYouTubeRoute.PAGE else null
        else -> if (query == null && (path.matches(Regex("/channel/UC[A-Za-z0-9_-]{22}")) ||
            path.startsWith("/@") && publicHandle(path.drop(2)))) GpuiYouTubeRoute.PAGE else null
    }
}.getOrNull()

internal fun gpuiYouTubeCatalog(url: String, service: String): Boolean = runCatching {
    val prefix = "$service/Bluefin/Public/YouTube/Catalog/"
    if (url.length > 2048 || !url.startsWith(prefix) || !catalogPublicHttps(url)) return false
    val uri = URI(url)
    val query = uri.rawQuery
    if (query != null && !query.matches(Regex("cursor=[a-f0-9]{32}"))) return false
    val key = uri.rawPath.removePrefix("/Bluefin/Public/YouTube/Catalog/")
    val id = key.substringAfter('/', "")
    when (key.substringBefore('/')) {
        "channel" -> id.matches(Regex("UC[A-Za-z0-9_-]{22}"))
        "playlist" -> youtubeSelectionId("playlist", id)
        "handle" -> publicHandle(id)
        else -> false
    }
}.getOrDefault(false)

/** Guest fallback for packages with no public metadata service. Only the
 * reviewed channels used by bluefin_catalog::youtube_feed can be fetched.
 * No WebView-supplied input, account session or credential enters the request.
 */
internal object GpuiYouTubeHighlights {
    private val feeds = listOf(
        "Science & space" to "UCLA_DiR1FfKNvjuUpBHmylQ", "Science & space" to "UCHnyfMqiRRG1u-2MsSQLbXA",
        "Learning" to "UCsooa4yRKGN_zEE8iknghZA", "Learning" to "UCX6b17PVsYBQ0ip5gyeme-Q",
        "Technology" to "UCBJycsmduvYEL83R_U4JriQ", "Technology" to "UC8butISFwT-Wl7EV0hUK0BQ",
        "Nature & documentaries" to "UCwmZiChSryoWQCZMIQezgTg", "Nature & documentaries" to "UCW39zufHfsuGgpLviKh297Q",
        "Music" to "UC4eYXhJI4-7wSWc8UNRwD4A", "Music" to "UC3I2GFN_F8WudD_2jUZbojA",
        "Sports" to "UCWJ2lWNubArHWmf3FIHbfcQ", "Sports" to "UCDVYQ4Zhbm3S2dlz7P1GBDg",
        "Food & cooking" to "UCJFp8uSYCjXOMnkUyb3CQ3Q", "Food & cooking" to "UCbpMy0Fg74eXXkvxJrtEn3w",
        "Arts & creativity" to "UCj1VqrHhDte54oLgPG4xpuQ", "Podcasts" to "UCzQUP1qoWDoEbmsQxvdjxgQ"
    )
    private const val limit = 1_048_576
    private val lock = Mutex()
    private var cached = "[]"
    private var expires = 0L

    suspend fun read(): String = lock.withLock {
        val now = android.os.SystemClock.elapsedRealtime()
        if (now < expires) return@withLock cached
        val deadline = now + 7000
        val pages = mutableListOf<List<JSONObject>>()
        for (batch in feeds.chunked(4)) {
            currentCoroutineContext().ensureActive()
            if (android.os.SystemClock.elapsedRealtime() >= deadline) break
            pages.addAll(coroutineScope {
                batch.map { (topic, channel) ->
                    async(Dispatchers.IO) { load(topic, channel, deadline) }
                }.awaitAll()
            })
        }
        val rows = JSONArray()
        for (index in 0 until 15) for (page in pages) page.getOrNull(index)?.let { rows.put(it) }
        cached = rows.toString().takeIf { it.toByteArray().size <= limit } ?: "[]"
        expires = android.os.SystemClock.elapsedRealtime() + if (cached == "[]") 30_000 else 300_000
        cached
    }

    private fun load(topic: String, channel: String, deadline: Long): List<JSONObject> = try {
        val connection = URL("https://www.youtube.com/feeds/videos.xml?channel_id=$channel").openConnection() as HttpsURLConnection
        try {
            connection.instanceFollowRedirects = false
            connection.useCaches = false
            connection.connectTimeout = 2000
            connection.readTimeout = 2000
            check(connection.responseCode == 200 && connection.contentLengthLong <= limit)
            val data = ByteArrayOutputStream()
            connection.inputStream.use { stream ->
                val buffer = ByteArray(16_384)
                while (true) {
                    check(android.os.SystemClock.elapsedRealtime() < deadline)
                    val count = stream.read(buffer)
                    if (count < 0) break
                    check(count <= limit - data.size())
                    data.write(buffer, 0, count)
                }
            }
            parse(topic, channel, data.toByteArray())
        } finally {
            connection.disconnect()
        }
    } catch (_: Exception) { emptyList() }

    internal fun parse(topic: String, channel: String, bytes: ByteArray): List<JSONObject> {
        if (bytes.size > limit) return emptyList()
        val xml = bytes.toString(Charsets.UTF_8)
        if ("<!DOCTYPE" in xml || "<!ENTITY" in xml) return emptyList()
        val reader = DocumentBuilderFactory.newInstance().apply { isNamespaceAware = true }.newDocumentBuilder()
        reader.setEntityResolver { _, _ -> throw SAXException("External entities are not supported") }
        val feed = reader.parse(InputSource(StringReader(xml)))
        val atom = "http://www.w3.org/2005/Atom"
        val yt = "http://www.youtube.com/xml/schemas/2015"
        val entries = feed.getElementsByTagNameNS(atom, "entry")
        val seen = hashSetOf<String>()
        fun Element.field(ns: String, key: String) = getElementsByTagNameNS(ns, key)
            .item(0)?.textContent?.trim().orEmpty()
        return (0 until minOf(15, entries.length)).mapNotNull { index ->
            val entry = entries.item(index) as Element
            val id = entry.field(yt, "videoId")
            val title = entry.field(atom, "title")
            val author = entry.field(atom, "name")
            if (entry.field(yt, "channelId") != channel || !youtubeVideoId(id) ||
                listOf(title, author).any { it.toByteArray().size !in 1..512 || it.any(Char::isISOControl) } ||
                !seen.add(id)) null
            else JSONObject().put("topic", topic).put("id", id).put("title", title).put("channel", author)
        }
    }
}
