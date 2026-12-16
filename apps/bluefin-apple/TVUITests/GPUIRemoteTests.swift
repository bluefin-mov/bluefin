#if os(tvOS) && BLUEFIN_GPUI_TV
import XCTest

@MainActor final class GPUIRemoteTests: XCTestCase {
    func testRemote() throws {
        let app = XCUIApplication()
        app.launchArguments = ["--gpui"]
        app.launch()
        let surface = app.windows["bluefinGPUI"]
        var previous: Data?
        func checkpoint(_ name: String) {
            let shot = app.screenshot()
            let pixels = shot.pngRepresentation
            if let previous { XCTAssertFalse(previous == pixels, "No visible response at \(name)") }
            previous = pixels
            let capture = XCTAttachment(screenshot: shot)
            capture.name = name
            capture.lifetime = .keepAlways
            add(capture)
        }
        guard surface.waitForExistence(timeout: 15) else {
            checkpoint("Launch")
            return XCTFail("No GPUI window")
        }
        let remote = XCUIRemote.shared
        Thread.sleep(forTimeInterval: 1)
        checkpoint("Home")
        for (label, key) in [("Menu", XCUIRemote.Button.right), ("Movies", .select), ("Shelf", .down),
                             ("Next", .right), ("Second", .down), ("Return", .up)] {
            remote.press(key)
            Thread.sleep(forTimeInterval: 0.35)
            XCTAssertTrue(surface.exists)
            checkpoint(label)
        }
        remote.press(.select, forDuration: 0.9)
        Thread.sleep(forTimeInterval: 0.5)
        checkpoint("Details")
        for _ in 0..<4 where surface.exists {
            remote.press(.menu)
            Thread.sleep(forTimeInterval: 0.3)
        }
        XCTAssertFalse(surface.exists)
        XCTAssertEqual(app.state, .runningForeground)
    }

    // Explicit network check. Keep regular remote checks independent of a
    // publisher being online.
    func testPublicPlayback() throws {
        guard ProcessInfo.processInfo.environment["BLUEFIN_LIVE_PLAYBACK"] == "1" else {
            throw XCTSkip("Opt in to streaming the public catalog fixture")
        }
        let app = XCUIApplication()
        app.launchArguments = ["--gpui"]
        app.launch()
        let surface = app.windows["bluefinGPUI"]
        XCTAssertTrue(surface.waitForExistence(timeout: 15))
        let remote = XCUIRemote.shared
        remote.press(.down)
        remote.press(.down)
        remote.press(.select, forDuration: 0.9)
        Thread.sleep(forTimeInterval: 0.4)
        let details = XCTAttachment(screenshot: app.screenshot())
        details.name = "BeforePlayback"
        details.lifetime = .keepAlways
        add(details)
        remote.press(.select)
        Thread.sleep(forTimeInterval: 5)
        let first = app.screenshot()
        Thread.sleep(forTimeInterval: 2)
        let second = app.screenshot()
        for (name, shot) in [("Start", first), ("Playing", second)] {
            let capture = XCTAttachment(screenshot: shot)
            capture.name = name
            capture.lifetime = .keepAlways
            add(capture)
        }
        XCTAssertFalse(first.pngRepresentation == second.pngRepresentation)
        remote.press(.menu)
        Thread.sleep(forTimeInterval: 1)
        XCTAssertTrue(surface.exists)
        XCTAssertEqual(app.state, .runningForeground)
    }
}
#endif
