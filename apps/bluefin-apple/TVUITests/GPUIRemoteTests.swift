#if os(tvOS) && BLUEFIN_GPUI_TV
import XCTest

@MainActor final class GPUIRemoteTests: XCTestCase {
    func testRemote() throws {
        let app = XCUIApplication()
        app.launchArguments = ["--gpui"]
        app.launch()
        let surface = app.windows["bluefinGPUI"]
        func checkpoint(_ name: String) {
            let capture = XCTAttachment(screenshot: app.screenshot())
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
        for _ in 0..<4 where surface.exists {
            remote.press(.menu)
            Thread.sleep(forTimeInterval: 0.3)
        }
        XCTAssertFalse(surface.exists)
        XCTAssertEqual(app.state, .runningForeground)
    }
}
#endif
