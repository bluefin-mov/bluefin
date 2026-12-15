package org.bluefin.android

import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import org.json.JSONObject

/** A guide match belongs to the connected library. A public score alone never identifies a channel. */
internal data class LibraryBroadcast(val title: String, val channel: LibraryItem, val start: Instant, val end: Instant) {
    val key get() = channel.id + "/" + start
    fun airing(now: Instant) = start <= now && now < end
    fun matches(term: String) = title.contains(term, true) || channel.name.contains(term, true)
    fun timeLabel() = DateTimeFormatter.ofLocalizedDateTime(FormatStyle.SHORT)
        .withZone(ZoneId.systemDefault()).format(start)
}

internal fun libraryBroadcasts(feed: JSONObject, now: Instant): List<LibraryBroadcast> {
    fun JSONObject.text(key: String) = if (isNull(key)) null else optString(key).trim().ifEmpty { null }
    fun JSONObject.time(key: String) = (text("native_" + key) ?: text(key))?.let {
        runCatching { Instant.parse(it) }.getOrNull()
    }
    return listOf("games", "local_broadcasts").flatMap { key ->
        val rows = feed.optJSONArray(key)
        (0 until minOf(rows?.length() ?: 0, 200)).mapNotNull { rows?.optJSONObject(it) }
    }.mapNotNull { row ->
        val event = row.optJSONObject("event")
        if (row.text("kind") !in setOf("LIVE", "ON_NOW", "UPCOMING") ||
            event?.text("state")?.uppercase() in setOf("FINAL", "POST", "FINISHED", "COMPLETED", "CANCELED", "CANCELLED", "POSTPONED"))
            return@mapNotNull null
        val id = row.text("channel_id")?.takeIf { it.matches(Regex("[A-Za-z0-9-]{1,128}")) } ?: return@mapNotNull null
        val start = row.time("start") ?: return@mapNotNull null
        val end = row.time("end")?.takeIf { it > start && it > now } ?: return@mapNotNull null
        val title = event?.text("name") ?: row.text("title") ?: row.text("native_title") ?: return@mapNotNull null
        LibraryBroadcast(title, LibraryItem(id, row.text("channel_name") ?: "Live TV", "TvChannel", title), start, end)
    }.distinctBy { it.key }.sortedBy { it.start }
}

internal fun latestShelves(items: List<LibraryItem>) = items.distinctBy { it.id }.groupBy {
    when (it.type) {
        "Movie" -> "Recently added movies"
        "Series", "Episode", "Season" -> "Recently added shows"
        "Audio", "MusicAlbum", "MusicArtist", "Playlist" -> "Recently added music"
        "MusicVideo" -> "Music videos"
        else -> "More from your library"
    }
}.map { (title, entries) -> HomeShelf(title, entries) }
