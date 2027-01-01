import SwiftUI

struct CatalogSearchTerm {
    let input: String
    let title: String
    let year: Int?
    init(_ input: String, currentYear: Int = Calendar.current.component(.year, from: Date())) {
        self.input = input.trimmingCharacters(in: .whitespacesAndNewlines)
        let range = self.input.range(of: #"\s+(?:\([0-9]{4}\)|[0-9]{4})$"#, options: .regularExpression)
        if let range, let value = Int(self.input[range].filter(\.isNumber)),
           (1870...(currentYear + 1)).contains(value) {
            title = String(self.input[..<range.lowerBound]); year = value
        } else { title = self.input; year = nil }
    }
    func includes(_ work: CatalogWork) -> Bool {
        guard let year else { return true }
        return work.hits.contains { $0.year == year || CatalogHit.normalize($0.title) == CatalogHit.normalize(input) }
    }
}

struct HostedCatalogPage: Decodable, Sendable {
    struct Title: Decodable, Sendable, Hashable {
        struct Identifier: Decodable, Sendable, Hashable { let kind: String; let value: Int }
        struct ImageCredit: Decodable, Sendable, Hashable { let url: URL; let credit: String; let sourceUrl: URL }
        let id: Identifier
        let title: String
        let year: Int?
        let summary: String?
        let artwork: ImageCredit?
        let imdbId: String?
        var kind: String { id.kind == "tmdbSeries" ? "series" : "movie" }
        var identity: PublicCatalogIdentity {
            var ids = [PublicCatalogIdentity.Entry(source: "tmdb", id: String(id.value))]
            if let imdbId { ids.append(.init(source: "imdb", id: imdbId)) }
            return .init(kind: kind, ids: ids)
        }
    }
    let results: [Title]
    let nextPage: Int?
}

/// Each hit keeps the original destination, even when another source supplies the card.
enum CatalogHit: Identifiable {
    case library(MediaItem)
    case sport(SportsOption)
    case channel(PublicLiveChannel)
    case publicTitle(PublicTitleCatalog, PublicTitleSearch.Title)
    case discovery(ServerDiscoveryItem)
    case free(FreeLibrarySource, FreeLibraryItem)
    case hosted(HostedCatalogPage.Title)
    case music(PublicMusicItem)

    var id: String {
        switch self {
        case .hosted(let item): return "hosted:" + item.identity.key
        case .channel(let item): return "station:" + item.id
        case .sport(let item): return "game:" + item.id
        case .library(let item): return "library:" + MediaItem.identityKey(item.Id)
        case .publicTitle(_, let item): return "catalog:" + item.sourceUrl.absoluteString
        case .discovery(let item): return "discovery:" + item.id
        case .free(_, let item): return "free:" + item.key
        case .music(let item): return "music:" + item.id
        }
    }
    var title: String {
        switch self {
        case .hosted(let item): return item.title
        case .channel(let item): return item.name
        case .sport(let item): return item.displayTitle
        case .library(let item): return item.title
        case .publicTitle(_, let item): return item.title
        case .discovery(let item): return item.title
        case .free(_, let item): return item.title
        case .music(let item): return item.title
        }
    }
    var kind: String {
        switch self {
        case .hosted(let item): return item.kind
        case .channel: return "channel"
        case .sport: return "sport"
        case .library(let item):
            switch item.Type {
            case "MusicArtist": return "artist"
            case "MusicAlbum": return "release"
            case "Audio": return "recording"
            default: return item.Type?.lowercased() ?? "media"
            }
        case .publicTitle(let catalog, _): return catalog == .film ? "movie" : "series"
        case .discovery(let item): return item.kind
        case .free(_, let item): return item.kind
        case .music(let item): return item.identity.kind
        }
    }
    var year: Int? {
        switch self {
        case .hosted(let item): return item.year
        case .library(let item): return item.ProductionYear
        case .publicTitle(_, let item): return item.year.flatMap(Int.init)
        case .discovery(let item): return item.year.flatMap(Int.init)
        default: return nil
        }
    }
    var source: String {
        switch self {
        case .hosted: return "TMDB"
        case .library: return "Your library"
        case .channel: return "Free TV"
        case .sport: return "Sports"
        case .publicTitle(let catalog, _): return catalog.provider
        case .discovery: return "Connected catalog"
        case .free(let source, _): return source.title
        case .music: return "MusicBrainz"
        }
    }
    var priority: Int {
        switch self {
        case .library: return 0
        case .channel: return 1
        case .sport: return 0
        case .free: return 1
        case .discovery: return 2
        case .hosted: return 3
        case .publicTitle, .music: return 3
        }
    }
    var subtitle: String {
        switch self {
        case .library(let item) where item.Type == "Episode": return [item.SeriesName, item.displaySubtitle].compactMap { $0 }.joined(separator: " · ")
        case .music(let item): return item.subtitle
        case .channel(let item): return item.categories?.first ?? "Live TV"
        case .sport(let item):
            return [item.broadcastLabel, item.channel_name, item.scheduleDate.map { SportsSchedule.label($0, timeZone: .current) }]
                .compactMap { $0 }.joined(separator: " · ")
        case .free(_, let item) where !item.creator.isEmpty: return item.creator
        default: return [kind == "series" ? "TV show" : kind.capitalized, year.map(String.init)].compactMap { $0 }.joined(separator: " · ")
        }
    }
    var artwork: URL? {
        switch self {
        case .hosted(let item): return item.artwork?.url
        case .channel(let item): return item.artworkURL
        case .free(_, let item): return item.artworkURL
        case .publicTitle(_, let item): return item.artwork
        case .music(let item): return item.artwork
        default: return nil
        }
    }

    var identifiers: [String: String] {
        switch self {
        case .library(let item):
            let video = kind == "movie" || kind == "series"
            let entries = (item.ProviderIds ?? [:]).compactMap { provider, id -> PublicCatalogIdentity.Entry? in
                switch provider.lowercased() {
                case "tmdb" where video, "imdb" where video: return .init(source: provider.lowercased(), id: id)
                case "musicbrainzrecording" where kind == "recording",
                     "musicbrainzalbum" where kind == "release",
                     "musicbrainzartist" where kind == "artist": return .init(source: "musicbrainz", id: id)
                default: return nil
                }
            }
            return Self.ids(.init(kind: kind, ids: entries))
        case .hosted(let item): return Self.ids(item.identity)
        case .channel, .sport: return [:]
        case .publicTitle(_, let item): return Self.ids(item.libraryEvidence.libraryIdentity(kind: kind))
        case .discovery(let item):
            return Self.ids(.init(kind: kind, ids: item.tmdbId.map { [.init(source: "tmdb", id: String($0))] } ?? []))
        case .music(let item): return Self.ids(item.identity)
        case .free(_, let item):
            guard let url = FreeLibraryItem.webURL(item.sourceUrl), !url.path.isEmpty,
                  url.path != "/", item.sourceUrl != item.license.url else { return [:] }
            // Feeds may use their home page for multiple entries. The title is part of this key.
            return ["url": url.absoluteString + "|" + Self.normalize(item.title)]
        }
    }
    private static func ids(_ identity: PublicCatalogIdentity?) -> [String: String] {
        guard let identity else { return [:] }
        var result: [String: String] = [:]
        for source in ["imdb", "tmdb", "musicbrainz"] { result[source] = identity.uniqueID(source: source) }
        return result
    }
    static func normalize(_ s: String) -> String {
        s.folding(options: [.caseInsensitive, .widthInsensitive, .diacriticInsensitive], locale: Locale(identifier: "en_US_POSIX"))
            .split(whereSeparator: { !$0.isNumber && !$0.isLetter }).joined(separator: " ")
    }
    func searchScore(_ query: String, library: LibrarySearchRelevance? = nil) -> Int {
        if case .library(let item) = self { return (library ?? LibrarySearchRelevance(query)).score(item) }
        let relevance = MusicSearchRelevance(query)
        let direct = relevance.score(title) * 4
        // Artist credit may explain a returned recording, but cannot outrank a
        // title named by the query or establish a parent relationship by itself.
        switch self {
        case .music, .free: return max(direct, relevance.score(title + " " + subtitle))
        default: return direct
        }
    }
}

extension SportsOption {
    func matchesSearch(_ term: String) -> Bool {
        let teams = event?.competitors?.flatMap { [$0.name, $0.short_name, $0.abbreviation].compactMap { $0 } } ?? []
        let attributes = [displayTitle, event?.league_name, native_title, channel_name].compactMap { $0 }
        return CatalogHit.normalize((attributes + teams).joined(separator: " ")).contains(term)
    }
}

struct CatalogWork: Identifiable {
    var hits: [CatalogHit]
    var ids: [String: String]
    var matchedChildren: [CatalogHit] = []
    var id: String { hits[0].id }
    var first: CatalogHit { hits[0] }
    var sources: String { Array(Set(hits.map(\.source))).sorted().joined(separator: " · ") }
    var year: Int? { first.year ?? hits.lazy.compactMap(\.year).first }
    var subtitle: String {
        if first.year == nil, let year { return first.subtitle + " · " + String(year) }
        return first.subtitle
    }
    var discovery: ServerDiscoveryItem? {
        for hit in hits {
            if case .discovery(let item) = hit { return item }
        }
        return nil
    }
    var independentSources: Int { Set(hits.map(\.source)).count }
    var requested: Bool { hits.contains {
        if case .discovery(let item) = $0 { return ["requested", "partiallyAvailable"].contains(item.availability) }
        return false
    } }

    /// Match typed IDs first, then unambiguous movie/show title + year. Never join conflicting IDs.
    static func grouped(_ values: [CatalogHit], query: String, sort: LibrarySearchSort,
                        sourceRanks: [String: Int] = [:]) -> [Self] {
        struct Entry {
            let hit: CatalogHit
            let ids: [String: String]
            let titleKey: String?
        }
        var seen = Set<String>()
        let ordered = values.sorted { ($0.priority, $0.id) < ($1.priority, $1.id) }
        let entries = ordered.filter { seen.insert($0.id).inserted }.map { hit -> Entry in
            let title = CatalogHit.normalize(hit.title)
            let key = ["movie", "series"].contains(hit.kind) && !title.isEmpty
                ? hit.year.map { hit.kind + "|" + title + "|" + String($0) } : nil
            return Entry(hit: hit, ids: hit.identifiers, titleKey: key)
        }
        // A same-name remake or two conflicting provider IDs make the weak title key ambiguous.
        var claims: [String: [String: String]] = [:]
        var ambiguous = Set<String>()
        for entry in entries {
            guard let key = entry.titleKey, !ambiguous.contains(key) else { continue }
            for (provider, id) in entry.ids {
                if let prior = claims[key]?[provider], prior != id { ambiguous.insert(key); break }
                claims[key, default: [:]][provider] = id
            }
        }
        var parents = Array(entries.indices)
        var known = entries.map(\.ids)
        func root(_ index: Int) -> Int {
            var id = index
            while parents[id] != id { id = parents[id] }
            return id
        }
        func join(_ left: Int, _ right: Int) {
            let a = root(left), b = root(right)
            guard a != b, known[a].allSatisfy({ known[b][$0.key] == nil || known[b][$0.key] == $0.value }) else { return }
            let keep = min(a, b), drop = max(a, b)
            parents[drop] = keep
            known[keep].merge(known[drop]) { first, _ in first }
        }
        var aliases: [String: Int] = [:]
        for (index, entry) in entries.enumerated() {
            for (provider, id) in entry.ids.sorted(by: { $0.key < $1.key }) {
                let key = entry.hit.kind + "|" + provider + "|" + id
                if let previous = aliases[key] { join(index, previous) } else { aliases[key] = index }
            }
        }
        var names: [String: Int] = [:]
        for (index, entry) in entries.enumerated() {
            guard let key = entry.titleKey, !ambiguous.contains(key) else { continue }
            if let previous = names[key] { join(index, previous) } else { names[key] = index }
        }
        var groups: [Int: [CatalogHit]] = [:]
        for (index, entry) in entries.enumerated() { groups[root(index), default: []].append(entry.hit) }
        var rows = groups.keys.sorted().map { Self(hits: groups[$0] ?? [], ids: known[$0]) }
        let relevance = LibrarySearchRelevance(query)
        if sort == .relevance && !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            let library = rows.flatMap(\.hits).compactMap { hit -> MediaItem? in
                if case .library(let item) = hit { return item }; return nil
            }
            let libraryByID = Dictionary(uniqueKeysWithValues: library.map { (MediaItem.identityKey($0.Id), $0) })
            var destinations: [String: Int] = [:]
            for (index, row) in rows.enumerated() {
                for hit in row.hits {
                    if case .library(let item) = hit { destinations[MediaItem.identityKey(item.Id)] = index }
                }
            }
            var parents: [Int: Int] = [:]
            for (index, row) in rows.enumerated() {
                let children = row.hits.compactMap { hit -> MediaItem? in
                    if case .library(let item) = hit { return item }; return nil
                }
                // Every owned edition must agree on the same returned parent.
                let targets = children.map { child in
                    let ids = [child.SeriesId, child.SeasonId, child.AlbumId] + (child.ArtistItems ?? []).map(\.Id)
                    let candidates = ids.compactMap { $0 }.compactMap { libraryByID[MediaItem.identityKey($0)] }
                    return relevance.parents(of: child, among: candidates).first.flatMap { destinations[MediaItem.identityKey($0.Id)] }
                }
                if !targets.isEmpty, let target = targets[0], targets.allSatisfy({ $0 == target }), target != index {
                    parents[index] = target
                }
            }
            for child in parents.keys.sorted() {
                var parent = parents[child]!, visited: Set<Int> = [child]
                while let next = parents[parent], visited.insert(parent).inserted { parent = next }
                guard !visited.contains(parent) else { continue }
                rows[parent].matchedChildren += rows[child].hits
            }
            rows = rows.enumerated().filter { parents[$0.offset] == nil }.map(\.element)
        }
        let scores = rows.map { work in work.hits.map { $0.searchScore(query, library: relevance) }.max() ?? 0 }
        let corroboration = rows.map(\.independentSources)
        let ranks = rows.map { $0.hits.compactMap { sourceRanks[$0.id] }.min() ?? Int.max }
        return rows.indices.sorted { lhs, rhs in
            let left = rows[lhs].first, right = rows[rhs].first
            switch sort {
            case .relevance:
                let ownedL = left.priority == 0, ownedR = right.priority == 0
                if ownedL != ownedR { return ownedL }
                if scores[lhs] != scores[rhs] { return scores[lhs] > scores[rhs] }
                let lv = LibrarySearchRelevance.hierarchy(left.kind), rv = LibrarySearchRelevance.hierarchy(right.kind)
                if lv != rv { return lv < rv }
                if rows[lhs].requested != rows[rhs].requested { return rows[lhs].requested }
                if corroboration[lhs] != corroboration[rhs] { return corroboration[lhs] > corroboration[rhs] }
                if ranks[lhs] != ranks[rhs] { return ranks[lhs] < ranks[rhs] }
                if left.priority != right.priority { return left.priority < right.priority }
            case .newestReleased, .oldestReleased:
                let unknown = sort == .oldestReleased ? Int.max : Int.min
                let ly = rows[lhs].year ?? unknown, ry = rows[rhs].year ?? unknown
                if ly != ry { return sort == .oldestReleased ? ly < ry : ly > ry }
            case .recentlyAdded:
                if ranks[lhs] != ranks[rhs] { return ranks[lhs] < ranks[rhs] }
            default: break
            }
            let order = left.title.localizedStandardCompare(right.title)
            if order != .orderedSame { return sort == .titleDescending ? order == .orderedDescending : order == .orderedAscending }
            return left.id < right.id
        }.map { rows[$0] }
    }
}

private enum CombinedCatalogSource {
    case library(UnifiedSearchLane)
    case stations, directory(PublicLiveDirectoryConfiguration)
    case hosted(String)
    case publicTitle(PublicTitleCatalog)
    case discovery(UnifiedSearchScope)
    case music(PublicMusicSearchKind)
    case free(FreeLibrarySource)

    var key: String {
        switch self {
        case .hosted(let kind): return "tmdb-" + kind
        case .library(let lane): return "library-" + lane.rawValue
        case .stations: return "stations"
        case .directory: return "public-directory"
        case .publicTitle(let catalog): return catalog.operation
        case .discovery(let scope): return "discovery-" + scope.rawValue
        case .music(let kind): return "music-" + kind.rawValue
        case .free(let source): return source.id
        }
    }
    var name: String {
        switch self {
        case .hosted: return "TMDB"
        case .library(let lane): return lane.title
        case .stations: return "Free TV"
        case .directory: return "Channel directory"
        case .publicTitle(let catalog): return catalog.provider
        case .discovery: return "Connected catalog"
        case .music: return "MusicBrainz"
        case .free(let source): return source.title
        }
    }
}

@MainActor private final class CombinedCatalogModel: ObservableObject {
    private struct Feed {
        var source: CombinedCatalogSource
        var cursor: String? = nil
        var hits: [CatalogHit] = []
        var finished = false
        var error = false
        var visited = Set<String>()
    }
    @Published private var feeds: [String: Feed] = [:]
    @Published private(set) var busy = false
    @Published private(set) var registryFailed = false
    private var generation = UUID()
    var hits: [CatalogHit] { feeds.values.flatMap(\.hits) }
    var sourceRanks: [String: Int] {
        var ranks: [String: Int] = [:]
        for feed in feeds.values {
            for (rank, hit) in feed.hits.enumerated() { ranks[hit.id] = min(rank, ranks[hit.id] ?? rank) }
        }
        return ranks
    }
    var failed: [String] { Array(Set(feeds.values.filter(\.error).map { $0.source.name })).sorted() }
    var more: Bool { feeds.values.contains { !$0.finished && !$0.error } }

    func start(_ request: UnifiedSearchRequest, store: LibraryStore, configuration: FreeLibraryConfiguration, freeOnly: Bool) async {
        let token = UUID()
        generation = token
        feeds = [:]; registryFailed = false; busy = true
        let context = store.accountContext
        var sources: [CombinedCatalogSource] = []
        let term = request.query, scope = request.filters.scope
        if !freeOnly && (store.canBrowseLibrary || store.preview) {
            sources += (term.isEmpty ? [.library] : request.lanes).map { .library($0) }
        }
        if !request.filters.libraryOnly && !store.preview && term.count >= 2 {
            if scope == .all || scope == .tvShows { sources.append(.publicTitle(.television)) }
            if scope == .all || scope == .movies { sources.append(.publicTitle(.film)) }
            if CatalogHostedContext(store: store).available {
                if scope == .all || scope == .movies { sources.append(.hosted("movie")) }
                if scope == .all || scope == .tvShows { sources.append(.hosted("series")) }
            }
            if scope.includesArtists { sources += PublicMusicSearchKind.allCases.map { .music($0) } }
            if scope.includesChannels && PublicLiveCatalog.enabled() {
                sources.append(.stations)
                let directory = PublicLiveDirectoryConfiguration.current()
                if directory.enabled { sources.append(.directory(directory)) }
            }
            if store.session != nil {
                if scope.includesCatalog { sources.append(.discovery(scope)) }
                if scope == .all || scope == .music { sources.append(.discovery(.music)) }
            }
        }
        if !term.isEmpty && store.session != nil && request.filters.libraryOnly && request.filters.sort != .relevance {
            await store.loadSearchCapabilities()
        }
        guard !Task.isCancelled, generation == token, store.accountContext == context else { return }
        for source in sources { feeds[source.key] = .init(source: source) }
        await withTaskGroup(of: Void.self) { group in
            group.addTask { await self.read(sources, request, store, configuration, context, token) }
            if !request.filters.libraryOnly && !store.preview && configuration.enabled {
                group.addTask { await self.loadFree(request, store, configuration, context, token) }
            }
        }
        if generation == token { busy = false }
    }

    private func loadFree(_ request: UnifiedSearchRequest, _ store: LibraryStore, _ configuration: FreeLibraryConfiguration,
                          _ context: UUID, _ token: UUID) async {
        do {
            let registry = try await FreeLibraryAPI.sources(country: configuration.country)
            guard !Task.isCancelled, generation == token, store.accountContext == context else { return }
            let podcastSources = Set(ExternalLibraryPreferences.decode(configuration.customSources)
                .filter { $0.descriptor.kind == "rss" }.map(\.id))
            let sources: [CombinedCatalogSource] = registry.filter { source in
                (request.filters.scope == .all || !podcastSources.contains(source.id)) &&
                configuration.enabled(source) && source.eligibility.eligible &&
                    source.mediaTypes.contains { FreeLibraryPresentation.matches($0, scope: request.filters.scope) }
            }.map { .free($0) }
            for source in sources { feeds[source.key] = .init(source: source) }
            await read(sources, request, store, configuration, context, token)
        } catch {
            if !Task.isCancelled && generation == token && store.accountContext == context { registryFailed = true }
        }
    }

    func advance(_ request: UnifiedSearchRequest, store: LibraryStore, configuration: FreeLibraryConfiguration, retry: Bool) async {
        guard !busy else { return }
        let token = generation, context = store.accountContext
        busy = true
        defer { if generation == token { busy = false } }
        let sources = feeds.values.filter { !$0.finished && $0.error == retry }.map(\.source)
        await read(sources, request, store, configuration, context, token)
        if retry && registryFailed {
            registryFailed = false
            await loadFree(request, store, configuration, context, token)
        }
    }

    private func read(_ sources: [CombinedCatalogSource], _ request: UnifiedSearchRequest, _ store: LibraryStore,
                      _ configuration: FreeLibraryConfiguration, _ context: UUID, _ token: UUID) async {
        // Limit simultaneous requests without making fast sources wait for the slowest source.
        await withTaskGroup(of: Void.self) { group in
            for (index, source) in sources.enumerated() {
                if index >= 4 { await group.next() }
                guard !Task.isCancelled, generation == token else { break }
                group.addTask { await self.readPage(source, request, store, configuration, context, token) }
            }
        }
    }

    private func readPage(_ source: CombinedCatalogSource, _ request: UnifiedSearchRequest, _ store: LibraryStore,
                          _ configuration: FreeLibraryConfiguration, _ context: UUID, _ token: UUID) async {
        guard var feed = feeds[source.key], generation == token, store.accountContext == context else { return }
        do {
            var next: String?
            var hits: [CatalogHit] = []
            let offset = feed.cursor.flatMap(Int.init) ?? 0, query = String(request.query.prefix(160))
            switch source {
            case .stations:
                let term = CatalogHit.normalize(query)
                let channels = try await PublicLiveCatalog.channels()
                hits = channels.filter { !term.isEmpty && CatalogHit.normalize($0.name + " " + $0.description).contains(term) }
                    .map(CatalogHit.channel)
            case .directory(let config):
                let page = try await PublicLiveDirectoryAPI.page(configuration: config, query: query, cursor: feed.cursor)
                guard config == PublicLiveDirectoryConfiguration.current() else { return }
                hits = page.items.map(CatalogHit.channel)
                next = page.nextCursor
            case .library(let lane):
                let page: ItemPage
                if query.isEmpty && (request.filters.scope == .tvShows || request.filters.scope == .movies) {
                    page = try await store.items(start: offset, includeItemTypes: request.filters.scope == .movies ? "Movie" : "Series",
                                                 filters: request.filters, includeProviderIDs: true)
                } else {
                    page = try await UnifiedSearchModel.fetch(request, lane: lane, start: offset,
                        limit: MediaPageWindow.pageSize, store: store, context: context)
                }
                hits = page.Items.map(CatalogHit.library)
                let end = offset + hits.count
                if !hits.isEmpty && end < (page.TotalRecordCount ?? end) { next = String(end) }
            case .hosted(let kind):
                let transport = CatalogHostedTransport(store: store, context: CatalogHostedContext(store: store))
                let page = try await transport.search(kind: kind, query: query, page: max(1, offset))
                let tag = kind == "series" ? "tmdbSeries" : "tmdbMovie"
                hits = page.results.filter { $0.id.kind == tag && $0.id.value > 0 }.map(CatalogHit.hosted)
                next = page.nextPage.map(String.init)
            case .publicTitle(let catalog):
                let page: PublicTitleSearch.Page = try await RustBridge.call(catalog.operation, fields: [
                    "query": query, "language": Locale.current.identifier.lowercased().replacingOccurrences(of: "_", with: "-")])
                hits = page.results.map { .publicTitle(catalog, $0) }
            case .discovery(let scope):
                guard let session = store.session else { return }
                if feed.cursor == nil {
                    let capability: BluefinCapabilities = try await RustBridge.call("bluefinCapabilities", session: session)
                    guard generation == token, store.accountContext == context, !Task.isCancelled else { return }
                    if capability.protocolVersion != 1 || capability.discovery?.search != true {
                        feed.finished = true; feeds[source.key] = feed; return
                    }
                }
                let page: ServerDiscoveryPage = try await RustBridge.call("serverDiscoverySearch", session: session,
                    fields: ["query": query, "scope": scope.rawValue, "page": max(1, offset)])
                hits = page.results.map(CatalogHit.discovery)
                if page.page < page.totalPages { next = String(page.page + 1) }
            case .music(let kind):
                let page: PublicMusicSearchPage = try await RustBridge.call("publicMusicSearch", fields: [
                    "query": query, "kind": kind.rawValue, "offset": offset])
                if page.results.isEmpty && page.sources.contains(where: \.interrupted) {
                    throw BluefinError.message("Music catalog unavailable.")
                }
                hits = page.results.map(CatalogHit.music)
                if !hits.isEmpty && offset + hits.count < page.total { next = String(offset + hits.count) }
            case .free(let source):
                let term = CatalogHit.normalize(query)
                // Publish eligible bundled matches before waiting on a publisher search.
                if !term.isEmpty, feed.cursor == nil, feed.hits.isEmpty, source.supportsSearch,
                   ["blender", "incompetech", "dvids", "ccmixter", "librivox", "loc", "gutenberg", "commons"].contains(source.id) {
                    let local = try await FreeLibraryAPI.page(source: source, configuration: configuration)
                    guard !Task.isCancelled, generation == token, store.accountContext == context else { return }
                    feed.hits = local.items.filter { configuration.visible($0) && configuration.eligible($0) &&
                        FreeLibraryPresentation.matches($0.kind, scope: request.filters.scope) &&
                        CatalogHit.normalize($0.title + " " + $0.creator).contains(term)
                    }.map { .free(source, $0) }
                    feeds[feed.source.key] = feed
                }
                let page = try await FreeLibraryAPI.page(source: source, configuration: configuration,
                                                          cursor: feed.cursor, query: source.supportsSearch ? query : "")
                hits = page.items.filter { configuration.visible($0) && configuration.eligible($0) &&
                    FreeLibraryPresentation.matches($0.kind, scope: request.filters.scope) &&
                    (term.isEmpty || source.supportsSearch || CatalogHit.normalize($0.title + " " + $0.creator).contains(term))
                }.map { .free(source, $0) }
                next = page.nextCursor
            }
            guard !Task.isCancelled, generation == token, store.accountContext == context else { return }
            if let next, !feed.visited.insert(next).inserted { throw BluefinError.message("Source repeated a page.") }
            var seen = Set(feed.hits.map(\.id))
            feed.hits += hits.filter { seen.insert($0.id).inserted }
            feed.cursor = next
            feed.finished = next == nil
            feed.error = false
        } catch {
            guard !Task.isCancelled, generation == token, store.accountContext == context else { return }
            feed.error = true
        }
        feeds[source.key] = feed
    }
}

/// A single focus target opens a scrollable list and preserves the current choice.
struct CatalogChoice<Value: Hashable>: View {
    let title: String
    let symbol: String
    @Binding var selection: Value
    let options: [Value]
    let name: (Value) -> String
    @State private var choosing = false

    var body: some View {
        #if os(tvOS)
        Button { choosing = true } label: {
            Label(name(selection), systemImage: symbol)
        }
        .bluefinActionStyle()
        .accessibilityLabel(title)
        .accessibilityValue(name(selection))
        .sheet(isPresented: $choosing) {
            VStack(alignment: .leading, spacing: 20) {
                HStack {
                    Text(title).font(.title2.bold())
                    Spacer()
                    Button("Done") { choosing = false }
                }
                ScrollViewReader { proxy in
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 12) {
                            ForEach(options, id: \.self) { value in
                                Button {
                                    selection = value
                                    choosing = false
                                } label: {
                                    HStack {
                                        Text(name(value))
                                        Spacer()
                                        if selection == value { Image(systemName: "checkmark") }
                                    }
                                }
                                .bluefinActionStyle(primary: selection == value)
                                .accessibilityAddTraits(selection == value ? .isSelected : [])
                                .id(value)
                            }
                        }.padding(12)
                    }
                    .onAppear { proxy.scrollTo(selection, anchor: .center) }
                }
            }.padding(36)
        }
        #else
        Menu {
            Picker(title, selection: $selection) {
                ForEach(options, id: \.self) { value in Text(name(value)).tag(value) }
            }
        } label: {
            Label(name(selection), systemImage: symbol)
                .font(.subheadline.weight(.semibold))
                .frame(minHeight: 44)
        }
        .accessibilityLabel(title)
        .accessibilityValue(name(selection))
        #endif
    }
}

enum CatalogShelf: String, CaseIterable {
    case video = "Free to watch", audio = "Free to listen", reading = "Books and more"

    func contains(_ kind: String) -> Bool {
        switch kind {
        case "movie", "series", "episode", "video", "musicVideo", "tvChannel": return self == .video
        case "audio", "audiobook": return self == .audio
        default: return self == .reading
        }
    }
}

/// A studio/collection's own image is authoritative. If the library has no
/// logo, use actual jackets from its contents before the initials fallback.
struct CatalogDestinationTile: View {
    let name: String
    let entity: MediaItem?
    let filters: UnifiedSearchFilters
    var types: String? = nil
    @EnvironmentObject private var store: LibraryStore
    @State private var artwork: UIImage?
    @State private var covers = [MediaItem]()
    #if os(tvOS)
    private let width: CGFloat = 340
    #else
    private let width: CGFloat = 185
    #endif

    var body: some View {
        NavigationLink(destination: ItemGrid(title: name, parent: nil, includeItemTypes: types, selection: filters)) {
            VStack(alignment: .leading, spacing: 10) {
                ZStack {
                    BluefinStyle.secondaryBackground
                    if let artwork {
                        Image(uiImage: artwork).resizable()
                            .aspectRatio(contentMode: entity?.Type == "Studio" ? .fit : .fill)
                    } else if !covers.isEmpty {
                        HStack(spacing: 2) {
                            ForEach(covers) { item in Artwork(item: item, thumbnailWidth: 320) }
                        }
                    } else {
                        Text(name.prefix(1)).font(.largeTitle.bold()).foregroundStyle(BluefinStyle.brand)
                    }
                }
                .frame(width: width, height: width * 9 / 16)
                .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                Text(name).font(.headline).lineLimit(1)
            }.frame(width: width, alignment: .leading)
        }
        .bluefinMediaCardStyle()
        .task(id: "\(store.accountContext)|\(filters)|\(types ?? "")") {
            artwork = nil
            covers = []
            guard let session = store.session else { return }
            if let entity, let image = await Artwork.nativeImage(for: entity, session: session,
                backdrop: entity.Type == "BoxSet", thumbnailWidth: 640) {
                if !Task.isCancelled { artwork = image }
                return
            }
            if let page = try? await store.items(includeItemTypes: types ?? "Movie,Series", limit: 6, filters: filters),
               !Task.isCancelled {
                var seen = Set<String>()
                covers = Array(page.Items.filter { seen.insert($0.Id).inserted }.prefix(3))
            }
        }
    }
}

struct CatalogRibbon<Cards: View>: View {
    let title: String
    @ViewBuilder var cards: () -> Cards
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.title2.bold()).accessibilityAddTraits(.isHeader)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: 20) { cards() }.padding(.vertical, 12).padding(.horizontal, 6)
                    #if os(tvOS)
                    .focusSection()
                    #endif
            }
        }
    }
}

struct CatalogFamily {
    let title: String
    let works: [CatalogWork]
    let children: [String]
    let collections: [UnifiedSearchFacetOption]

    static func matching(_ term: String, works: [CatalogWork], collections: [UnifiedSearchFacetOption]) -> Self? {
        let phrase = CatalogHit.normalize(term)
        guard phrase.count > 1 else { return nil }
        let key = " " + phrase + " "
        func matches(_ title: String) -> Bool { (" " + CatalogHit.normalize(title) + " ").contains(key) }
        let sets = collections.filter { matches($0.name) }
        let titles = works.filter { ["movie", "series"].contains($0.first.kind) && matches($0.first.title) }
        // Without explicit library membership, present a search grouping,
        // never relabel unrelated matches as an official studio franchise.
        let distinct = Set(titles.map { CatalogHit.normalize($0.first.title) })
        guard !sets.isEmpty || (distinct.count >= 3 && phrase.contains(" ")) else { return nil }
        var counts: [String: Int] = [:]
        for work in titles {
            let title = " " + CatalogHit.normalize(work.first.title) + " "
            guard let range = title.range(of: key) else { continue }
            let prefix = title[..<range.lowerBound].trimmingCharacters(in: .whitespaces)
            if !prefix.isEmpty && prefix.split(separator: " ").count <= 3 {
                counts[prefix + " " + phrase, default: 0] += 1
            }
        }
        let children = counts.keys.filter { counts[$0, default: 0] > 1 }.sorted()
        return Self(title: term, works: titles, children: children, collections: sets)
    }
}

struct CombinedLibraryView: View {
    let title: String
    let scope: UnifiedSearchScope
    @EnvironmentObject private var store: LibraryStore
    @StateObject private var search = UnifiedSearchModel()
    @State private var sort = LibrarySearchSort.titleAscending
    @State private var genre = ""
    @State private var query = ""
    @State private var watched = LibraryWatchFilter.all
    @State private var studio = ""
    @State private var discover = true

    private func matches(_ item: MediaItem) -> Bool {
        scope == .movies ? item.Type == "Movie" : ["Series", "Episode"].contains(item.Type ?? "")
    }
    private var term: String { query.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var genres: [String] {
        let values = (search.facets.genres ?? []) + store.home.latest.filter(matches).flatMap { $0.Genres ?? [] }
        return [""] + Set(values.filter { !$0.isEmpty }).sorted()
    }
    private var filters: UnifiedSearchFilters {
        .init(scope: scope, studioID: studio.isEmpty ? nil : studio, sort: term.isEmpty ? sort : .relevance,
              watched: watched, genre: genre.isEmpty ? nil : genre)
    }

    private var types: String? { scope == .movies ? "Movie" : scope == .tvShows ? "Series" : nil }
    @ViewBuilder private var shelves: some View {
        let progress = store.home.resume.filter(matches)
        if !progress.isEmpty { MediaShelf(title: "Continue watching", items: progress, landscape: true) }
        ForEach(store.home.recommendations.prefix(3)) { shelf in
            let items = shelf.items.filter(matches)
            if !items.isEmpty { MediaShelf(title: shelf.title, items: items) }
        }
        if !search.facets.collections.isEmpty {
            CatalogRibbon(title: "Collections & franchises") {
                ForEach(search.facets.collections) { value in
                    CatalogDestinationTile(name: value.name, entity: MediaItem(Id: value.id, Name: value.name, Type: "BoxSet"),
                                           filters: .init(collectionID: value.id))
                }
            }
        }
        let recent = store.home.latest.filter { matches($0) && $0.Type != "Episode" }
        if !recent.isEmpty { MediaShelf(title: "Recently added", items: recent) }
        if !search.facets.studios.isEmpty {
            CatalogRibbon(title: "Studios & streaming services") {
                ForEach(search.facets.studios) { value in
                    CatalogDestinationTile(name: value.name, entity: MediaItem(Id: value.id, Name: value.name, Type: "Studio"),
                                           filters: .init(studioID: value.id), types: types)
                }
            }
        }
        if genres.count > 1 {
            CatalogRibbon(title: "Genres") {
                ForEach(genres.dropFirst(), id: \.self) { value in
                    CatalogDestinationTile(name: value, entity: nil, filters: .init(genre: value), types: types)
                }
            }
        }
    }

    private var refinements: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 16) {
                if store.canBrowseLibrary && term.isEmpty && !filters.hasFacets {
                    Button { discover.toggle() } label: {
                        Label(discover ? "All titles" : "Explore", systemImage: discover ? "square.grid.2x2" : "sparkles")
                    }.bluefinActionStyle()
                }
                if term.isEmpty {
                    CatalogChoice(title: "Sort by", symbol: "arrow.up.arrow.down", selection: $sort,
                        options: LibrarySearchSort.allCases.filter { $0 != .relevance },
                        name: { $0.title }).accessibilityIdentifier("librarySort")
                }
                if genres.count > 1 {
                    CatalogChoice(title: "Genres", symbol: "tag", selection: $genre,
                                  options: genres, name: { $0.isEmpty ? "All genres" : $0 })
                }
                if !search.facets.studios.isEmpty {
                    CatalogChoice(title: "Studios", symbol: "film", selection: $studio,
                                  options: [""] + search.facets.studios.map(\.id), name: { id in
                        search.facets.studios.first { $0.id == id }?.name ?? "All studios"
                    })
                }
                if store.canBrowseLibrary {
                    CatalogChoice(title: "Watch status", symbol: "checkmark.circle", selection: $watched,
                                  options: LibraryWatchFilter.allCases, name: { $0.title })
                }
                if filters.hasFacets {
                    Button("Reset") { genre = ""; studio = ""; watched = .all }.bluefinActionStyle()
                }
            }.padding(.vertical, 8).padding(.horizontal, 4)
            #if os(tvOS)
            .focusSection()
            #endif
        }
    }
    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 18) {
                #if os(tvOS)
                TVSearchField(prompt: "Search " + title, text: $query)
                #else
                TextField("Search " + title, text: $query).autocorrectionDisabled()
                    .submitLabel(.search).textFieldStyle(.roundedBorder)
                #endif
                refinements
                if discover && term.isEmpty && !filters.hasFacets && store.canBrowseLibrary {
                    shelves
                    Text("All " + title.lowercased()).font(.title2.bold()).accessibilityAddTraits(.isHeader)
                }
                CombinedCatalogResults(query: term, scope: scope, sort: filters.sort, grid: true, filters: filters)
            }
            .task(id: store.accountContext) {
                genre = ""; watched = .all; studio = ""
                await search.loadFacets(store: store)
            }
            .onChange(of: sort) { _ in discover = false }
            #if os(tvOS)
            .padding(.horizontal, BluefinTVLayout.contentInset).padding(.vertical, 24)
            #else
            .padding(.horizontal, 20).padding(.bottom, 24)
            #endif
        }
        #if !os(tvOS)
        .navigationTitle(title)
        #endif
        .background(BluefinBackground())
    }
}

struct CombinedCatalogResults: View {
    let query: String
    let scope: UnifiedSearchScope
    let sort: LibrarySearchSort
    var grid = false
    var shelf = false
    var featureViewport: CGSize? = nil
    var filters: UnifiedSearchFilters? = nil
    @EnvironmentObject private var store: LibraryStore
    private var settings = FreeLibrarySettings()
    @StateObject private var familyFacets = UnifiedSearchModel()
    @AppStorage(PublicLiveCatalog.enabledPreference) private var freeTV = true
    @AppStorage(PublicLiveDirectoryConfiguration.enabledKey) private var directory = true
    @AppStorage(PublicLiveDirectoryConfiguration.countryKey) private var country = "unselected"
    var body: some View {
        let configuration = settings.configuration
        let sourceFilters = filters ?? UnifiedSearchFilters(scope: scope, sort: query.isEmpty ? sort : .relevance)
        let stationsKey = !query.isEmpty && scope.includesChannels ? "|\(freeTV)|\(directory)|\(country)" : ""
        CombinedCatalogPage(sports: store.sports, query: query, scope: scope, sort: sort, grid: grid, shelf: shelf,
                            featureViewport: featureViewport, configuration: configuration, filters: sourceFilters,
                            collections: familyFacets.facets.collections)
            .id(UnifiedSearchIdentity(query: query + "|" + configuration.taskKey + stationsKey,
                filters: sourceFilters, account: store.accountContext))
            .task(id: "\(store.accountContext)|\(query.count >= 2)") {
                if query.count >= 2 && store.canBrowseLibrary { await familyFacets.loadFacets(store: store) }
            }
    }
}

private extension CatalogWork {
    var canFeatureFreeFilm: Bool {
        guard hits.count == 1, case .free(_, let item) = first else { return false }
        return item.kind == "movie" && item.artworkURL != nil && item.mediaItem.playsVideoOnSelection
            && !item.childrenAvailable && item.permittedActions.contains("play")
    }
}

private struct CombinedCatalogPage: View {
    @ObservedObject var sports: SportsStore
    let query: String
    let scope: UnifiedSearchScope
    let sort: LibrarySearchSort
    let grid: Bool
    let shelf: Bool
    let featureViewport: CGSize?
    let configuration: FreeLibraryConfiguration
    let filters: UnifiedSearchFilters
    let collections: [UnifiedSearchFacetOption]
    @StateObject private var model = CombinedCatalogModel()
    @EnvironmentObject private var store: LibraryStore
    @State private var command = 0
    @State private var retry = false
    @State private var loaded = false

    private var term: CatalogSearchTerm { .init(query) }
    private var request: UnifiedSearchRequest { .init(query: term.title, filters: filters) }
    private var cardWidth: CGFloat {
        #if os(tvOS)
        250
        #else
        138
        #endif
    }
    private var sportsHits: [CatalogHit] {
        guard scope.includesChannels, !filters.hasFacets, !store.preview, store.session != nil,
              term.title.count >= 2, let feed = sports.feed else { return [] }
        let needle = CatalogHit.normalize(term.title)
        guard !needle.isEmpty else { return [] }
        return SportsSchedule.broadcasts(feed, now: Date()).filter { $0.matchesSearch(needle) }.map(CatalogHit.sport)
    }
    var body: some View {
        let parsed = term
        let works = CatalogWork.grouped(model.hits + sportsHits, query: parsed.title, sort: sort, sourceRanks: model.sourceRanks)
            .filter(parsed.includes)
        let family = sort == .relevance && !filters.hasFacets && parsed.year == nil &&
            [.all, .movies, .tvShows, .libraryOnly].contains(scope)
            ? CatalogFamily.matching(parsed.title, works: works, collections: collections) : nil
        let grouped = Set(family?.works.map(\.id) ?? [])
        let visibleWorks = works.filter { !grouped.contains($0.id) }
        // Attach the request once. A task on Group runs on each child, including
        // transient spinners and newly inserted results.
        LazyVStack(alignment: .leading, spacing: 16) {
            if let family { familyLink(family) }
            if let year = parsed.year {
                Text("Release year " + String(year)).font(.caption).foregroundStyle(.secondary)
            }
            if shelf {
                let featured = featureViewport == nil ? nil : works.first(where: { $0.canFeatureFreeFilm })
                if let featured, let viewport = featureViewport, case .free(let source, let item) = featured.first {
                    FreeLibraryCardLink(item: item, source: source) {
                        HomeFeatureCard(title: item.title, subtitle: item.creator, viewport: viewport) {
                            FreeLibraryArtwork(item: item)
                        } actions: {
                            Label(store.publicResumeTicks(item.mediaItem) > 0 ? "Resume" : "Play", systemImage: "play.fill")
                                .font(.headline).padding(.horizontal, 26).padding(.vertical, 12)
                                .foregroundStyle(BluefinStyle.background).background(BluefinStyle.text, in: Capsule())
                        }
                        .clipShape(RoundedRectangle(cornerRadius: 18))
                    }
                    .padding(.horizontal, 24)
                    .accessibilityIdentifier("featuredFreeFilm")
                }
                ForEach(CatalogShelf.allCases, id: \.self) { category in
                    let items = works.filter { category.contains($0.first.kind) && $0.id != featured?.id }
                    if !items.isEmpty {
                        VStack(alignment: .leading, spacing: 12) {
                            Text(category.rawValue).font(.title2.bold())
                                .accessibilityAddTraits(.isHeader).padding(.horizontal, 24)
                            ScrollView(.horizontal, showsIndicators: false) {
                                LazyHStack(alignment: .top, spacing: 24) {
                                    ForEach(items.prefix(12)) { work in
                                        card(work).frame(width: cardWidth).bluefinMediaCardStyle()
                                    }
                                }.padding(.horizontal, 24).padding(.vertical, 16)
                            }
                        }
                    }
                }
                if !works.isEmpty || model.registryFailed || !model.failed.isEmpty || model.more {
                    NavigationLink(destination: FreeLibraryDirectoryView()) {
                        Label("Browse free libraries", systemImage: "books.vertical")
                    }
                    .bluefinActionStyle().padding(.horizontal, 24)
                    .accessibilityIdentifier("homeFreeLibraries")
                }
            } else if grid {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: cardWidth), spacing: 24, alignment: .top)], alignment: .leading, spacing: 24) {
                    ForEach(visibleWorks) { work in card(work).bluefinMediaCardStyle() }
                }
            } else {
                ForEach(visibleWorks) { work in
                    card(work).bluefinMediaCardStyle()
                }
            }
            if (!loaded || model.busy) && (!shelf || works.isEmpty) {
                ProgressView(query.isEmpty ? "Loading library" : "Searching")
            }
            if loaded && !model.busy && works.isEmpty && !shelf && family == nil {
                if grid && query.isEmpty && model.failed.isEmpty && !model.registryFailed {
                    VStack(alignment: .leading, spacing: 14) {
                        Label(scope == .tvShows ? "Find your favorite shows" : "Find a movie",
                              systemImage: scope == .tvShows ? "tv" : "film").font(.title2.bold())
                        Text("Choose a source or connect a library to see titles here.").foregroundStyle(.secondary)
                        NavigationLink(destination: LibrarySourcePicker().bluefinBackNavigation()) {
                            Label("Add a source", systemImage: "plus.circle")
                        }.bluefinActionStyle()
                    }
                    .padding(24).frame(maxWidth: .infinity, alignment: .leading)
                    .background(BluefinStyle.secondaryBackground, in: RoundedRectangle(cornerRadius: 18))
                } else {
                    Text(query.isEmpty ? "No titles available." : "No matching titles.").foregroundStyle(.secondary)
                }
            }
            if !shelf && model.more && !model.busy {
                Button("Load more results") { retry = false; command += 1 }
            }
            if !shelf && (!model.failed.isEmpty || model.registryFailed) {
                let failed = model.failed + (model.registryFailed ? ["Library sources"] : [])
                Text("Unavailable: " + failed.joined(separator: ", ")).font(.footnote).foregroundStyle(.secondary)
                Button("Retry unavailable sources") { retry = true; command += 1 }.disabled(model.busy)
            }
            if !grid && !shelf && !query.isEmpty {
                let local = works.compactMap { work -> MediaItem? in
                    if case .library(let item) = work.first { return item }; return nil
                }
                if !local.isEmpty {
                    LocalAssistanceSearchSection(query: query, candidates: Array(local.prefix(12)), loadedContext: store.accountContext)
                }
            }
        }
        .task(id: command) {
            if !loaded {
                await model.start(request, store: store, configuration: configuration, freeOnly: shelf)
                if !Task.isCancelled { loaded = true }
            } else {
                await model.advance(request, store: store, configuration: configuration, retry: retry)
            }
        }
    }

    private func familyLink(_ family: CatalogFamily) -> some View {
        NavigationLink {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 22) {
                    Text(family.title).font(.title.bold())
                    if !family.collections.isEmpty {
                        CatalogRibbon(title: "Collections") {
                            ForEach(family.collections) { value in
                                CatalogDestinationTile(name: value.name, entity: MediaItem(Id: value.id, Name: value.name, Type: "BoxSet"),
                                                       filters: .init(collectionID: value.id))
                            }
                        }
                    }
                    ForEach(family.children, id: \.self) { child in
                        let entries = family.works.filter { (CatalogHit.normalize($0.first.title) + " ").hasPrefix(child + " ") }
                        let name = entries.first?.first.title.split(whereSeparator: \.isWhitespace)
                            .prefix(child.split(separator: " ").count).joined(separator: " ")
                        familyShelf(name ?? child.capitalized, entries)
                    }
                    familyShelf("Movies", family.works.filter { $0.first.kind == "movie" })
                    familyShelf("TV Shows", family.works.filter { $0.first.kind == "series" })
                    if model.more { Button("Load more titles") { retry = false; command += 1 }.bluefinActionStyle() }
                }.padding(24)
            }.bluefinScreenSurface().bluefinBackNavigation()
        } label: {
            HStack(spacing: 18) {
                HStack(spacing: 2) {
                    if let collection = family.collections.first {
                        Artwork(item: .init(Id: collection.id, Name: collection.name, Type: "BoxSet"), backdrop: true)
                    } else {
                        ForEach(family.works.prefix(3)) { entry in
                            Color.clear.overlay { picture(entry.first) }.clipped()
                        }
                    }
                }
                .frame(width: cardWidth, height: cardWidth * 9 / 16)
                .clipShape(RoundedRectangle(cornerRadius: 14))
                VStack(alignment: .leading) {
                    Text(family.title).font(.headline).lineLimit(2)
                    Text(family.collections.isEmpty ? "Related titles" : "Collections & titles")
                        .font(.caption).lineLimit(2)
                }
                Spacer(minLength: 2)
                Image(systemName: "chevron.right")
            }
        }.bluefinMediaCardStyle().accessibilityIdentifier("catalogFamily")
    }

    @ViewBuilder private func familyShelf(_ title: String, _ works: [CatalogWork]) -> some View {
        if !works.isEmpty {
            CatalogRibbon(title: title) {
                ForEach(works) { work in
                    card(work, poster: true).frame(width: cardWidth).bluefinMediaCardStyle()
                }
            }
        }
    }

    @ViewBuilder private func card(_ work: CatalogWork, poster: Bool = false) -> some View {
        if work.hits.count == 1 {
            CatalogHitLink(hit: work.first, query: query) { label(work, poster: poster) }
        } else {
            NavigationLink {
                List {
                    if let item = work.discovery {
                        ServerDiscoverySections(item: item)
                    }
                    Section("Sources") {
                        ForEach(work.hits) { hit in
                            if hit.id != work.discovery.map({ "discovery:" + $0.id }) {
                                CatalogHitLink(hit: hit, query: query) {
                                    VStack(alignment: .leading) {
                                        Text(hit.source).font(.headline)
                                        Text(hit.subtitle).foregroundStyle(.secondary)
                                    }
                                }
                            }
                        }
                    }
                }.navigationTitle(work.first.title)
            } label: { label(work, poster: poster) }
        }
    }
    @ViewBuilder private func label(_ work: CatalogWork, poster: Bool) -> some View {
        if grid || shelf || poster {
            VStack(alignment: .leading, spacing: 6) {
                let ratio: CGFloat = shelf && CatalogShelf.audio.contains(work.first.kind) ? 1 :
                    (shelf && work.first.kind == "movie" ? 16 / 9 : 2 / 3)
                Color.clear.aspectRatio(ratio, contentMode: .fit)
                    .overlay { picture(work.first) }
                    .overlay(alignment: .bottom) {
                        if case .library(let item) = work.first, item.progress > 0 {
                            ProgressView(value: item.progress).tint(BluefinStyle.accent).padding(12)
                                .background(LinearGradient(colors: [.clear, BluefinStyle.deepNavy.opacity(0.65)], startPoint: .top, endPoint: .bottom))
                                .accessibilityHidden(true)
                        }
                    }
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                Text(work.first.title).font(.subheadline.weight(.semibold)).lineLimit(2)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if !grid {
                    Text(work.subtitle).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
            }
        } else {
            HStack(spacing: 14) {
                picture(work.first).frame(width: 46, height: 64).clipped()
                VStack(alignment: .leading, spacing: 4) {
                    Text(work.first.title).font(.headline)
                    Text(work.subtitle).font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
                    Text(work.sources + (work.requested ? " · Requested" : (work.discovery?.actions.isEmpty == false ? " · Request available" : ""))).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
            }
        }
    }
    @ViewBuilder private func picture(_ hit: CatalogHit) -> some View {
        if case .library(let item) = hit {
            Artwork(item: item, thumbnailWidth: grid || shelf ? 480 : 160)
        } else if case .free(_, let item) = hit {
            FreeLibraryArtwork(item: item)
        } else {
            AsyncImage(url: hit.artwork) { image in image.resizable().scaledToFit() } placeholder: {
                ZStack {
                    BluefinStyle.secondaryBackground
                    Image(systemName: hit.kind == "series" ? "tv" : (hit.kind == "movie" ? "film" : "rectangle.stack"))
                        .foregroundStyle(.secondary)
                }
            }.accessibilityHidden(true)
        }
    }
}

private struct CatalogHitLink<Content: View>: View {
    let hit: CatalogHit
    let query: String
    @ViewBuilder let label: () -> Content
    @EnvironmentObject private var store: LibraryStore
    @ViewBuilder var body: some View {
        switch hit {
        case .channel(let station):
            NavigationLink(destination: PublicLiveChannelDetail(channel: station), label: label)
        case .sport(let option):
            SportsWatchButton(option: option, label: label).id(option.id + store.accountContext.uuidString)
        case .library(let item):
            if item.Type == "Audio" {
                Button {
                    let context = store.accountContext
                    Task {
                        guard store.accountContext == context else { return }
                        await store.playMusic([item])
                        if !query.isEmpty, store.accountContext == context {
                            await store.recordHomeSearch(query: query, selectedItem: item)
                        }
                    }
                } label: { label() }
            } else {
                MediaCardLink(item: item, query: query, label: label)
            }
        case .free(let source, let item):
            FreeLibraryCardLink(item: item, source: source, label: label)
        case .hosted(let item):
            NavigationLink(destination: HostedCatalogDetail(item: item), label: label)
        case .music(let item):
            NavigationLink(destination: PublicMusicDetailView(initial: item), label: label)
        case .discovery(let item):
            NavigationLink(destination: ServerDiscoveryDetail(item: item), label: label)
        case .publicTitle(let catalog, let item):
            NavigationLink {
                PublicTitleProviderChoices(catalogID: item.sourceUrl.lastPathComponent,
                    kind: catalog == .film ? "movie" : "series", initialEvidence: item.libraryEvidence,
                    title: item.title, subtitle: [item.year, catalog.provider].compactMap { $0 }.joined(separator: " · "),
                    artwork: item.artwork, artworkCredit: item.artworkCredit, overview: item.description,
                    initialLinks: item.links ?? [], icon: catalog.icon)
            } label: { label() }
        }
    }
}

struct HostedCatalogDetail: View {
    let item: HostedCatalogPage.Title
    @StateObject private var matches = CatalogLibraryModel()
    var body: some View {
        List {
            Section {
                if let year = item.year { Text(String(year)) }
                if let summary = item.summary, !summary.isEmpty { Text(summary) }
                if let credit = item.artwork { Link(credit.credit, destination: credit.sourceUrl) }
            }
            CatalogLibrarySection(identity: item.identity, model: matches)
            if let reference = CatalogOfferReference(identity: item.identity) {
                Section("Availability") { CatalogOfferPanel(reference: reference) }
            }
        }.navigationTitle(item.title)
    }
}
