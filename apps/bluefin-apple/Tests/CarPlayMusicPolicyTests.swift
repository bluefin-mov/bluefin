import XCTest
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

final class CarPlayMusicPolicyTests: XCTestCase {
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
