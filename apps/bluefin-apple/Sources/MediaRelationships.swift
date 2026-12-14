import Foundation
import Combine

/// Canonical endpoints determine membership and order. A parent is never guessed from a title.
enum RelatedMediaList: Hashable, Sendable {
    case seasons(series: String)
    case episodes(series: String, season: String?)
    case collections(item: String)
    case collectionMovies(collection: String, excluding: String?)
    case franchiseMovies(collection: String, excluding: String?)

    var operation: String {
        switch self {
        case .seasons: return "seriesSeasons"
        case .episodes: return "seriesEpisodes"
        case .collections: return "itemCollections"
        case .collectionMovies: return "collectionMovies"
        case .franchiseMovies: return "movieFranchiseLibrary"
        }
    }
    var fields: [String: Any] {
        switch self {
        case .seasons(let id): return ["seriesId": id]
        case .episodes(let series, let season):
            var values: [String: Any] = ["seriesId": series]
            if let season { values["seasonId"] = season }
            return values
        case .collections(let id): return ["itemId": id]
        case .collectionMovies(let collection, let excluding), .franchiseMovies(let collection, let excluding):
            var values: [String: Any] = ["collectionId": collection]
            if let excluding { values["excludeItemId"] = excluding }
            return values
        }
    }
}

struct SeriesRelationship: Decodable, Sendable { let Series: MediaItem? }

struct MovieFranchiseReference: Decodable, Hashable, Sendable {
    struct Identifier: Decodable, Hashable, Sendable { let kind: String; let value: UInt64 }
    let id: Identifier
    let title: String
    var collectionID: String { String(id.value) }
    var valid: Bool {
        id.kind == "tmdbCollection" && id.value > 0 && id.value < 1_000_000_000_000_000
            && !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && title.count <= 256 && !title.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains)
    }
}
struct MovieFranchiseRelationship: Decodable, Sendable { let Collection: MovieFranchiseReference? }

struct MediaRelationshipRequest: Hashable, Sendable {
    let itemID: String
    let type: String
    let account: UUID
}

/// Owns relationship results independently of whichever detail card started the request.
@MainActor final class MediaRelationshipsModel: ObservableObject {
    struct API {
        var series: @MainActor (String) async throws -> SeriesRelationship
        var collections: @MainActor (String) async throws -> ItemPage
        var franchise: @MainActor (String) async throws -> MovieFranchiseRelationship
    }
    @Published private(set) var request: MediaRelationshipRequest?
    @Published private(set) var series: MediaItem?
    @Published private(set) var collections: [MediaItem] = []
    @Published private(set) var collectionTotal = 0
    @Published private(set) var franchise: MovieFranchiseReference?
    @Published private(set) var loading = false
    @Published private(set) var seriesProblem: String?
    @Published private(set) var collectionsProblem: String?
    @Published private(set) var franchiseProblem: String?
    private var generation = UUID()

    func load(_ request: MediaRelationshipRequest, api: API) async {
        guard !Task.isCancelled else { return }
        cancel()
        self.request = request
        let current = generation
        loading = true
        defer { if generation == current { loading = false } }
        if request.type == "Episode" || request.type == "Season" {
            do {
                let result = try await api.series(request.itemID)
                guard owns(request, generation: current) else { return }
                series = result.Series
            } catch is CancellationError {} catch {
                guard owns(request, generation: current) else { return }
                seriesProblem = error.localizedDescription
            }
        } else if request.type == "Movie" {
            do {
                let page = try await api.collections(request.itemID)
                guard owns(request, generation: current) else { return }
                var seen = Set<String>()
                collections = page.Items.filter { seen.insert(MediaItem.identityKey($0.Id)).inserted }
                collectionTotal = max(page.TotalRecordCount ?? page.Items.count, page.Items.count)
            } catch is CancellationError { return } catch {
                guard owns(request, generation: current) else { return }
                collectionsProblem = error.localizedDescription
            }
            do {
                let result = try await api.franchise(request.itemID)
                guard owns(request, generation: current) else { return }
                if let reference = result.Collection {
                    guard reference.valid else {
                        throw BluefinError.message("The library returned an invalid film series.")
                    }
                    franchise = reference
                }
            } catch is CancellationError {} catch {
                guard owns(request, generation: current) else { return }
                franchiseProblem = error.localizedDescription
            }
        }
    }

    private func owns(_ request: MediaRelationshipRequest, generation: UUID) -> Bool {
        self.generation == generation && self.request == request && !Task.isCancelled
    }

    func cancel() {
        generation = UUID()
        request = nil
        series = nil; collections = []; collectionTotal = 0; franchise = nil
        seriesProblem = nil; collectionsProblem = nil; franchiseProblem = nil; loading = false
    }
}

struct MovieFranchisePage: Decodable, Sendable {
    let collection: MovieFranchiseReference
    let results: [HostedCatalogPage.Title]
    let nextStartIndex: Int?
    let totalResults: Int
}

@MainActor final class MovieFranchiseModel: ObservableObject {
    struct Request: Hashable {
        let reference: MovieFranchiseReference
        let account: UUID
        let excludingTMDB: String?
    }
    typealias Loader = @MainActor (String, Int, Int) async throws -> MovieFranchisePage
    @Published private(set) var request: Request?
    @Published private(set) var films: [HostedCatalogPage.Title] = []
    @Published private(set) var nextStart: Int?
    @Published private(set) var loading = false
    @Published private(set) var problem: String?
    @Published private(set) var title: String?
    private var generation = UUID()
    private var loader: Loader?

    func load(_ request: Request, loader: @escaping Loader) async {
        guard !Task.isCancelled else { return }
        cancel()
        guard request.reference.valid else { return }
        self.request = request
        self.loader = loader
        nextStart = 0
        await loadMore()
    }

    func loadMore() async {
        guard let request, let loader, let start = nextStart, !loading, !Task.isCancelled else { return }
        let current = generation
        loading = true; problem = nil
        defer { if generation == current { loading = false } }
        do {
            let page = try await loader(request.reference.collectionID, start, MediaPageWindow.pageSize)
            try Task.checkCancellation()
            guard current == generation, self.request == request else { return }
            guard page.collection.valid, page.collection.id == request.reference.id,
                  page.results.count <= MediaPageWindow.pageSize, page.totalResults <= 4096,
                  page.totalResults >= 0,
                  !page.results.isEmpty || start >= page.totalResults,
                  page.results.isEmpty || start + page.results.count <= page.totalResults,
                  page.nextStartIndex == (start + page.results.count < page.totalResults ? start + page.results.count : nil),
                  page.nextStartIndex.map({ $0 > start }) ?? true,
                  page.results.allSatisfy({ $0.id.kind == "tmdbMovie" && $0.id.value > 0 }) else {
                throw BluefinError.message("The catalog returned an invalid film-series page.")
            }
            for film in page.results where String(film.id.value) != request.excludingTMDB
                && !films.contains(where: { $0.id == film.id }) {
                films.append(film)
            }
            title = page.collection.title
            // The cursor counts provider rows, including the excluded current film.
            nextStart = page.nextStartIndex
        } catch is CancellationError {} catch {
            guard current == generation, self.request == request, !Task.isCancelled else { return }
            problem = error.localizedDescription
        }
    }

    func cancel() {
        generation = UUID()
        request = nil; loader = nil; films = []; nextStart = nil
        loading = false; problem = nil; title = nil
    }
}

extension LibraryStore {
    func relatedItems(_ list: RelatedMediaList, start: Int = 0,
                      limit: Int = MediaPageWindow.pageSize) async throws -> ItemPage {
        if preview { return .init(Items: [], TotalRecordCount: 0) }
        var fields = list.fields
        fields["startIndex"] = start; fields["limit"] = limit
        return try await authenticated(list.operation, fields: fields)
    }

    func seriesRelationship(itemID: String) async throws -> SeriesRelationship {
        if preview { return .init(Series: nil) }
        return try await authenticated("seriesRelationship", fields: ["itemId": itemID])
    }

    func movieFranchise(itemID: String) async throws -> MovieFranchiseRelationship {
        if preview { return .init(Collection: nil) }
        return try await authenticated("movieFranchise", fields: ["itemId": itemID])
    }

    func franchiseFilms(collectionID: String, start: Int, limit: Int) async throws -> MovieFranchisePage {
        try await authenticated("movieFranchiseCatalog",
            fields: ["collectionId": collectionID, "startIndex": start, "limit": limit])
    }

    var mediaRelationshipsAPI: MediaRelationshipsModel.API {
        let context = accountContext
        return .init(series: { [weak self] id in
            guard let self, self.accountContext == context, !self.signingOut else { throw CancellationError() }
            return try await self.seriesRelationship(itemID: id)
        }, collections: { [weak self] id in
            guard let self, self.accountContext == context, !self.signingOut else { throw CancellationError() }
            return try await self.relatedItems(.collections(item: id))
        }, franchise: { [weak self] id in
            guard let self, self.accountContext == context, !self.signingOut else { throw CancellationError() }
            return try await self.movieFranchise(itemID: id)
        })
    }
}
