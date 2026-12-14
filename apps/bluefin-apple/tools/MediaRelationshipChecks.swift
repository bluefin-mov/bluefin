import Foundation

// Host-only transport/data adapters. The relationship models and LibraryStore
// extension under test are the unchanged production MediaRelationships.swift.
struct MediaItem: Codable, Hashable, Sendable {
    let Id: String
    var Name: String?
    var `Type`: String?
    static func identityKey(_ value: String) -> String { value }
}
struct ItemPage: Codable, Sendable { let Items: [MediaItem]; let TotalRecordCount: Int? }
enum MediaPageWindow { static let pageSize = 60 }
struct HostedCatalogPage {
    struct Title: Decodable, Sendable, Hashable {
        struct Identifier: Decodable, Sendable, Hashable { let kind: String; let value: Int }
        let id: Identifier
        let title: String
    }
}
enum BluefinError: LocalizedError {
    case message(String)
    var errorDescription: String? { if case .message(let value) = self { return value }; return nil }
}
@MainActor final class LibraryStore {
    var preview = false
    var signingOut = false
    var accountContext = UUID()
    var networkCalls = 0
    func authenticated<T: Decodable & Sendable>(_ operation: String, fields: [String: Any] = [:]) async throws -> T {
        networkCalls += 1
        return try JSONDecoder().decode(T.self, from: Data(#"{"Series":null,"Collection":null,"Items":[],"TotalRecordCount":0}"#.utf8))
    }
}

@main struct MediaRelationshipChecks {
    @MainActor static func main() async throws {
        let reference = MovieFranchiseReference(id: .init(kind: "tmdbCollection", value: 7), title: "Exact series")
        let model = MediaRelationshipsModel()
        let old = MediaRelationshipRequest(itemID: "episode", type: "Episode", account: UUID())
        let current = MediaRelationshipRequest(itemID: "episode", type: "Episode", account: UUID())
        func api(_ series: @escaping @MainActor (String) async throws -> SeriesRelationship) -> MediaRelationshipsModel.API {
            .init(series: series, collections: { _ in .init(Items: [], TotalRecordCount: 0) },
                franchise: { _ in .init(Collection: nil) })
        }
        var pending: CheckedContinuation<SeriesRelationship, Never>?
        let delayed = Task { await model.load(old, api: api { _ in
            await withCheckedContinuation { pending = $0 }
        }) }
        while pending == nil { await Task.yield() }
        await model.load(current, api: api { _ in .init(Series: .init(Id: "canonical", Type: "Series")) })
        pending?.resume(returning: .init(Series: .init(Id: "old-series", Type: "Series")))
        await delayed.value
        precondition(model.series?.Id == "canonical" && model.request == current, "An old account published its series")
        let cancelled = Task { await model.load(old, api: api { _ in .init(Series: nil) }) }
        cancelled.cancel()
        await cancelled.value
        precondition(model.series?.Id == "canonical", "A cancelled queued task cleared current results")
        model.cancel()
        precondition(model.series == nil && model.request == nil)

        await model.load(.init(itemID: "movie", type: "Movie", account: UUID()), api: .init(
            series: { _ in .init(Series: nil) },
            collections: { _ in .init(Items: [], TotalRecordCount: 0) },
            franchise: { _ in .init(Collection: reference) }))
        precondition(model.collections.isEmpty && model.franchise == reference, "Exact franchise requires a BoxSet")

        let films = MovieFranchiseModel()
        var offsets: [Int] = []
        await films.load(.init(reference: reference, account: UUID(), excludingTMDB: "62")) { _, start, limit in
            offsets.append(start)
            let end = min(125, start + limit)
            return .init(collection: reference,
                results: ((start + 1)...end).map { .init(id: .init(kind: "tmdbMovie", value: $0), title: "Film \($0)") },
                nextStartIndex: end < 125 ? end : nil, totalResults: 125)
        }
        await films.loadMore(); await films.loadMore()
        precondition(offsets == [0, 60, 120] && films.films.count == 124 && films.nextStart == nil,
            "The excluded movie truncated a later page")
        precondition(films.films.last?.id.value == 125 && !films.films.contains { $0.id.value == 62 })
        await films.load(.init(reference: reference, account: UUID(), excludingTMDB: nil)) { _, _, _ in
            .init(collection: reference, results: [], nextStartIndex: nil, totalResults: 100)
        }
        precondition(films.problem != nil, "An incomplete page silently ended the franchise")
        let wrong = MovieFranchiseReference(id: .init(kind: "tmdbCollection", value: 8), title: reference.title)
        await films.load(.init(reference: reference, account: UUID(), excludingTMDB: nil)) { _, _, _ in
            .init(collection: wrong, results: [], nextStartIndex: nil, totalResults: 0)
        }
        precondition(films.problem != nil, "Same-name collection substituted a different identity")

        let store = LibraryStore()
        let captured = store.mediaRelationshipsAPI
        store.accountContext = UUID()
        do {
            _ = try await captured.series("episode")
            preconditionFailure("A saved relationship request used the replacement account")
        } catch is CancellationError {}
        precondition(store.networkCalls == 0, "The old request reached the replacement account")

        print("PASS: account result fencing; cancellation; exact franchise without BoxSet; 125-film pagination excluding current; incomplete/wrong-ID rejection; original-account transport ownership")
    }
}
