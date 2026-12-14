import XCTest
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

@MainActor final class MediaRelationshipsTests: XCTestCase {
    private func reference(_ id: UInt64 = 7) -> MovieFranchiseReference {
        .init(id: .init(kind: "tmdbCollection", value: id), title: "Exact film series")
    }
    private func api(series: @escaping @MainActor (String) async throws -> SeriesRelationship) -> MediaRelationshipsModel.API {
        .init(series: series, collections: { _ in .init(Items: [], TotalRecordCount: 0) },
            franchise: { _ in .init(Collection: nil) })
    }

    func testEpisodeKeepsCanonicalSeasonAndSeriesMetadata() throws {
        let item = try JSONDecoder().decode(MediaItem.self,
            from: Data(#"{"Id":"episode","Type":"Episode","SeriesName":"Series title","SeriesId":"series","SeasonId":"season","ParentId":"season"}"#.utf8))
        XCTAssertEqual(item.SeriesId, "series")
        XCTAssertEqual(item.SeasonId, "season")
        XCTAssertEqual(item.SeriesName, "Series title")
        XCTAssertEqual(item.ParentId, "season")
        XCTAssertEqual(item.displayTitle, "Series title")
    }

    func testSeriesResultCannotPublishAfterTheAccountChanges() async {
        let model = MediaRelationshipsModel()
        let old = MediaRelationshipRequest(itemID: "episode", type: "Episode", account: UUID())
        let current = MediaRelationshipRequest(itemID: "episode", type: "Episode", account: UUID())
        var pending: CheckedContinuation<SeriesRelationship, Never>?
        let first = Task { await model.load(old, api: api { _ in
            await withCheckedContinuation { pending = $0 }
        }) }
        while pending == nil { await Task.yield() }
        await model.load(current, api: api { _ in
            .init(Series: .init(Id: "visible-series", Name: "Current", Type: "Series"))
        })
        pending?.resume(returning: .init(Series: .init(Id: "old-series", Name: "Old", Type: "Series")))
        await first.value
        XCTAssertEqual(model.request, current)
        XCTAssertEqual(model.series?.Id, "visible-series")
        XCTAssertFalse(model.loading)
    }

    func testCancelledRelationshipCannotReappearAfterNavigatingAway() async {
        let model = MediaRelationshipsModel()
        var pending: CheckedContinuation<SeriesRelationship, Never>?
        let task = Task { await model.load(.init(itemID: "episode", type: "Episode", account: UUID()),
            api: api { _ in await withCheckedContinuation { pending = $0 } }) }
        while pending == nil { await Task.yield() }
        model.cancel()
        pending?.resume(returning: .init(Series: .init(Id: "series", Type: "Series")))
        await task.value
        XCTAssertNil(model.request)
        XCTAssertNil(model.series)
    }

    func testCancelledQueuedLoadCannotClearCurrentRelationships() async {
        let model = MediaRelationshipsModel()
        let request = MediaRelationshipRequest(itemID: "episode", type: "Episode", account: UUID())
        await model.load(request, api: api { _ in .init(Series: .init(Id: "series", Type: "Series")) })
        let cancelled = Task { await model.load(request, api: api { _ in .init(Series: nil) }) }
        cancelled.cancel()
        await cancelled.value
        XCTAssertEqual(model.series?.Id, "series")
        XCTAssertEqual(model.request, request)
    }

    func testMovieWithNoBoxSetRetainsItsExactProviderSeries() async {
        let model = MediaRelationshipsModel()
        let ref = reference()
        await model.load(.init(itemID: "movie", type: "Movie", account: UUID()), api: .init(
            series: { _ in .init(Series: nil) },
            collections: { _ in .init(Items: [], TotalRecordCount: 0) },
            franchise: { _ in .init(Collection: ref) }))
        XCTAssertTrue(model.collections.isEmpty)
        XCTAssertEqual(model.franchise, ref)
    }

    func testMultipleCollectionMembershipKeepsServerOrderAndMorePageCount() async {
        let model = MediaRelationshipsModel()
        let first = MediaItem(Id: "first", Name: "First collection", Type: "BoxSet")
        let second = MediaItem(Id: "second", Name: "Second collection", Type: "BoxSet")
        await model.load(.init(itemID: "movie", type: "Movie", account: UUID()), api: .init(
            series: { _ in .init(Series: nil) },
            collections: { _ in .init(Items: [first, second], TotalRecordCount: 65) },
            franchise: { _ in .init(Collection: nil) }))
        XCTAssertEqual(model.collections.map(\.Id), ["first", "second"])
        XCTAssertEqual(model.collectionTotal, 65)
        XCTAssertNil(model.franchise)
    }

    func testFranchiseCursorIncludesTheExcludedCurrentFilmBeyondFirstPage() async {
        let model = MovieFranchiseModel()
        let ref = reference()
        var offsets: [Int] = []
        await model.load(.init(reference: ref, account: UUID(), excludingTMDB: "62")) { _, start, limit in
            offsets.append(start)
            let end = min(125, start + limit)
            let films = ((start + 1)...end).map { id in
                HostedCatalogPage.Title(id: .init(kind: "tmdbMovie", value: id),
                    title: "Film \(id)", year: 1800 + id, summary: nil, artwork: nil, imdbId: nil)
            }
            return .init(collection: ref, results: films, nextStartIndex: end < 125 ? end : nil, totalResults: 125)
        }
        await model.loadMore()
        await model.loadMore()
        XCTAssertEqual(offsets, [0, 60, 120])
        XCTAssertEqual(model.films.count, 124)
        XCTAssertEqual(model.films.first?.id.value, 1)
        XCTAssertEqual(model.films.last?.id.value, 125)
        XCTAssertFalse(model.films.contains { $0.id.value == 62 })
        XCTAssertNil(model.nextStart)
    }

    func testFranchiseRejectsSameNameWithDifferentIdentityAndInvalidPagination() async {
        let model = MovieFranchiseModel()
        let ref = reference()
        await model.load(.init(reference: ref, account: UUID(), excludingTMDB: nil)) { _, _, _ in
            .init(collection: self.reference(8), results: [], nextStartIndex: nil, totalResults: 0)
        }
        XCTAssertNotNil(model.problem)
        XCTAssertTrue(model.films.isEmpty)
        await model.load(.init(reference: ref, account: UUID(), excludingTMDB: nil)) { _, _, _ in
            .init(collection: ref, results: [], nextStartIndex: nil, totalResults: 120)
        }
        XCTAssertNotNil(model.problem)
        XCTAssertTrue(model.films.isEmpty)
    }

    func testEpisodeListUsesAnExplicitSeriesAndSeasonWithoutTreatingParentAsSeries() {
        let list = RelatedMediaList.episodes(series: "canonical-series", season: "season")
        XCTAssertEqual(list.operation, "seriesEpisodes")
        XCTAssertEqual(list.fields["seriesId"] as? String, "canonical-series")
        XCTAssertEqual(list.fields["seasonId"] as? String, "season")
        let related = RelatedMediaList.collectionMovies(collection: "collection", excluding: "current")
        XCTAssertEqual(related.fields["excludeItemId"] as? String, "current")
    }
}
