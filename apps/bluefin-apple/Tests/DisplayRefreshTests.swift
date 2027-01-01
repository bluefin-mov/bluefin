import XCTest
import Combine
import QuartzCore
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

@MainActor final class DisplayRefreshTests: XCTestCase {
    func testRequestsTheScreensMaximumWithoutAHardCodedCeiling() {
        for maximum in [30, 60, 90, 120, 144, 165, 166, 240] {
            let range = BluefinDisplayRefresh.range(maximumFramesPerSecond: maximum)
            XCTAssertEqual(range.maximum, Float(maximum))
            XCTAssertEqual(range.preferred, Float(maximum))
            XCTAssertEqual(range.minimum, Float(min(60, maximum)))
        }
    }

    func testDetachedOrUnknownDisplaysUseTheSystemDefault() {
        for maximum in [0, -1] {
            let range = BluefinDisplayRefresh.range(maximumFramesPerSecond: maximum)
            XCTAssertEqual(range.minimum, CAFrameRateRange.default.minimum)
            XCTAssertEqual(range.maximum, CAFrameRateRange.default.maximum)
            XCTAssertEqual(range.preferred, CAFrameRateRange.default.preferred)
        }
    }
}

@MainActor final class HomeArtworkRenderingTests: XCTestCase {
    func testProgressDoesNotInvalidateArtworkButNewSourcesAndAccountsDo() {
        let account = UUID()
        let item = MediaItem(Id: "movie", Name: "Movie", Type: "Movie", ImageTags: ["Primary": "v1"])
        func input(_ value: MediaItem, account override: UUID? = nil) -> ArtworkRenderInput {
            ArtworkRenderInput(item: value, backdrop: false, account: override ?? account, session: nil, preview: false)
        }
        var progressed = item
        progressed.UserData = UserData(PlaybackPositionTicks: 12_000_000)
        XCTAssertEqual(input(item), input(progressed))
        var replacement = item
        replacement.ImageTags = ["Primary": "v2"]
        XCTAssertNotEqual(input(item), input(replacement))
        XCTAssertNotEqual(input(item), input(item, account: UUID()))
    }

    func testPreparedHomeSectionsFollowArrayMutationsAndDecoding() throws {
        var home = try JSONDecoder().decode(HomePage.self, from: Data(
            #"{"resume":[],"latest":[{"Id":"movie","Type":"Movie"},{"Id":"song","Type":"Audio"},{"Id":"book","Type":"Book"}],"nextUp":[]}"#.utf8))
        XCTAssertEqual(home.latestSections.movies.map(\.Id), ["movie"])
        XCTAssertEqual(home.latestSections.music.map(\.Id), ["song"])
        XCTAssertEqual(home.latestSections.other.map(\.Id), ["book"])
        home.latest.removeFirst()
        XCTAssertTrue(home.latestSections.movies.isEmpty)
        XCTAssertEqual(home.latestSections.music.map(\.Id), ["song"])
    }
}

@MainActor final class GuideScrollPositionTests: XCTestCase {
    func testPublishesEveryDistinctDisplayTickWithoutQuantizingOrThrottling() {
        let position = GuideHorizontalPosition()
        var offsets: [CGFloat] = []
        let subscription = position.$offset.dropFirst().sink { offsets.append($0) }
        for tick in 1...120 {
            position.update(contentOffset: -CGFloat(tick) / 3)
        }
        XCTAssertEqual(offsets.count, 120)
        XCTAssertEqual(offsets, (1...120).map { CGFloat($0) / 3 })
        withExtendedLifetime(subscription) {}
    }

    func testIgnoresDuplicateAndInvalidGeometryAndClampsLeadingOverscroll() {
        let position = GuideHorizontalPosition()
        var offsets: [CGFloat] = []
        let subscription = position.$offset.dropFirst().sink { offsets.append($0) }
        position.update(contentOffset: -42.5)
        position.update(contentOffset: -42.5)
        position.update(contentOffset: .nan)
        position.update(contentOffset: -.infinity)
        position.update(contentOffset: .infinity)
        XCTAssertEqual(position.offset, 42.5)
        position.update(contentOffset: 10)
        position.update(contentOffset: 20)
        XCTAssertEqual(position.offset, 0)
        position.update(contentOffset: -12.25)
        XCTAssertEqual(offsets, [42.5, 0, 12.25])
        withExtendedLifetime(subscription) {}
    }
}
