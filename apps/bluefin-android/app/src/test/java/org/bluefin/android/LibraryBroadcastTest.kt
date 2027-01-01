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

    @Test fun sportsWatchRequiresExplicitCurrentBoundedVerification() {
        val now = Instant.parse("2026-12-15T15:00:00Z")
        val valid = LibraryBroadcast("Harbor at Summit", LibraryItem("a", "Example OTA", "TvChannel"),
            now.minusSeconds(60), now.plusSeconds(3600), true, now.epochSecond + 120, "LIVE")
        assertTrue(valid.canWatch(now))
        assertTrue(valid.copy(kind = "ON_NOW").canWatch(now))
        val row = JSONObject().put("kind", "ON_NOW").put("channel_id", "ota")
            .put("channel_name", "Example OTA").put("native_title", "Harbor at Summit")
            .put("native_start", now.minusSeconds(60).toString()).put("native_end", now.plusSeconds(3600).toString())
            .put("playback_verified", true).put("verified_until", now.epochSecond + 120)
        assertTrue(libraryBroadcasts(JSONObject().put("local_broadcasts", org.json.JSONArray().put(row)), now).single().canWatch(now))
        for (entry in listOf(valid.copy(playbackVerified = false), valid.copy(verifiedUntil = null),
            valid.copy(verifiedUntil = now.epochSecond), valid.copy(verifiedUntil = now.epochSecond + 181),
            valid.copy(kind = "UPCOMING"), valid.copy(kind = "UNKNOWN"),
            valid.copy(signalState = "pending"), valid.copy(signalState = "unavailable"),
            valid.copy(title = "Checking for signal"), valid.copy(start = now.plusSeconds(1)))) {
            assertFalse(entry.canWatch(now))
        }
        assertFalse(valid.canWatch(now.plusSeconds(120)))
        assertTrue(valid.copy(channel = valid.channel.copy(name = "Example upstream")).canWatch(now))
    }

    @Test fun musicAndMoviesHaveSeparateHomeShelves() {
        val song = LibraryItem("1", "Track", "Audio")
        val movie = LibraryItem("2", "Movie", "Movie")
        val shelves = latestShelves(listOf(song, movie, song))
        assertEquals(listOf("Recently added music", "Recently added movies"), shelves.map { it.title })
        assertEquals(listOf(song), shelves.first().items)
    }
}
