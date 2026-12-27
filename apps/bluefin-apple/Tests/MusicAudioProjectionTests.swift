import XCTest
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

final class MusicAudioProjectionTests: XCTestCase {
    private func projection(account: String = "person-a/library-one", item: String = "track",
        favorite: Bool = false, playedAt: String? = nil, providers: [String: String] = [:]) -> MusicAudioProjection {
        MusicAudioProjection(account: account, itemID: item, favorite: favorite,
            lastPlayed: playedAt, providerIDs: providers)
    }
    func testStableFavoriteIdentityIsScopedToTheAccountAndLibrary() {
        let first = projection()
        XCTAssertEqual(first.musicID, projection(favorite: true).musicID)
        XCTAssertNotEqual(first.musicID, projection(account: "person-b/library-one").musicID)
        XCTAssertNotEqual(first.musicID, projection(account: "person-a/library-two").musicID)
        XCTAssertNotEqual(first.musicID, projection(item: "other").musicID)
        XCTAssertEqual(first.musicID.count, 64)
        XCTAssertFalse(first.musicID.contains("person-a"))
        XCTAssertEqual(projection(favorite: true).fields["favorite"], "true")
        XCTAssertEqual(first.fields["favorite"], "false")
    }
    func testPlayedAtSupportsServerFractionalAndWholeTimestamps() {
        for value in ["2026-12-27T04:00:00Z", "2026-12-27T04:00:00.1234567Z", "2026-12-26T21:00:00-07:00"] {
            XCTAssertEqual(projection(playedAt: value).fields["playedAt"], "2026-12-27T04:00:00Z")
        }
        for value in ["", "tomorrow", "1969-12-31T23:59:59Z", String(repeating: "x", count: 65)] {
            XCTAssertNil(projection(playedAt: value).fields["playedAt"])
        }
    }
    func testOnlyOneValidatedExactAppleMusicIdentityIsExposed() {
        XCTAssertEqual(projection(providers: ["AppleMusic": "123", "AppleMusicCatalog": "123"]).appleMusicID, "123")
        for values in [["AppleMusic": "123", "AppleMusicCatalog": "456"], ["AppleMusic": "0"], ["AppleMusic": "0123"],
            ["AppleMusic": "https://music.apple.com/song/123"], ["token": "secret"], ["AppleMusic": "12x"]] {
            XCTAssertNil(projection(providers: values).appleMusicID)
        }
        let metadata = projection(providers: ["AppleMusic": "123", "token": "secret"]).fields
        XCTAssertEqual(metadata["source"], "personalLibrary")
        XCTAssertEqual(metadata["appleMusicId"], "123")
        XCTAssertFalse(metadata.values.contains("secret"))
    }
}
