#if os(tvOS) && BLUEFIN_GPUI_TV
import UIKit
import XCTest
@testable import BluefinTV

final class GPUIRemoteInputTests: XCTestCase {
    func testRoomSelectDragIsMomentaryAndPreservesTheLensOnRelease() {
        var camera = RoomCamera()
        camera.pan(60, -45, span: 600)
        let before = camera
        camera.beginSelect()
        camera.pan(70, -75, span: 600)
        let partial = camera.zoom
        XCTAssertGreaterThan(partial, 1)
        camera.pan(30, -40, span: 600)
        XCTAssertGreaterThan(camera.zoom, partial)
        XCTAssertEqual(camera.yaw, before.yaw)
        XCTAssertEqual(camera.pitch, before.pitch)
        XCTAssertFalse(camera.endSelect(), "Dragging must not also activate a control")
        let zoom = camera.zoom
        camera.pan(0, 40, span: 600)
        XCTAssertEqual(camera.zoom, zoom)
        XCTAssertNotEqual(camera.pitch, before.pitch)
        camera.beginSelect()
        camera.pan(0, 115, span: 600)
        XCTAssertFalse(camera.endSelect())
        XCTAssertEqual(camera.zoom, 1, accuracy: 0.0001)
    }

    func testRoomClickCancelAndButtonOnlyRemote() {
        var camera = RoomCamera()
        camera.beginSelect()
        XCTAssertTrue(camera.endSelect())
        camera.beginSelect()
        XCTAssertFalse(camera.endSelect(cancelled: true))
        XCTAssertFalse(camera.holding)
        camera.buttonZoom = true
        camera.pan(0, -40, span: 510)
        let first = camera.zoom
        XCTAssertGreaterThan(first, 1)
        camera.pan(0, 40, span: 510)
        XCTAssertEqual(camera.zoom, 1, accuracy: 0.0001)
        XCTAssertEqual(camera.pitch, 0)
        camera.buttonZoom = false
        camera.pan(0, -40, span: 510)
        XCTAssertGreaterThan(camera.pitch, 0)
        XCTAssertEqual(camera.zoom, 1, accuracy: 0.0001)
    }

    func testShortDragsDoNotRepeatUnchangedSamples() {
        var pan = GPUIRemotePan()
        let motions: [(CGPoint, GPUIRemoteKey)] = [
            (CGPoint(x: 9, y: -64), .up), (CGPoint(x: -12, y: 54), .down),
            (CGPoint(x: -85, y: 16), .left), (CGPoint(x: 72, y: -7), .right)
        ]
        for (motion, key) in motions {
            XCTAssertNil(pan.update(.began, translation: .zero, velocity: .zero))
            XCTAssertEqual(pan.update(.changed, translation: motion, velocity: .zero), key)
            XCTAssertNil(pan.update(.changed, translation: motion, velocity: .zero))
            XCTAssertNil(pan.update(.ended, translation: motion, velocity: .zero))
        }
    }

    func testTravelAndVelocityCoastThroughTilesAndRows() {
        for across in [true, false] {
            func stroke(_ speed: CGFloat) -> [GPUIRemoteKey] {
                var pan = GPUIRemotePan()
                let offset = CGPoint(x: across ? 48 : 3, y: across ? 3 : 48)
                let velocity = CGPoint(x: across ? speed : 0, y: across ? 0 : speed)
                XCTAssertNil(pan.update(.began, translation: .zero, velocity: .zero, time: 0))
                var keys = [pan.update(.ended, translation: offset, velocity: velocity, time: 0.05)].compactMap { $0 }
                for i in 1...120 {
                    if let key = pan.advance(at: 0.05 + Double(i)/60) { keys.append(key) }
                }
                return keys
            }
            let slow = stroke(200), quick = stroke(1400), fast = stroke(2800)
            XCTAssertEqual(slow, [across ? .right : .down])
            XCTAssertGreaterThan(quick.count, slow.count)
            XCTAssertGreaterThan(fast.count, quick.count)
            XCTAssertTrue(fast.allSatisfy { $0 == slow[0] })
        }
    }

    func testNewTouchInterruptsMomentumAndAllowsReversal() {
        var pan = GPUIRemotePan()
        let swipe = CGPoint(x: -60, y: 0)
        _ = pan.update(.began, translation: .zero, velocity: .zero, time: 0)
        XCTAssertEqual(pan.update(.ended, translation: swipe, velocity: CGPoint(x: -2400, y: 0), time: 0.1), .left)
        XCTAssertEqual(pan.advance(at: 0.2), .left)
        XCTAssertNil(pan.update(.began, translation: .zero, velocity: .zero, time: 0.21))
        XCTAssertNil(pan.advance(at: 0.32))
        XCTAssertEqual(pan.update(.changed, translation: CGPoint(x: 50, y: 1), velocity: .zero, time: 0.4), .right)
        XCTAssertEqual(pan.update(.changed, translation: CGPoint(x: -90, y: 4), velocity: .zero, time: 0.56), .left)
        XCTAssertNil(pan.update(.cancelled, translation: .zero, velocity: .zero, time: 0.6))
        XCTAssertNil(pan.advance(at: 0.7))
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
