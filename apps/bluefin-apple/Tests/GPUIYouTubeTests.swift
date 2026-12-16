#if os(iOS) || os(tvOS)
import XCTest
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

@MainActor final class GPUIYouTubeTests: XCTestCase {
    func testHostAcceptsOnlyCanonicalProviderDestinations() throws {
        for path in ["/watch?v=abcdefghijk", "/watch?v=abcdefghijk&t=62s",
                     "/channel/UCLA_DiR1FfKNvjuUpBHmylQ", "/@caf%C3%A9",
                     "/playlist?list=PLC77007E23FF423C6", "/results?search_query=C%2B%2B%20classes",
                     "/feed/subscriptions", "/paid_memberships", "/feed/history", "/feed/you", "/"] {
            let url = try XCTUnwrap(URL(string: "https://www.youtube.com" + path))
            XCTAssertTrue(GPUIYouTube.permits(url), path)
            XCTAssertNotNil(YouTubeTVRoute.applicationURL(for: url), path)
        }
        for path in ["/watch?v=abcdefghijk&t=2147483648s", "/watch?v=abcdefghijk&si=secret",
                     "/watch?v=abcdefghijk&v=01234567890", "/watch?v=abcdefghij%2F",
                     "/feed/subscriptions?account=1", "/channel/../", "/@some%2Fpath",
                     "/playlist?list=WL", "/results?search_query=a%0Ab",
                     "/results?search_query=test&next=target", "/feed/history#fragment",
                     ":443/feed/you", "@example.net/watch?v=abcdefghijk", ".attacker.test/"] {
            let url = try XCTUnwrap(URL(string: "https://www.youtube.com" + path))
            XCTAssertFalse(GPUIYouTube.permits(url), path)
        }
    }

    #if os(iOS)
    func testPublicHighlightsOmitBadRowsAndNeverExposePlaybackAuthority() throws {
        let first = YouTubeDiscoveryTopic.all[0]
        let item = YouTubeSearchResults.Video(id: "01234567890", title: "Launch", channel: "NASA")
        let other = YouTubeSearchResults.Video(id: "abcdefghijk", title: "Space", channel: "Science")
        let invalid = YouTubeSearchResults.Video(id: "../invalid/", title: "Malformed", channel: "Other")
        let body = GPUIYouTube.encode([first.channels[0]: [item, other, invalid], first.channels[1]: [item]])
        let rows = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(body.utf8)) as? [[String: String]])
        XCTAssertEqual(rows.map { $0["id"] }, [item.id, other.id])
        XCTAssertEqual(Set(rows[0].keys), ["id", "title", "channel", "topic"])
        XCTAssertEqual(rows[0]["topic"], first.title)
    }
    #endif
}
#endif
