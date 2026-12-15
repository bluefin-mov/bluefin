package org.bluefin.android

import java.time.Instant
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class LibraryBroadcastTest {
    @Test fun onlyCurrentGuideMatchesPlayAndExpiredOrDuplicateSlotsAreExcluded() {
        val now = Instant.parse("2026-12-15T15:00:00Z")
        fun row(id: String, offset: Long) = """{"channel_id":"$id","channel_name":"Local",
            "title":"Hockey","kind":"ON_NOW","start":"${now.plusSeconds(offset)}",
            "end":"${now.plusSeconds(offset + 3600)}"}"""
        val feed = JSONObject("""{"games":[${row("a", 0)},${row("b", 60)},${row("c", -3600)}],
            "local_broadcasts":[${row("a", 0)},${row("bad/id", 0)}]}""")
        val games = libraryBroadcasts(feed, now)
        assertEquals(listOf("a", "b"), games.map { it.channel.id })
        assertTrue(games.first().matches("hockey"))
        assertTrue(games.first().matches("local"))
        assertTrue(games.first().airing(now))
        assertFalse(games.first().airing(now.plusSeconds(3600)))
        assertFalse(games.last().airing(now))
    }

    @Test fun musicAndMoviesHaveSeparateHomeShelves() {
        val song = LibraryItem("1", "Track", "Audio")
        val movie = LibraryItem("2", "Movie", "Movie")
        val shelves = latestShelves(listOf(song, movie, song))
        assertEquals(listOf("Recently added music", "Recently added movies"), shelves.map { it.title })
        assertEquals(listOf(song), shelves.first().items)
    }
}
