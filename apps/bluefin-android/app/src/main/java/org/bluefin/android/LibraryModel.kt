package org.bluefin.android

import android.app.Application
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import org.json.JSONArray
import java.util.UUID
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.collect
import org.json.JSONObject

class LibraryModel(application: Application) : AndroidViewModel(application) {
    val core = BluefinRuntime.core(application)
    var demo by mutableStateOf(false); private set
    var section by mutableStateOf("Home"); private set
    var rows by mutableStateOf<List<LibraryItem>>(emptyList()); private set
    var selected by mutableStateOf<LibraryItem?>(null); private set
    var queue by mutableStateOf<List<LibraryItem>>(emptyList()); private set
    var error by mutableStateOf<String?>(null); private set
    var busy by mutableStateOf(false); private set
    var cleanupPending by mutableStateOf(core.cleanupPending); private set
    var cleanupMessage by mutableStateOf(core.cleanupMessage); private set
    var total by mutableStateOf(0); private set
    var query by mutableStateOf(""); private set
    var guide by mutableStateOf<List<String>>(emptyList()); private set
    var downloads by mutableStateOf<List<String>>(emptyList()); private set
    var homeShelves by mutableStateOf<List<HomeShelf>>(emptyList()); private set
    var homeLibraryUnavailable by mutableStateOf(false); private set
    internal var sportsListings by mutableStateOf<List<LibraryBroadcast>>(emptyList()); private set
    var searchFilters by mutableStateOf(MediaSearchFilters()); private set
    var searchFacets by mutableStateOf(MediaSearchFacets()); private set
    var facetsMessage by mutableStateOf<String?>(null); private set
    private var facetsOwner: Account? = null
    private var nextIndex = 0
    private var homeHistoryGeneration: Long? = null
    fun pinIroh(peer: String, address: String) {
        val owner = core.account ?: return
        // Explicit user-provided pin only. Native core performs endpoint/address and handshake validation.
        if (!peer.matches(Regex("[0-9a-fA-F]{64}")) || address.length !in 3..128 || address.any { it.isWhitespace() }) {
            error = "Enter the verified 64-digit peer ID and numeric IP:port."; return
        }
        core.pinPlaybackRoute(owner, peer, address)
        error = "Pinned route selected. Native validation occurs on playback; failures do not fall back."
    }
    fun clearIroh() = core.clearPinnedPlaybackRoute()
    fun irohConfig(): JSONObject? = core.pinnedPlaybackRoute(core.account)
    private var generation = 0
    private var job: Job? = null
    private var relationshipJob: Job? = null
    private val relationshipLoader = MediaRelationshipLoader({ core.account }) { owner, op, fields -> core.callOwned(owner, op, fields) }
    val relationships = relationshipLoader.progress
    private var relationshipPage: RelationshipPage? = null
    private var parentId: String? = null
    private var artistId: String? = null
    private data class Shelf(
        val section: String, val search: String, val parent: String?,
        val items: List<LibraryItem>, val total: Int, val selected: LibraryItem?, val nextIndex: Int,
        val artist: String?, val relationship: RelationshipPage?
    )
    private val previousShelves = ArrayDeque<Shelf>()
    val canGoBack: Boolean get() = selected != null || parentId != null || section != "Home"
    val unifiedMusicRoot: Boolean get() = section == "Music" && selected == null && parentId == null && artistId == null
    private var localMusic: AndroidMusicLibrary? = null
    internal fun localMusicLibrary(): AndroidMusicLibrary {
        val owner = checkNotNull(core.account)
        localMusic?.takeIf { it.owner == owner }?.let { return it }
        localMusic?.retire()
        return AndroidMusicLibrary(core, owner, viewModelScope).also { localMusic = it }
    }
    init {
        viewModelScope.launch {
            var observed = core.account
            core.meshRecoveryOwner.collect { owner ->
                if (owner == observed) return@collect
                observed = owner
                job?.cancel(); relationshipJob?.cancel(); relationshipLoader.clear(); ++generation
                retireLocalMusic(); previousShelves.clear(); selected = null; rows = emptyList()
                queue = emptyList(); guide = emptyList(); downloads = emptyList(); homeShelves = emptyList()
                sportsListings = emptyList(); Artwork.clear()
                cleanupPending = core.cleanupPending; cleanupMessage = core.cleanupMessage
                if (owner != null) accountReady {} else { busy = false; homeLibraryUnavailable = false }
            }
        }
    }
    private fun retireLocalMusic() { localMusic?.retire(); localMusic = null }
    override fun onCleared() { relationshipLoader.clear(); retireLocalMusic(); super.onCleared() }

    fun openSection(name: String) {
        if (name == "Search") {
            searchFilters = MediaSearchFilters()
            loadSearchFacets()
        }
        if ((core.account == null || homeLibraryUnavailable) && !demo &&
            name in setOf("Movies", "TV Shows", "Music")) {
            searchFilters = MediaSearchFilters(scope = when (name) {
                "Movies" -> MediaSearchScope.MOVIES
                "TV Shows" -> MediaSearchScope.SHOWS
                else -> MediaSearchScope.MUSIC
            })
        }
        previousShelves.clear()
        browse(name)
    }
    fun refine(filters: MediaSearchFilters) {
        searchFilters = filters
        if (query.isNotBlank()) {
            val destination = if ((core.account == null || homeLibraryUnavailable) && !demo &&
                section in setOf("Movies", "TV Shows", "Music")) section else "Search"
            browse(destination, query)
        }
    }
    private fun loadSearchFacets() {
        val owner = core.account ?: return
        if (homeLibraryUnavailable || facetsOwner == owner) return
        facetsMessage = null
        viewModelScope.launch {
            try {
                val facets = MediaSearchFacets.parse(core.callOwned(owner, "searchFilters"))
                if (core.account == owner) {
                    searchFacets = facets; facetsOwner = owner
                    if (facets.truncated) facetsMessage = "More studios or collections exist on this server. Search still covers the full catalog."
                }
            } catch (e: CancellationException) { throw e }
            catch (_: Exception) { if (core.account == owner) facetsMessage = "Server refinements could not load. Media-type search is available." }
        }
    }
    fun submitSearch(term: String) {
        val query = term.trim().take(128)
        val destination = if ((core.account == null || homeLibraryUnavailable) && !demo &&
            section in setOf("Movies", "TV Shows", "Music")) section else "Search"
        browse(destination, query)
        if (homeLibraryUnavailable) return
        val owner = core.account ?: return
        val version = homeHistoryGeneration ?: return
        if (query.isEmpty()) return
        val event = JSONObject().put("eventId", UUID.randomUUID().toString())
            .put("query", query).put("generation", version).put("occurredAtUnixMs", System.currentTimeMillis())
        viewModelScope.launch {
            try { core.callOwned(owner, "homeSearchRecord", JSONObject().put("event", event)) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { /* Search remains usable if history is unavailable. */ }
        }
    }

    fun goBack() {
        if (selected != null) {
            select(null)
            error = null
            return
        }
        val previous = previousShelves.removeLastOrNull()
        if (previous == null) {
            openSection("Home")
            return
        }
        job?.cancel()
        ++generation
        busy = false
        error = null
        section = previous.section
        query = previous.search
        parentId = previous.parent
        artistId = previous.artist
        relationshipPage = previous.relationship
        rows = previous.items
        total = previous.total
        nextIndex = previous.nextIndex
        select(previous.selected)
    }
    fun message(text: String) {
        error = text; cleanupPending = core.cleanupPending; cleanupMessage = core.cleanupMessage
        if (cleanupPending && core.account == null) demo = false
    }
    fun add(item: LibraryItem) { if (item.playable && queue.size < 200) queue = queue + item }
    fun remove(index: Int) { queue = queue.filterIndexed { i, _ -> i != index } }
    fun select(item: LibraryItem?) {
        selected = item; guide = emptyList()
        relationshipJob?.cancel(); relationshipLoader.clear()
        if (item != null && !demo) relationshipJob = viewModelScope.launch { relationshipLoader.load(item) }
        if (item?.type == "TvChannel") {
            if (demo) guide = listOf("First light · synthetic program, no broadcast")
            else {
                val epoch = generation
                viewModelScope.launch {
                    runCatching { core.call("livePrograms", JSONObject().put("channelIds", org.json.JSONArray().put(item.id)).put("isAiring", true)) }
                        .onSuccess { v -> if (epoch == generation && selected?.id == item.id) {
                            val a = v.optJSONArray("Items")
                            guide = if (a == null) emptyList() else (0 until a.length()).map {
                                val program = a.getJSONObject(it); "${program.optString("Name")} · ${program.optString("StartDate")} to ${program.optString("EndDate")}"
                            }
                        } }
                        .onFailure { if (epoch == generation && selected?.id == item.id) error = "Program guide unavailable." }
                }
            }
        }
        if (item != null && !demo && core.account != null) {
            val epoch = generation
            val owner = checkNotNull(core.account)
            viewModelScope.launch {
                try {
                    val detail = core.callOwned(owner, "item", JSONObject().put("itemId", item.id))
                    if (epoch == generation && core.account == owner && selected?.id == item.id) {
                        val hydrated = LibraryItem.parse(detail)
                        selected = hydrated
                        if (hydrated.type == "Movie" && hydrated.catalogIdentity != item.catalogIdentity) {
                            relationshipJob?.cancel()
                            relationshipJob = viewModelScope.launch { relationshipLoader.load(hydrated) }
                        }
                    }
                } catch (cancelled: CancellationException) { throw cancelled }
                catch (_: Exception) { if (epoch == generation && core.account == owner && selected?.id == item.id) error = "Item details could not be loaded." }
            }
        }
    }
    fun browse(name: String, search: String = "", parent: String? = null, append: Boolean = false, artist: String? = null, relationship: RelationshipPage? = null) {
        job?.cancel(); relationshipJob?.cancel(); relationshipLoader.clear(); val epoch = ++generation
        val owner = core.account
        relationshipPage = relationship
        section = name; query = search; parentId = parent; artistId = artist; selected = null; error = null
        if (!append) { nextIndex = 0; rows = emptyList(); total = 0 }
        if (name != "Home") homeShelves = emptyList()
        if (!append) sportsListings = emptyList()
        if (demo) {
            rows = Demo.section(name, search).filter { name != "Search" || searchFilters.scope.types.isEmpty() || it.type in searchFilters.scope.types }
            if (name == "Home") homeShelves = listOf(HomeShelf("Explore Bluefin", rows))
            if (name == "Sports") rows = emptyList()
            total = rows.size; busy = false; return
        }
        if (owner == null) {
            homeShelves = emptyList(); sportsListings = emptyList(); busy = false
            return
        }
        if (homeLibraryUnavailable && name in setOf("Search", "Movies", "TV Shows", "Music")) {
            busy = false
            return
        }
        val criteria = searchFilters
        job = viewModelScope.launch {
            val sportsSearch = name == "Search" && search.trim().length >= 2 &&
                criteria.scope in setOf(MediaSearchScope.ALL, MediaSearchScope.LIVE) &&
                criteria.tag == null && criteria.collection == null && criteria.studio == null
            if (!append && (name == "Home" || sportsSearch)) launch {
                try {
                    val listings = libraryBroadcasts(core.callOwned(owner, "sportsHome"), java.time.Instant.now())
                    if (generation == epoch && core.account == owner)
                        sportsListings = if (sportsSearch) listings.filter { it.matches(search.trim()) } else listings
                } catch (cancelled: CancellationException) { throw cancelled }
                catch (_: Exception) { /* The optional sports feed must not block the library. */ }
            }
            busy = true
            try {
                if (relationship != null) {
                    val start = if (append) nextIndex else 0
                    val result = RelationshipItems.parse(core.callOwned(owner, relationship.operation, relationship.fields(start)), start, relationship.expectedType)
                    if (epoch == generation && core.account == owner) {
                        nextIndex = result.next
                        rows = (if (append) rows + result.items else result.items).distinctBy { it.id }
                        total = result.total
                    }
                    return@launch
                }
                if (name == "Search" && search.isBlank()) return@launch
                if (name == "Home") {
                    val home = core.callOwned(owner, "home")
                    fun shelf(key: String, title: String): HomeShelf {
                        val array = home.optJSONArray(key) ?: JSONArray()
                        return HomeShelf(title, JSONObject().put("Items", array).items())
                    }
                    val progress = listOf(shelf("resume", "Continue watching"), shelf("nextUp", "Up next")).filter { it.items.isNotEmpty() }
                    val latest = latestShelves(shelf("latest", "").items)
                    val initial = progress + latest
                    if (epoch == generation && core.account == owner) {
                        homeLibraryUnavailable = false
                        homeShelves = initial; rows = initial.flatMap { it.items }.distinctBy { it.id }; busy = false
                    }
                    val recommendations = core.callOwned(owner, "homeRecommendations")
                    val shelves = recommendations.optJSONArray("recommendations") ?: JSONArray()
                    val personal = (0 until minOf(shelves.length(), 4)).map { index ->
                        val shelf = shelves.getJSONObject(index)
                        HomeShelf(shelf.optString("title", "For you"), JSONObject().put("Items", shelf.optJSONArray("items") ?: JSONArray()).items())
                    }.filter { it.items.isNotEmpty() }
                    if (epoch == generation && core.account == owner) {
                        homeHistoryGeneration = if (recommendations.optBoolean("searchHistorySupported")) recommendations.getLong("searchHistoryGeneration") else null
                        homeShelves = progress + personal + latest
                        rows = homeShelves.flatMap { it.items }.distinctBy { it.id }; total = rows.size
                    }
                    return@launch
                }
                if (name == "Sports") {
                    val listings = libraryBroadcasts(core.callOwned(owner, "sportsHome"), java.time.Instant.now())
                    if (epoch == generation && core.account == owner) { sportsListings = listings; total = 0 }
                    return@launch
                }
                val fields = if (name == "Search") criteria.fields(search, if (append) nextIndex else 0)
                    else JSONObject().put("limit", 50).put("startIndex", if (append) nextIndex else 0)
                parent?.let { fields.put("parentId", it) }
                artist?.let { fields.put("artistId", it).put("kind", "albums") }
                if (search.isNotBlank()) fields.put("searchTerm", search.take(128))
                when (name) { "Movies" -> fields.put("includeItemTypes", "Movie"); "TV Shows" -> fields.put("includeItemTypes", "Series"); "Episodes" -> fields.put("includeItemTypes", "Episode"); "Music" -> fields.put("includeItemTypes", "Audio,MusicAlbum,MusicArtist,Playlist") }
                val op = when { artist != null -> "musicItems"; name == "Live TV" -> "liveChannels"; name == "Library" && parent == null && search.isEmpty() -> "libraries"; else -> "items" }
                val result = core.callOwned(owner, op, fields)
                if (epoch == generation && core.account == owner) {
                    val next = result.items()
                    nextIndex = (if (append) nextIndex else 0) + next.size
                    rows = (if (append) rows + next else next).distinctBy { it.id }
                    total = if (next.isEmpty()) nextIndex else result.optInt("TotalRecordCount", nextIndex)
                }
            } catch (e: CancellationException) { throw e }
            catch (e: Exception) {
                if (epoch == generation && core.account == owner) {
                    if (name == "Home") {
                        if (homeShelves.isEmpty()) homeLibraryUnavailable = true
                    } else {
                        error = e.message ?: "Library unavailable"
                    }
                }
            }
            finally { if (epoch == generation) busy = false }
        }
    }
    val hasMore: Boolean get() = nextIndex < total && section !in setOf("Home", "Sports")
    fun more() = browse(section, query, parentId, true, artistId, relationshipPage)
    private fun rememberShelf() {
        if (previousShelves.size == 16) previousShelves.removeFirst()
        previousShelves.addLast(Shelf(section, query, parentId, rows, total, selected, nextIndex, artistId, relationshipPage))
    }
    fun openRelationship(page: RelationshipPage) {
        rememberShelf()
        browse(page.title, parent = page.id, relationship = page)
    }
    val canBrowseAllEpisodes get() = relationshipPage?.operation == "seriesSeasons" && selected == null
    fun allSeriesEpisodes() {
        val page = relationshipPage?.takeIf { it.operation == "seriesSeasons" } ?: return
        openRelationship(page.copy(operation = "seriesEpisodes", title = page.title + " · All episodes"))
    }
    fun viewSeries(series: LibraryItem) {
        if (series.type != "Series") return
        openRelationship(RelationshipPage("seriesSeasons", series.id, series.name, seriesId = series.id))
    }
    fun viewCollection(collection: LibraryItem, currentMovie: LibraryItem) {
        if (collection.type != "BoxSet") return
        openRelationship(RelationshipPage("collectionMovies", collection.id, collection.name, excludeItemId = currentMovie.id))
    }
    fun openRelatedFilm(movie: LibraryItem, page: RelationshipPage) {
        openRelationship(page)
        select(movie)
    }
    fun moreCollections() { viewModelScope.launch { relationshipLoader.moreCollections() } }
    fun moreFranchiseCatalog() { viewModelScope.launch { relationshipLoader.moreCatalog() } }
    fun retryRelationships() {
        selected?.let { item -> relationshipJob?.cancel(); relationshipJob = viewModelScope.launch { relationshipLoader.load(item) } }
    }
    fun children(item: LibraryItem) {
        when (item.type) {
            "Series" -> { viewSeries(item); return }
            "BoxSet" -> { openRelationship(RelationshipPage("collectionMovies", item.id, item.name)); return }
            "Season" -> {
                val known = relationshipPage?.seriesId ?: relationships.value.takeIf { it.itemId == item.id }?.series?.id
                if (known != null) {
                    openRelationship(RelationshipPage("seriesEpisodes", known, item.name, seriesId = known, seasonId = item.id))
                } else {
                    val owner = core.account ?: return
                    val epoch = generation
                    viewModelScope.launch {
                        try {
                            val canonical = core.callOwned(owner, "seriesRelationship", JSONObject().put("itemId", item.id))
                                .optJSONObject("Series")?.let(LibraryItem::parse)
                            if (epoch != generation || core.account != owner || selected?.id != item.id) return@launch
                            if (canonical?.type == "Series") openRelationship(RelationshipPage("seriesEpisodes", canonical.id,
                                item.name, seriesId = canonical.id, seasonId = item.id))
                            else error = "The full series is not available in this library."
                        } catch (cancelled: CancellationException) { throw cancelled }
                        catch (_: Exception) { if (epoch == generation && core.account == owner) error = "The season could not load. Try again." }
                    }
                }
                return
            }
        }
        rememberShelf()
        val artist = item.id.takeIf { item.type == "MusicArtist" }
        browse(if (artist != null) "Music" else "Library", parent = item.id.takeIf { artist == null }, artist = artist)
    }
    fun login(server: String, user: String, password: String, create: Boolean = false, onRefused: () -> Unit = {}, done: () -> Unit) {
        viewModelScope.launch {
            busy = true
            try {
                if (create) core.accountRequest(server, "createAccount", JSONObject().put("username", user.trim()).put("password", password))
                core.login(server.trim(), user.trim(), password)
                accountReady(done)
            }
            catch (e: Exception) { error = e.message ?: "Sign in failed"; if (create) onRefused() }
            finally { cleanupPending = core.cleanupPending; cleanupMessage = core.cleanupMessage; busy = false }
        }
    }
    fun accountReady(done: () -> Unit) {
        val destination = section.takeIf { it in setOf("Home", "Sports", "TV Shows", "Movies", "Live TV", "Music", "Search", "Library") } ?: "Home"
        retireLocalMusic()
        demo = false
        homeLibraryUnavailable = false
        queue = emptyList()
        searchFilters = MediaSearchFilters(); searchFacets = MediaSearchFacets(); facetsOwner = null; homeHistoryGeneration = null
        Artwork.clear()
        done()
        openSection(destination)
    }

    fun explorePreview() {
        if (core.account != null || cleanupPending) return
        demo = true
        queue = emptyList()
        openSection("Home")
    }

    fun leavePreview() {
        if (!demo) return
        demo = false
        queue = emptyList()
        openSection("Home")
    }

    fun signOut() {
        retireLocalMusic()
        job?.cancel(); ++generation; busy = true
        viewModelScope.launch {
            val result = runCatching { core.logout() }
            cleanupPending = core.cleanupPending; cleanupMessage = core.cleanupMessage
            rows = emptyList(); selected = null; queue = emptyList(); downloads = emptyList()
            homeShelves = emptyList(); sportsListings = emptyList(); homeHistoryGeneration = null
            homeLibraryUnavailable = false
            searchFilters = MediaSearchFilters(); searchFacets = MediaSearchFacets(); facetsOwner = null
            Artwork.clear()
            demo = false; openSection("Home")
            val report = result.getOrNull()
            if (report?.complete != true || cleanupPending) error = cleanupMessage
            busy = false
        }
    }
    fun download(item: LibraryItem, local: Boolean = false) {
        if (demo || core.account == null) { error = "Connect a library to download authorized audio."; return }
        viewModelScope.launch {
            runCatching { core.call("downloadStart", JSONObject().put("itemId", item.id).put("destination", if (local) "local" else "auto")) }
                .onSuccess { error = "Download started. Refresh Downloads for status." }
                .onFailure { error = it.message }
        }
    }
    fun downloads(operation: String = "downloads", id: String? = null) {
        viewModelScope.launch {
            runCatching {
                val owner = core.account
                if (operation == "downloadRemove" || operation == "downloadRemoveLinked") MusicService.stopAndJoin()
                if (operation != "downloads") core.callOwned(owner, operation, JSONObject().put("itemId", id))
                core.callOwned(owner, "downloads")
            }.onSuccess { v -> val a = v.optJSONArray("Items"); downloads = if (a == null) emptyList() else (0 until a.length()).map { a.getJSONObject(it).toString() } }
                .onFailure { error = it.message }
        }
    }
    init { browse("Home") }
}
