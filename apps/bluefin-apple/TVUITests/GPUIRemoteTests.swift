#if os(tvOS) && BLUEFIN_GPUI_TV
import XCTest

@MainActor final class GPUIRemoteTests: XCTestCase {
    func testConnectFromHeaderAndSidebar() throws {
        let app = XCUIApplication()
        app.launchArguments = ["--gpui-remote-test"]
        let remote = XCUIRemote.shared
        for header in [true, false] {
            app.launch()
            XCTAssertTrue(app.windows["bluefinGPUI"].waitForExistence(timeout: 15))
            let input = app.descendants(matching: .any)["bluefinGPUIRemote"]
            #if DEBUG
            XCTAssertTrue(input.waitForExistence(timeout: 5))
            #endif
            if header {
                remote.press(.up)
            } else {
                // More presses than rows must clamp to Connect.
                for _ in 0..<12 { remote.press(.down) }
            }
            remote.press(.select)
            let field = app.textFields["bluefinConnectEntry"]
            XCTAssertTrue(field.waitForExistence(timeout: 5))
            XCTAssertTrue(app.buttons["bluefinConnectManage"].exists)
            remote.press(.menu)
            XCTAssertTrue(field.waitForNonExistence(timeout: 5))
            app.terminate()
        }
    }

    func testRemote() throws {
        let app = XCUIApplication()
        app.launchArguments = ["--gpui-remote-test"]
        app.launch()
        let surface = app.windows["bluefinGPUI"]
        #if DEBUG
        let input = app.descendants(matching: .any)["bluefinGPUIRemote"]
        #endif
        var previous: Data?
        func checkpoint(_ name: String, keys: String = "") {
            #if DEBUG
            if !keys.isEmpty {
                XCTAssertEqual(input.value as? String, keys, "Missing or duplicate dispatch at \(name)")
            }
            #endif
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
        #if DEBUG
        XCTAssertTrue(input.hasFocus)
        #endif
        checkpoint("Home")
        // XCUIRemote has press and hold APIs only. GPUIRemoteInputTests feeds
        // indirect touch samples through the same pan handling as the remote.
        remote.press(.down, forDuration: 0.8)
        checkpoint("Held down", keys: "1")
        var keys = "1"
        for (label, key) in [("Back to Home", XCUIRemote.Button.up), ("Menu", .down), ("Movies", .select),
                             ("Shelf", .down), ("Next", .right), ("Second", .down), ("Return", .up)] {
            remote.press(key)
            // XCUIRemote.Button values are independent of our bridge ABI.
            switch key {
            case .up: keys += "0"
            case .down: keys += "1"
            case .left: keys += "2"
            case .right: keys += "3"
            case .select: keys += "4"
            default: XCTFail("Unexpected test input")
            }
            Thread.sleep(forTimeInterval: 0.35)
            XCTAssertTrue(surface.exists)
            checkpoint(label, keys: keys)
        }
        remote.press(.select, forDuration: 0.9)
        Thread.sleep(forTimeInterval: 0.5)
        checkpoint("Details", keys: keys + "7")
        remote.press(.menu)
        Thread.sleep(forTimeInterval: 0.3)
        XCTAssertTrue(surface.exists)
        XCTAssertEqual(app.state, .runningForeground)
        // Once the system handles Back at the root, reopening must still show GPUI.
        for _ in 0..<4 where app.state == .runningForeground {
            remote.press(.menu)
            Thread.sleep(forTimeInterval: 0.5)
        }
        app.activate()
        XCTAssertTrue(surface.waitForExistence(timeout: 10))
    }

    // Explicit network check. Keep regular remote checks independent of a
    // publisher being online.
    func testPublicPlayback() throws {
        guard ProcessInfo.processInfo.environment["BLUEFIN_LIVE_PLAYBACK"] == "1" else {
            throw XCTSkip("Opt in to streaming the public catalog fixture")
        }
        let app = XCUIApplication()
        app.launch()
        let surface = app.windows["bluefinGPUI"]
        XCTAssertTrue(surface.waitForExistence(timeout: 15))
        let remote = XCUIRemote.shared
        remote.press(.right)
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
