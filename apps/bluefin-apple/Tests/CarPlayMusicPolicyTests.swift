import XCTest
#if os(iOS) && BLUEFIN_CARPLAY
import CarPlay
#endif
#if BLUEFIN_CARPLAY_PREVIEW
@testable import CarPlayPreview
#elseif os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

final class CarPlayMusicPolicyTests: XCTestCase {
    func testAudioIndexCountsPlayableRowsBeforeTheSelectedOccurrence() {
        let page = ["album", "song", "artist", "song"]
        func index(_ selected: Int) -> Int? {
            CarPlayQueueSelection.audioIndex(in: page, selected: selected) { $0 == "song" }
        }
        XCTAssertEqual(index(1), 0)
        XCTAssertEqual(index(3), 1)
        XCTAssertNil(index(0))
        XCTAssertNil(index(2))
        XCTAssertNil(index(-1))
        XCTAssertNil(index(page.count))
    }

    func testSelectingUpcomingOccurrenceKeepsOriginalQueuePosition() {
        let queue = ["previous", "current", "next", "next"]
        XCTAssertEqual(CarPlayQueueSelection.index(snapshot: queue, current: queue, selected: 3), 3)
        XCTAssertEqual(CarPlayQueueSelection.index(snapshot: queue, current: queue, selected: 0), 0)
    }
    func testLateSelectionCannotActOnReorderedOrReplacedQueue() {
        let snapshot = ["a", "b", "c"]
        for current in [["c", "b", "a"], ["a", "b"], ["a", "b", "c", "d"], ["x", "b", "z"]] {
            XCTAssertNil(CarPlayQueueSelection.index(snapshot: snapshot, current: current, selected: 1))
        }
    }
    func testRepeatedRoomTracksKeepTheirOccurrenceIdentity() {
        let queue = ["same-track\u{0}occurrence-a", "same-track\u{0}occurrence-b"]
        XCTAssertEqual(CarPlayQueueSelection.index(snapshot: queue, current: queue, selected: 1), 1)
        XCTAssertNil(CarPlayQueueSelection.index(snapshot: queue, current: Array(queue.reversed()), selected: 1))
        XCTAssertNil(CarPlayQueueSelection.index(snapshot: queue,
            current: ["same-track\u{0}new-a", "same-track\u{0}new-b"], selected: 1))
    }
    func testInvalidIndicesAndEmptyQueueDoNotSelectAnything() {
        XCTAssertNil(CarPlayQueueSelection.index(snapshot: ["a"], current: ["a"], selected: -1))
        XCTAssertNil(CarPlayQueueSelection.index(snapshot: ["a"], current: ["a"], selected: 1))
        XCTAssertNil(CarPlayQueueSelection.index(snapshot: [String](), current: [], selected: 0))
    }
}

#if os(iOS) && BLUEFIN_CARPLAY
extension CarPlayMusicPolicyTests {
    @MainActor private func rows(_ list: CPListTemplate) throws -> [CPListItem] {
        let section = try XCTUnwrap(list.sections.first)
        return try XCTUnwrap(section.items as? [CPListItem])
    }

    @MainActor private func tap(_ row: CPListItem) throws {
        XCTAssertTrue(row.isEnabled)
        let handler = try XCTUnwrap(row.handler)
        var completed = 0
        handler(row) { completed += 1 }
        XCTAssertEqual(completed, 1)
    }

    @MainActor func testAudioTabsRespectVideoAvailability() {
        func list() -> CPListTemplate { CPListTemplate(title: nil, sections: []) }
        for hasVideo in [false, true] {
            let tabs = CarPlayMusicTemplates.tabs(home: list(), favorites: list(), library: list(),
                                                  radio: list(), video: hasVideo ? list() : nil)
            XCTAssertEqual(tabs.compactMap(\.tabTitle), ["Home", "Favorites", "Library", "Radio"] + (hasVideo ? ["Video"] : []))
            XCTAssertTrue(tabs.allSatisfy { $0.tabImage != nil })
            XCTAssertEqual(CPTabBarTemplate(templates: tabs).templates.count, tabs.count)
        }
    }

    @MainActor func testLibraryRowsDispatchInDisplayedOrder() throws {
        typealias Destination = CarPlayMusicTemplates.Destination
        let categories: [Destination] = [.playlists, .artists, .albums, .songs]
        let cases: [(CarPlayMusicTemplates.Library, String, [Destination], String)] = [
            (.bluefin(signedIn: false, appleConnected: false), "Library", [.appleMusic], "Connect in Music services"),
            (.bluefin(signedIn: true, appleConnected: true), "Library", [.appleMusic] + categories, "Your library"),
            (.appleMusic, "Apple Music", categories + [.downloads], "Includes playlists imported")
        ]
        for (source, title, expected, detail) in cases {
            var selections: [Destination] = []
            let list = CarPlayMusicTemplates.library(source) { selections.append($0) }
            let items = try rows(list)
            XCTAssertEqual(list.title, title)
            XCTAssertEqual(items.compactMap(\.text), expected.map(\.rawValue))
            XCTAssertTrue(items.first?.detailText?.hasPrefix(detail) == true)
            for item in items {
                XCTAssertEqual(item.accessoryType, .disclosureIndicator)
                try tap(item)
            }
            XCTAssertEqual(selections, expected)
        }
    }

    @MainActor func testPlayingNextPreservesHistoryAndRejectsStaleOccurrences() throws {
        let queue = ["history", "current", "same", "same"]
        var live = queue
        var selected: [Int] = []
        let list = CarPlayMusicTemplates.playingNext(queue, current: 1,
            identity: { $0 }, label: { ($0, nil) }) { resolve, complete in
            defer { complete() }
            if let index = resolve(live) { selected.append(index) }
        }
        let items = try rows(list)
        XCTAssertEqual(list.title, "Playing Next")
        XCTAssertEqual(items.compactMap(\.text), ["current", "same", "same"])
        XCTAssertEqual(items.map(\.isPlaying), [true, false, false])
        for row in items { try tap(row) }
        XCTAssertEqual(selected, [1, 2, 3])
        XCTAssertEqual(live, queue)
        live[0] = "new history"
        try tap(XCTUnwrap(items.last))
        XCTAssertEqual(selected, [1, 2, 3])
    }
}
#endif
