#if os(tvOS) && BLUEFIN_GPUI_TV
import UIKit
import XCTest
@testable import BluefinTV

final class GPUIRemoteInputTests: XCTestCase {
    func testEachSwipeMovesOnceEvenIfItContinuesOrReverses() {
        var pan = GPUIRemotePan()
        let motions: [(CGPoint, GPUIRemoteKey)] = [
            (CGPoint(x: 9, y: -64), .up), (CGPoint(x: -12, y: 54), .down),
            (CGPoint(x: -85, y: 16), .left), (CGPoint(x: 72, y: -7), .right)
        ]
        for (motion, key) in motions {
            XCTAssertNil(pan.update(.began, translation: .zero, velocity: .zero))
            XCTAssertEqual(pan.update(.changed, translation: motion, velocity: .zero), key)
            XCTAssertNil(pan.update(.changed, translation: motion, velocity: .zero))
            let reversal = CGPoint(x: -motion.x, y: -motion.y)
            XCTAssertNil(pan.update(.ended, translation: reversal, velocity: .zero))
        }
    }

    func testShortFlicksAndConsecutiveSwipes() {
        var pan = GPUIRemotePan()
        let motion = CGPoint(x: 2, y: -18)
        let velocity = CGPoint(x: 30, y: -710)
        XCTAssertEqual(pan.update(.began, translation: motion, velocity: velocity), .up)
        XCTAssertNil(pan.update(.ended, translation: motion, velocity: velocity))
        XCTAssertNil(pan.update(.began, translation: .zero, velocity: .zero))
        XCTAssertEqual(pan.update(.ended, translation: motion, velocity: velocity), .up)
    }

    func testIgnoresClickDriftAndWaitsForADominantAxis() {
        var pan = GPUIRemotePan()
        XCTAssertNil(pan.update(.began, translation: CGPoint(x: 6, y: 3), velocity: CGPoint(x: 850, y: 0)))
        XCTAssertNil(pan.update(.ended, translation: CGPoint(x: -18, y: 0), velocity: CGPoint(x: 700, y: 0)))
        XCTAssertNil(pan.update(.began, translation: CGPoint(x: 45, y: 45), velocity: .zero))
        XCTAssertNil(pan.update(.changed, translation: CGPoint(x: 48, y: 46), velocity: .zero))
        XCTAssertEqual(pan.update(.ended, translation: CGPoint(x: 48, y: 110), velocity: .zero), .down)
    }

    func testCancelledGestureCannotLeakIntoNextSwipe() {
        var pan = GPUIRemotePan()
        let motion = CGPoint(x: 80, y: 0)
        XCTAssertNil(pan.update(.began, translation: .zero, velocity: .zero))
        XCTAssertNil(pan.update(.cancelled, translation: motion, velocity: .zero))
        XCTAssertNil(pan.update(.changed, translation: motion, velocity: .zero))
        XCTAssertNil(pan.update(.ended, translation: motion, velocity: .zero))
        XCTAssertEqual(pan.update(.began, translation: motion, velocity: .zero), .right)
    }

    @MainActor func testRemoteSeparatesTouchesFromButtonsAndYieldsToNativeControls() throws {
        let remote = GPUIRemoteView(frame: CGRect(x: 0, y: 0, width: 1920, height: 1080))
        let inputs = try XCTUnwrap(remote.gestureRecognizers)
        let pans = inputs.compactMap { $0 as? UIPanGestureRecognizer }
        XCTAssertEqual(pans.count, 1)
        XCTAssertFalse(inputs.contains { $0 is UISwipeGestureRecognizer })
        let pan = try XCTUnwrap(pans.first)
        XCTAssertEqual(pan.allowedTouchTypes, [NSNumber(value: UITouch.TouchType.indirect.rawValue)])
        XCTAssertTrue(pan.allowedPressTypes.isEmpty)
        let buttons = inputs.filter { $0 !== pan }
        XCTAssertTrue(buttons.allSatisfy { $0.allowedTouchTypes.isEmpty })
        for press in [UIPress.PressType.upArrow, .downArrow, .leftArrow, .rightArrow] {
            let matching = buttons.filter { $0.allowedPressTypes == [NSNumber(value: press.rawValue)] }
            XCTAssertEqual(matching.count, 1)
            XCTAssertEqual((matching.first as? UILongPressGestureRecognizer)?.minimumPressDuration, 0)
        }
        XCTAssertTrue(remote.canBecomeFocused)
        remote.setActive(false)
        XCTAssertFalse(remote.canBecomeFocused)
        XCTAssertTrue(inputs.allSatisfy { !$0.isEnabled })
        remote.setActive(true)
        XCTAssertTrue(remote.canBecomeFocused)
        XCTAssertTrue(inputs.allSatisfy { $0.isEnabled })
        XCTAssertEqual(inputs.count, remote.gestureRecognizers?.count)
    }
}
#endif
