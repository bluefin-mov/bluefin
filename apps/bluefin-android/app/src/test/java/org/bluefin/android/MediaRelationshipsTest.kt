package org.bluefin.android

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.yield
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class MediaRelationshipsTest {
    private val owner = Account("https://library.example", "account", "", "device", "own-session")
    private fun media(id: String, type: String, name: String = id) = JSONObject().put("Id", id).put("Type", type).put("Name", name)
    private fun page(items: List<JSONObject>, total: Int = items.size) =
        JSONObject().put("Items", JSONArray(items)).put("TotalRecordCount", total)
    private fun reference(id: Int = 7) = JSONObject().put("id", JSONObject().put("kind", "tmdbCollection").put("value", id)).put("title", "Film series")
    private fun film(id: Int, title: String = "Same title") =
        JSONObject().put("id", JSONObject().put("kind", "tmdbMovie").put("value", id)).put("title", title)
    private fun catalog(rows: List<JSONObject>, total: Int = rows.size, next: Int? = null, id: Int = 7) =
        JSONObject().put("collection", reference(id)).put("results", JSONArray(rows)).put("totalResults", total)
            .put("nextStartIndex", next ?: JSONObject.NULL).put("sources", JSONArray())

    @Test fun episodeUsesCanonicalSeriesAndOrphanNeverUsesSeasonAsSeries() = runBlocking {
        val inputs = mutableListOf<String>()
        var orphan = false
        val loader = MediaRelationshipLoader({ owner }) { captured, op, fields ->
            assertEquals(owner, captured); assertEquals("seriesRelationship", op)
            inputs += fields.getString("itemId")
            JSONObject().put("Series", if (orphan) JSONObject.NULL else media("canonical", "Series"))
        }
        val item = LibraryItem.parse(media("episode", "Episode").put("SeriesId", "stale").put("ParentId", "season").put("SeasonId", "season"))
        assertEquals("season", item.seasonId)
        loader.load(item)
        assertEquals("canonical", loader.progress.value.series?.id)
        orphan = true; loader.load(item.copy(id = "orphan"))
        assertNull(loader.progress.value.series)
        assertTrue(loader.progress.value.seriesResolved)
        assertEquals(listOf("episode", "orphan"), inputs)
    }

    @Test fun accountChangeAndReplacedItemCannotPublishOldRelationship() = runBlocking {
        var active = owner
        val loader = MediaRelationshipLoader({ active }) { _, _, _ ->
            active = owner.copy(userId = "another-account")
            JSONObject().put("Series", media("private-series", "Series"))
        }
        try { loader.load(LibraryItem("episode", "Episode", "Episode")); fail("Changed account accepted") }
        catch (_: CancellationException) {}
        assertNull(loader.progress.value.series)

        active = owner
        val entered = CompletableDeferred<Unit>(); val release = CompletableDeferred<Unit>()
        val replace = MediaRelationshipLoader({ active }) { _, _, fields ->
            if (fields.getString("itemId") == "old") { entered.complete(Unit); release.await() }
            JSONObject().put("Series", media(fields.getString("itemId") + "-series", "Series"))
        }
        val old = async { replace.load(LibraryItem("old", "Old", "Episode")) }
        entered.await()
        replace.load(LibraryItem("new", "New", "Episode"))
        release.complete(Unit)
        try { old.await(); fail("Replaced selection accepted") } catch (_: CancellationException) {}
        assertEquals("new", replace.progress.value.itemId)
        assertEquals("new-series", replace.progress.value.series?.id)
    }

    @Test fun collectionPaginationUsesConsumedRowsAndPreservesAllMemberships() = runBlocking {
        val offsets = mutableListOf<Int>()
        val loader = MediaRelationshipLoader({ owner }) { _, op, fields ->
            when (op) {
                "itemCollections" -> {
                    offsets += fields.getInt("startIndex")
                    if (offsets.size == 1) page(listOf(media("first", "BoxSet"), media("first", "BoxSet")), 3)
                    else page(listOf(media("second", "BoxSet")), 3)
                }
                "movieFranchise" -> JSONObject().put("Collection", JSONObject.NULL)
                "collectionMovies" -> {
                    assertEquals("first", fields.getString("collectionId"))
                    assertEquals("current", fields.getString("excludeItemId"))
                    page(listOf(media("other", "Movie")))
                }
                else -> error("Unexpected operation $op")
            }
        }
        loader.load(LibraryItem("current", "Current", "Movie"))
        assertEquals(listOf("first"), loader.progress.value.collections.map { it.id })
        assertEquals("other", loader.progress.value.otherFilms.single().id)
        loader.moreCollections()
        assertEquals(listOf(0, 2), offsets)
        assertEquals(listOf("first", "second"), loader.progress.value.collections.map { it.id })
        assertEquals(3, loader.progress.value.collectionsNext)
    }

    @Test fun providerFranchiseWithoutBoxSetKeepsCatalogSeparateAndMatchesExactIds() = runBlocking {
        val offsets = mutableListOf<Int>()
        val loader = MediaRelationshipLoader({ owner }) { _, op, fields ->
            when (op) {
                "itemCollections" -> page(emptyList())
                "movieFranchise" -> JSONObject().put("Collection", reference())
                "movieFranchiseLibrary" -> {
                    assertEquals("7", fields.getString("collectionId")); assertEquals("current", fields.getString("excludeItemId"))
                    page(listOf(media("owned-other", "Movie")))
                }
                "movieFranchiseCatalog" -> {
                    offsets += fields.getInt("startIndex")
                    if (offsets.size == 1) catalog(listOf(film(10), film(20)), 3, 2)
                    else catalog(listOf(film(30)), 3)
                }
                else -> error("Unexpected operation $op")
            }
        }
        loader.load(LibraryItem("current", "Same title", "Movie",
            catalogIdentity = CatalogIdentity("movie", listOf(CatalogIdentifier("tmdb", "10")))))
        assertTrue(loader.progress.value.collections.isEmpty())
        assertEquals(listOf("owned-other"), loader.progress.value.otherFilms.map { it.id })
        assertEquals(listOf("20"), loader.progress.value.catalogFilms.map { it.identity.ids.single().id })
        loader.moreCatalog()
        assertEquals(listOf(0, 2), offsets)
        assertEquals(listOf("20", "30"), loader.progress.value.catalogFilms.map { it.identity.ids.single().id })
        assertNull(loader.progress.value.catalogNext)
    }

    @Test fun canonicalSeasonAndMoviePagesRetainOrderAndFullCursor() {
        val seasons = RelationshipPage("seriesSeasons", "series", "Show", seriesId = "series")
        assertEquals("series", seasons.fields(50).getString("seriesId"))
        assertFalse(seasons.fields(0).has("parentId"))
        val episodes = RelationshipPage("seriesEpisodes", "series", "Season", seriesId = "series", seasonId = "season")
        assertEquals("season", episodes.fields(50).getString("seasonId"))
        val first = RelationshipItems.parse(page((0 until 50).map { media("episode-$it", "Episode") }, 51), 0, "Episode")
        val last = RelationshipItems.parse(page(listOf(media("episode-50", "Episode")), 51), first.next, "Episode")
        assertEquals(51, last.next)
        assertEquals("episode-0", first.items.first().id)
        val order = RelationshipItems.parse(page(listOf(media("specials", "Season"), media("season-one", "Season"))), 0, "Season")
        assertEquals(listOf("specials", "season-one"), order.items.map { it.id })
        val removed = RelationshipItems.parse(page(emptyList(), 1), 50, "Movie")
        assertTrue(removed.next >= removed.total)
    }

    @Test fun changedFranchiseAndIncompletePagesBecomeVisibleFailures() = runBlocking {
        val loader = MediaRelationshipLoader({ owner }) { _, op, _ ->
            when (op) {
                "itemCollections" -> page(emptyList())
                "movieFranchise" -> JSONObject().put("Collection", reference())
                "movieFranchiseLibrary" -> page(emptyList())
                "movieFranchiseCatalog" -> catalog(listOf(film(20)), id = 8)
                else -> error("Unexpected operation")
            }
        }
        loader.load(LibraryItem("current", "Current", "Movie"))
        assertTrue(loader.progress.value.catalogFilms.isEmpty())
        assertNotNull(loader.progress.value.error)
        assertFalse(loader.progress.value.loading)
        try { RelationshipItems.parse(page(emptyList(), 20), 0, "Movie"); fail("Incomplete page accepted") }
        catch (_: IllegalArgumentException) {}
    }

    @Test fun collectionFailureDoesNotDiscardAnExactProviderFranchise() = runBlocking {
        val loader = MediaRelationshipLoader({ owner }) { _, op, _ ->
            when (op) {
                "itemCollections" -> error("Collection endpoint temporarily unavailable")
                "movieFranchise" -> JSONObject().put("Collection", reference())
                "movieFranchiseLibrary" -> page(emptyList())
                "movieFranchiseCatalog" -> catalog(listOf(film(20)))
                else -> error("Unexpected operation")
            }
        }
        loader.load(LibraryItem("current", "Current", "Movie"))
        assertEquals("7", loader.progress.value.franchise?.id)
        assertEquals(1, loader.progress.value.catalogFilms.size)
        assertNotNull(loader.progress.value.error)
    }
}
