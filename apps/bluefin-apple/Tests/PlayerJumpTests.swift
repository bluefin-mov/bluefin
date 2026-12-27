import XCTest
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

final class PlayerJumpTests: XCTestCase {
    func testBothDirectionsAcceptTypedValuesAndPersistIndependently() throws {
        let suite = UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        XCTAssertEqual(PlayerJumpDuration.seconds(defaults.string(forKey: PlayerJumpDirection.backwardKey) ?? ""), 10)
        XCTAssertEqual(PlayerJumpDuration.seconds(defaults.string(forKey: PlayerJumpDirection.forwardKey) ?? ""), 10)
        for input in ["3", "11", "240", "999999", " 0003 "] {
            let normalized = try XCTUnwrap(PlayerJumpDuration.normalized(input))
            defaults.set(normalized, forKey: PlayerJumpDirection.backwardKey)
            XCTAssertEqual(PlayerJumpDuration.seconds(defaults.string(forKey: PlayerJumpDirection.backwardKey)!), Double(normalized))
            XCTAssertNil(defaults.string(forKey: PlayerJumpDirection.forwardKey))
        }
        defaults.set("240", forKey: PlayerJumpDirection.forwardKey)
        let reopened = try XCTUnwrap(UserDefaults(suiteName: suite))
        XCTAssertEqual(reopened.string(forKey: PlayerJumpDirection.backwardKey), "3")
        XCTAssertEqual(reopened.string(forKey: PlayerJumpDirection.forwardKey), "240")
    }
    func testInvalidOrUnrepresentableInputCannotBecomeAJump() {
        for value in ["", " ", "0", "000", "-3", "+3", "1.5", "1e4", "٣", "1x", String(repeating: "9", count: 400)] {
            XCTAssertNil(PlayerJumpDuration.normalized(value), value)
        }
    }
    func testTapAndHoldAreExclusiveAndLateTimersCannotEditANewerPress() {
        var press = PlayerJumpPress()
        let first = press.begin(.backward)
        XCTAssertEqual(press.end(cancelled: false), .backward)
        XCTAssertNil(press.hold(first))
        let second = press.begin(.forward)
        XCTAssertNil(press.hold(first))
        XCTAssertEqual(press.hold(second), .forward)
        XCTAssertNil(press.hold(second))
        XCTAssertNil(press.end(cancelled: false))
        _ = press.begin(.backward)
        XCTAssertNil(press.end(cancelled: true))
        XCTAssertFalse(press.pending)
    }
}
