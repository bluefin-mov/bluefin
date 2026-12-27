import XCTest
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

final class MusicAssistantPlaylistTests: XCTestCase {
    private func track(_ position: Int) -> MusicAssistantTrack {
        MusicAssistantTrack(id: "playlist-17-\(position)", uri: "library://track/42", title: "Morning",
            artist: "Artist", album: "Studio", duration: 120, available: true, provider: "library",
            position: UInt64(position), match: MusicAssistantRecording(id: "ma-\(position)", title: "Morning",
                artists: ["Artist"], album: "Studio", version: "Live", isrc: nil, durationMs: 120000, explicit: false))
    }

    func testLegacyKeychainCapabilitiesDecodeBeforeReconnecting() throws {
        let data = Data("""
        {"library":true,"search":false,"players":true,"queue":false,"play":true,
         "resume":false,"pause":true,"next":false,"previous":false,"stop":false}
        """.utf8)
        let saved = try JSONDecoder().decode(MusicAssistantCapabilities.self, from: data)
        XCTAssertNil(saved.playlists)
        XCTAssertNil(saved.favorites)
        XCTAssertTrue(saved.library && saved.play)
    }

    func testFavoriteSongsRejectRepeatedLibraryRowsAcrossPagesWithoutChangingReview() throws {
        var entries = [MusicAssistantTrack]()
        try MusicAssistantReview.append(.init(items: [track(1)], nextOffset: 1, hasMore: false),
                                        to: &entries, collection: .favorites)
        XCTAssertThrowsError(try MusicAssistantReview.append(.init(items: [track(2)], nextOffset: 2, hasMore: false),
                                                            to: &entries, collection: .favorites))
        XCTAssertEqual(entries, [track(1)])
        try MusicAssistantReview.append(.init(items: [], nextOffset: 1, hasMore: false),
                                        to: &entries, collection: .favorites)
        XCTAssertEqual(entries.count, 1)
    }

    func testOnlyMetadataReachesTheMatchRequest() throws {
        let metadata = try XCTUnwrap(track(1).match)
        let json = try JSONSerialization.jsonObject(with: JSONEncoder().encode(metadata))
        let fields = try XCTUnwrap(json as? [String: Any])
        XCTAssertEqual(Set(fields.keys), ["id", "title", "artists", "album", "version", "durationMs", "explicit"])
        XCTAssertEqual(fields["id"] as? String, "ma-1")
        XCTAssertEqual(fields["version"] as? String, "Live")
    }

    func testFullPagesNeedAnEndAndNeverTruncateForCreate() throws {
        var entries: [MusicAssistantTrack] = []
        for offset in stride(from: 0, to: 200, by: 50) {
            let rows = ((offset + 1)...(offset + 50)).map(track)
            try MusicAssistantReview.append(.init(items: rows, nextOffset: UInt64(offset + 50), hasMore: true),
                to: &entries)
        }
        try MusicAssistantReview.append(.init(items: [], nextOffset: 200, hasMore: false), to: &entries)
        XCTAssertThrowsError(try MusicAssistantReview.append(.init(items: [track(201)], nextOffset: 201,
            hasMore: false), to: &entries))
        XCTAssertEqual(entries.count, 200)
        entries.removeAll()
        for page in [
            MusicAssistantTrackPage(items: [track(2)], nextOffset: 1, hasMore: false),
            MusicAssistantTrackPage(items: [track(1)], nextOffset: 0, hasMore: false),
            MusicAssistantTrackPage(items: [], nextOffset: 0, hasMore: true)
        ] {
            XCTAssertThrowsError(try MusicAssistantReview.append(page, to: &entries))
        }
        XCTAssertTrue(entries.isEmpty)
    }

    func testOnlyReviewedMatchesSurviveInOrderIncludingRepeats() {
        let list = MusicAssistantPlaylist(id: "17", title: "Evening", dynamic: false, available: true)
        let first = "00000000-0000-0000-0000-000000000001"
        let second = "00000000-0000-0000-0000-000000000002"
        let results: [MusicAssistantReview.Match] = [.init(kind: .matched, id: first),
            .init(kind: .ambiguous, id: nil), .init(kind: .matched, id: second),
            .init(kind: .missing, id: nil), .init(kind: .matched, id: first)]
        let entries = (1...5).map(track)
        let review = MusicAssistantReview(playlist: list,
            rows: zip(entries, results).map { MusicAssistantReview.Row(track: $0.0, result: $0.1) })
        XCTAssertEqual(review.ids, [first, second, first])
        XCTAssertEqual(review.missing, 1)
        XCTAssertEqual(review.ambiguous, 1)
        XCTAssertTrue(review.confirms(entries))
        XCTAssertFalse(review.confirms(Array(entries.reversed())))
        XCTAssertFalse(review.confirms(Array(entries.dropLast())))
        XCTAssertFalse(MusicAssistantReview(playlist: list, rows: []).confirms([]))
    }
}
