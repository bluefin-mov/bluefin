import XCTest
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

final class PlaybackGuideTests: XCTestCase {
    func testWaitsRequireContinuousLackOfProgress() {
        var p = PlaybackWaitPolicy()
        XCTAssertEqual(p.poll(waiting: true, at: 0, position: .nan, buffered: 0), .wait)
        XCTAssertEqual(p.poll(waiting: true, at: 2, position: 0, buffered: 3), .start)
        XCTAssertEqual(p.poll(waiting: true, at: 6, position: 0, buffered: 4), .wait)
        XCTAssertEqual(p.poll(waiting: true, at: 12, position: 3, buffered: 0), .wait)
        XCTAssertEqual(p.poll(waiting: false, at: 26, position: 3, buffered: 0), .wait)
        XCTAssertEqual(p.poll(waiting: true, at: 90, position: 3, buffered: 0), .wait)
        XCTAssertEqual(p.poll(waiting: true, at: 102, position: 3, buffered: 0), .recover)
    }
    func testEpisodeBoundaryRequiresCurrentAndSameSeries() {
        let a = MediaItem(Id: "one", Type: "Episode", SeriesId: "series", ParentIndexNumber: 1)
        let b = MediaItem(Id: "two", Type: "Episode", SeriesId: "series", ParentIndexNumber: 2)
        var c = b
        c.SeriesId = "different"
        XCTAssertEqual(PlayerEpisodes.next(after: a, in: [a,b]), b)
        for list in [[a,a],[a,c],[b],[b,a],[]] { XCTAssertNil(PlayerEpisodes.next(after: a, in: list)) }
    }
}
