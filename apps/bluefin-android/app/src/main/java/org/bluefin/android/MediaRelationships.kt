package org.bluefin.android

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import org.json.JSONObject

/** Every route uses a canonical server relationship, never a title or a season's ParentId. */
data class RelationshipPage(
    val operation: String, val id: String, val title: String,
    val seriesId: String? = null, val seasonId: String? = null, val excludeItemId: String? = null
) {
    fun fields(start: Int) = JSONObject().put("startIndex", start).put("limit", 50).apply {
        when (operation) {
            "seriesSeasons", "seriesEpisodes" -> {
                put("seriesId", seriesId ?: id)
                seasonId?.let { put("seasonId", it) }
            }
            "collectionMovies", "movieFranchiseLibrary" -> {
                put("collectionId", id)
                excludeItemId?.let { put("excludeItemId", it) }
            }
            else -> error("Unsupported relationship page")
        }
    }
    val expectedType get() = if (operation == "seriesSeasons") "Season"
        else if (operation == "seriesEpisodes") "Episode" else "Movie"
}

internal data class RelationshipItems(val items: List<LibraryItem>, val next: Int, val total: Int) {
    companion object {
        fun parse(value: JSONObject, start: Int, type: String): RelationshipItems {
            val items = value.items()
            require(items.all { it.type == type }) { "The library returned a different relationship." }
            val next = Math.addExact(start, items.size)
            val total = value.optInt("TotalRecordCount", next)
            require(total >= 0 && (if (items.isEmpty()) start >= total else next <= total)) { "The library returned an incomplete relationship page." }
            return RelationshipItems(items, next, total)
        }
    }
}

data class MovieFranchise(val id: String, val title: String) {
    companion object {
        fun parse(value: JSONObject): MovieFranchise {
            val key = value.getJSONObject("id")
            val id = (key.opt("value") ?: error("Missing collection identity")).toString()
            require(key.optString("kind") == "tmdbCollection" && id.matches(Regex("[1-9][0-9]{0,14}")))
            val title = value.getString("title")
            require(title.isNotBlank() && title.length <= 256 && title.none(Char::isISOControl))
            return MovieFranchise(id, title)
        }
    }
}

/** Public catalog metadata cannot be converted to a playable LibraryItem. */
data class FranchiseFilm(val identity: CatalogIdentity, val title: String, val summary: String, val year: Int?) {
    companion object {
        fun parse(value: JSONObject): FranchiseFilm {
            val id = value.getJSONObject("id")
            val exact = (id.opt("value") ?: error("Missing movie identity")).toString()
            require(id.optString("kind") == "tmdbMovie" && exact.matches(Regex("[1-9][0-9]{0,14}")))
            val title = value.getString("title")
            require(title.isNotBlank() && title.length <= 256 && title.none(Char::isISOControl))
            return FranchiseFilm(CatalogIdentity("movie", listOf(CatalogIdentifier("tmdb", exact))), title,
                (value.opt("summary") as? String).orEmpty(), (value.opt("year") as? Number)?.toInt())
        }
    }
}

data class DetailRelationships(
    val itemId: String? = null, val loading: Boolean = false, val series: LibraryItem? = null,
    val seriesResolved: Boolean = false, val collections: List<LibraryItem> = emptyList(),
    val collectionsNext: Int = 0, val collectionsTotal: Int = 0,
    val franchise: MovieFranchise? = null, val otherFilms: List<LibraryItem> = emptyList(),
    val filmsPage: RelationshipPage? = null, val filmsTotal: Int = 0,
    val catalogFilms: List<FranchiseFilm> = emptyList(), val catalogNext: Int? = null,
    val catalogSources: List<CatalogSource> = emptyList(), val error: String? = null
)

/** Captures the original account and item for every request and rejects stale replies before publication. */
internal class MediaRelationshipLoader(
    private val account: () -> Account?,
    private val request: suspend (Account, String, JSONObject) -> JSONObject
) {
    private val state = MutableStateFlow(DetailRelationships())
    val progress: StateFlow<DetailRelationships> = state
    private var revision = 0L
    private var owner: Account? = null
    private var item: LibraryItem? = null

    fun clear() {
        ++revision; owner = null; item = null; state.value = DetailRelationships()
    }

    private fun valid(stamp: Long, captured: Account): Boolean = revision == stamp && account() == captured
    private suspend fun call(stamp: Long, captured: Account, op: String, fields: JSONObject): JSONObject {
        if (!valid(stamp, captured)) throw CancellationException("Relationship selection changed")
        val reply = request(captured, op, fields)
        if (!valid(stamp, captured)) throw CancellationException("Relationship selection changed")
        return reply
    }

    private suspend fun attempt(stamp: Long, captured: Account, label: String, block: suspend () -> Unit) {
        try { block() }
        catch (cancelled: CancellationException) { throw cancelled }
        catch (_: Exception) { if (valid(stamp, captured)) state.value = state.value.copy(error = label) }
    }

    suspend fun load(selected: LibraryItem) {
        clear()
        val captured = account() ?: return
        if (selected.type !in setOf("Episode", "Season", "Movie")) return
        owner = captured; item = selected
        val stamp = revision
        state.value = DetailRelationships(itemId = selected.id, loading = true)
        try {
            if (selected.type in setOf("Episode", "Season")) {
                attempt(stamp, captured, "The full series could not load. Try again.") {
                    val value = call(stamp, captured, "seriesRelationship", JSONObject().put("itemId", selected.id))
                    val series = value.optJSONObject("Series")?.let(LibraryItem::parse)
                    require(series == null || series.type == "Series")
                    state.value = state.value.copy(series = series, seriesResolved = true)
                }
                return
            }
            attempt(stamp, captured, "Collections could not load. Try again.") { collections(stamp, captured, 0) }
            attempt(stamp, captured, "Film-series details could not load. Try again.") {
                val value = call(stamp, captured, "movieFranchise", JSONObject().put("itemId", selected.id))
                state.value = state.value.copy(franchise = value.optJSONObject("Collection")?.let(MovieFranchise::parse))
            }
            val franchise = state.value.franchise
            val firstCollection = state.value.collections.firstOrNull()
            val page = franchise?.let { RelationshipPage("movieFranchiseLibrary", it.id, it.title, excludeItemId = selected.id) }
                ?: firstCollection?.let { RelationshipPage("collectionMovies", it.id, it.name, excludeItemId = selected.id) }
            if (page != null) {
                state.value = state.value.copy(filmsPage = page)
                attempt(stamp, captured, "Other films in your library could not load. Try again.") {
                    val result = RelationshipItems.parse(call(stamp, captured, page.operation, page.fields(0)), 0, "Movie")
                    state.value = state.value.copy(otherFilms = result.items.filterNot { it.id == selected.id }.distinctBy { it.id },
                        filmsTotal = result.total)
                }
            }
            if (franchise != null) attempt(stamp, captured, "The film-series catalog could not load. Try again.") {
                catalog(stamp, captured, franchise, 0)
            }
        } finally {
            if (valid(stamp, captured)) state.value = state.value.copy(loading = false)
        }
    }

    private suspend fun collections(stamp: Long, captured: Account, start: Int) {
        val selected = checkNotNull(item)
        val value = call(stamp, captured, "itemCollections",
            JSONObject().put("itemId", selected.id).put("startIndex", start).put("limit", 50))
        val page = RelationshipItems.parse(value, start, "BoxSet")
        state.value = state.value.copy(collections = (if (start == 0) page.items else state.value.collections + page.items).distinctBy { it.id },
            collectionsNext = page.next, collectionsTotal = page.total)
    }

    suspend fun moreCollections() {
        val captured = owner ?: return
        val stamp = revision; val current = state.value
        if (current.loading || current.collectionsNext >= current.collectionsTotal || !valid(stamp, captured)) return
        state.value = current.copy(loading = true, error = null)
        try { attempt(stamp, captured, "More collections could not load. Try again.") { collections(stamp, captured, current.collectionsNext) } }
        finally { if (valid(stamp, captured)) state.value = state.value.copy(loading = false) }
    }

    private suspend fun catalog(stamp: Long, captured: Account, franchise: MovieFranchise, start: Int) {
        val value = call(stamp, captured, "movieFranchiseCatalog",
            JSONObject().put("collectionId", franchise.id).put("startIndex", start).put("limit", 50))
        val returned = MovieFranchise.parse(value.getJSONObject("collection"))
        require(returned.id == franchise.id) { "The film series changed." }
        val raw = value.getJSONArray("results")
        val films = (0 until raw.length()).map { FranchiseFilm.parse(raw.getJSONObject(it)) }
        val total = value.getInt("totalResults")
        val next = (value.opt("nextStartIndex") as? Number)?.toInt()
        val end = Math.addExact(start, films.size)
        require(total in 0..4096 && end <= total && (films.isNotEmpty() || start >= total) &&
            next == end.takeIf { it < total }) { "The film-series page is incomplete." }
        val sources = value.optJSONArray("sources")
        val same = item?.catalogIdentity
        state.value = state.value.copy(franchise = returned,
            catalogFilms = ((if (start == 0) emptyList() else state.value.catalogFilms) +
                films.filterNot { same != null && it.identity.matches(same) }).distinctBy { it.identity.key },
            catalogNext = next,
            catalogSources = sources?.let { (0 until it.length()).map { n -> CatalogSource.parse(it.getJSONObject(n)) } }.orEmpty())
    }

    suspend fun moreCatalog() {
        val captured = owner ?: return
        val stamp = revision; val current = state.value
        val franchise = current.franchise ?: return
        val start = current.catalogNext ?: return
        if (current.loading || !valid(stamp, captured)) return
        state.value = current.copy(loading = true, error = null)
        try { attempt(stamp, captured, "More film-series entries could not load. Try again.") { catalog(stamp, captured, franchise, start) } }
        finally { if (valid(stamp, captured)) state.value = state.value.copy(loading = false) }
    }
}
