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
    func testLoadingFragmentDoesNotRestartWhileBytesArrive() {
        var policy = PlaybackWaitPolicy()
        for t in 0...18 {
            XCTAssertEqual(policy.poll(waiting: true, at: Double(t), position: 0,
                                       buffered: 0, received: Int64(t * 8192)), .wait)
        }
        XCTAssertEqual(policy.poll(waiting: true, at: 30, position: 0,
                                   buffered: 0, received: 18 * 8192), .recover)
    }

    func testEpisodeBoundaryRequiresCurrentAndSameSeries() {
        let a = MediaItem(Id: "one", Type: "Episode", SeriesId: "series", ParentIndexNumber: 1)
        let b = MediaItem(Id: "two", Type: "Episode", SeriesId: "series", ParentIndexNumber: 2)
        var c = b
        c.SeriesId = "different"
        let first = PlayerEpisodes.neighbors(of: a, in: [a,b])
        XCTAssertNil(first.previous)
        XCTAssertEqual(first.next, b)
        let last = PlayerEpisodes.neighbors(of: b, in: [a,b])
        XCTAssertEqual(last.previous, a)
        XCTAssertNil(last.next)
        let previous = MediaItem(Id: "previous", Type: "Episode", SeriesId: "series", IndexNumber: 215)
        let middle = PlayerEpisodes.neighbors(of: a, in: [previous,a,b])
        XCTAssertEqual(middle.previous, previous)
        XCTAssertEqual(middle.next, b)
        var movie = a
        movie.Type = "Movie"
        var unrelated = a
        unrelated.SeriesId = "different"
        for list in [[a,a],[a,c],[b],[b,a,b],[movie,b],[unrelated,b],[]] {
            let result = PlayerEpisodes.neighbors(of: a, in: list)
            XCTAssertNil(result.previous)
            XCTAssertNil(result.next)
        }
        XCTAssertNil(PlayerEpisodes.neighbors(of: a, in: [c,a]).previous)
    }
}
