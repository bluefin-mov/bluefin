#if os(tvOS) && BLUEFIN_GPUI_TV && DEBUG
import XCTest

@MainActor final class GPUIRemoteTests: XCTestCase {
    private let app = XCUIApplication()
    private let remote = XCUIRemote.shared
    private var input: XCUIElement { app.descendants(matching: .any)["bluefinGPUIRemote"] }

    private func launch() {
        continueAfterFailure = false
        app.launchArguments = ["--gpui-remote-test"]
        app.launch()
        XCTAssertTrue(input.waitForExistence(timeout: 15))
        expect("Home page menu-0")
    }

    // A page can be loading or scrolling for several frames. Check the painted
    // control and UIKit focus, independently of changes in artwork or video.
    @discardableResult private func expect(_ prefix: String, file: StaticString = #filePath,
                                           line: UInt = #line) -> String {
        let element = input
        let deadline = Date().addingTimeInterval(6)
        var state = ""
        repeat {
            if element.exists {
                state = element.label
                let match = prefix.hasSuffix(" ") || prefix.hasSuffix("-")
                    ? state.hasPrefix(prefix) : state == prefix + " visible"
                if match, state.hasSuffix(" visible"), element.hasFocus {
                    print("Remote focus", state)
                    return String(state.dropLast(" visible".count))
                }
            }
            Thread.sleep(forTimeInterval: 0.08)
        } while Date() < deadline
        print("Unexpected focus", prefix, state)
        XCTFail("Expected visible focus on \(prefix), found \(state)", file: file, line: line)
        return state
    }

    private func press(_ button: XCUIRemote.Button, _ count: Int = 1) {
        for _ in 0..<count { remote.press(button) }
    }

    private func capture(_ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    func testConnectFromHeaderAndSidebar() {
        for header in [true, false] {
            launch()
            if header {
                press(.up)
                press(.left)
                expect("Home page search")
                press(.right)
            } else {
                press(.down, 12)
            }
            let previous = expect(header ? "Home page local-setup" : "Home page menu-10")
            press(.select)
            let field = app.textFields["bluefinConnectEntry"]
            XCTAssertTrue(field.waitForExistence(timeout: 5))
            XCTAssertTrue(app.buttons["bluefinConnectManage"].exists)
            press(.menu)
            XCTAssertTrue(field.waitForNonExistence(timeout: 5))
            expect(previous)
            app.terminate()
        }
    }

    func testRemote() {
        launch()
        press(.left)
        expect("Home page menu-0")
        press(.down)
        expect("Home page menu-1")
        press(.select)
        expect("Movies page feature-start")
        press(.down)
        expect("Movies page collapse")
        press(.down)
        expect("Movies page card-0")
        press(.right)
        expect("Movies page card-1")
        XCTAssertEqual(input.value as? String, "214113")
        press(.right, 8)
        let last = expect("Movies page card-9")
        capture("End of movie row")
        remote.press(.select, forDuration: 0.9)
        expect("Movies detail ")
        XCTAssertEqual(input.value as? String, "214113" + String(repeating: "3", count: 8) + "7")
        capture("Long Select details")
        press(.menu)
        expect(last)
        press(.menu)
        expect("Movies page menu-1")
        press(.right)
        expect(last)
        press(.menu, 2)
        expect("Home page menu-0")
        press(.menu)
        XCTAssertTrue(app.wait(for: .runningBackground, timeout: 5) || app.state == .runningBackgroundSuspended)
        app.activate()
        expect("Home page menu-0")
    }

    func testHoldRepeatsAndStopsAtRelease() {
        launch()
        remote.press(.down, forDuration: 1.0)
        let keys = input.value as? String ?? ""
        XCTAssertTrue((2...7).contains(keys.count) && keys.allSatisfy { $0 == "1" }, keys)
        expect("Home page menu-\(keys.count)")
        Thread.sleep(forTimeInterval: 0.4)
        XCTAssertEqual(input.value as? String, keys)
        press(.up, keys.count)
        expect("Home page menu-0")
    }

    func testMoreAndEveryDestination() {
        launch()
        press(.down, 8)
        press(.select)
        let pages = ["Home", "Movies", "Series", "Guide", "Music", "Sports", "Books",
                     "Audiobooks", "Collections", "YouTube", "Podcasts", "Radio", "Search",
                     "Sources", "Settings"]
        for (index, page) in pages.enumerated() {
            if index > 0 { press(.down) }
            let row = "More page open-section-\(index)"
            expect(row)
            press(.right)
            expect(row)
            press(.select)
            expect("\(page) page ")
            press(.right)
            press(.down)
            expect("\(page) page ")
            if page == "Settings" {
                expect("Settings page setting-1")
                press(.select)
                expect("Settings submenu ")
                press(.menu)
                expect("Settings page setting-1")
            }
            press(.up)
            let position = expect("\(page) page ")
            XCTAssertFalse(position.contains(" menu-"), position)
            press(.menu)
            expect(row)
        }
        capture("Last section after Back")
        press(.menu)
        expect("More page menu-8")
        press(.menu)
        expect("Home page menu-0")
    }

    func testEditFollowsMovedSection() {
        launch()
        press(.down, 8)
        press(.select)
        press(.up)
        expect("More page edit-menu")
        press(.select)
        press(.down)
        press(.right)
        expect("More editing ↓-0")
        press(.playPause)
        expect("More editing ↓-0")
        press(.select)
        expect("More editing ↓-1")
        press(.menu)
        expect("More page open-section-1")
        press(.select)
        expect("Home page ")
    }

    func testTopMenuAndVerticalScroll() {
        launch()
        press(.down, 8)
        press(.select)
        press(.down, 14)
        press(.select)
        press(.down, 4)
        expect("Settings page setting-4")
        press(.playPause)
        press(.select)
        press(.menu)
        expect("More page open-section-14")
        press(.menu)
        expect("More page menu-7")
        press(.left, 9)
        expect("More page menu-0")
        press(.down)
        expect("Home page feature-start")
        // Some Home sections arrive asynchronously. Walk to a real
        // section and its first card, independent of the initial row count.
        var steps = 0
        for section in 0...5 {
            var found = false
            for _ in 0..<5 {
                press(.down)
                steps += 1
                let current = expect("Home page ")
                if current == "Home page section-\(section)" {
                    found = true
                    break
                }
            }
            XCTAssertTrue(found, "Could not reach Home section \(section)")
        }
        press(.down)
        steps += 1
        let deep = expect("Home page card-")
        capture("Scrolled Home")
        press(.menu)
        expect("Home page menu-0")
        press(.down)
        expect(deep)
        for _ in 0..<(steps + 3) {
            press(.up)
            if expect("Home page ") == "Home page feature-start" { break }
        }
        expect("Home page feature-start")
    }

    func testSearchKeyboardFiltersAndCategories() {
        launch()
        press(.down, 9)
        press(.select)
        expect("Search page search-field")
        press(.select)
        let field = app.textFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 6))
        press(.menu)
        XCTAssertTrue(field.waitForNonExistence(timeout: 6))
        expect("Search page search-field")
        press(.down)
        expect("Search page finder-0")
        press(.right, 18)
        expect("Search page finder-18")
        press(.left, 18)
        expect("Search page finder-0")
        press(.down)
        let category = expect("Search page shortcut-1")
        press(.select)
        expect("Movies page ")
        press(.menu)
        expect(category)
        press(.menu)
        expect("Search page menu-9")
    }

    func testGuideToolbarAndExpand() {
        launch()
        press(.down, 3)
        press(.select)
        expect("Guide page earlier")
        for name in ["now", "later", "guide-favorites", "guide-explore", "search-field",
                     "guide-refresh", "guide-space"] {
            press(.right)
            expect("Guide page " + name)
        }
        press(.select)
        expect("Guide expanded ")
        press(.menu)
        expect("Guide page guide-space")
        press(.left, 3)
        expect("Guide page guide-explore")
        press(.select)
        expect("Live page ")
        press(.menu)
        expect("Guide page guide-explore")
        press(.menu)
        expect("Guide page menu-3")
    }

    func testLibraryAndFeatureDetails() {
        launch()
        press(.down)
        press(.right)
        press(.up)
        expect("Movies page discover-mode")
        press(.right)
        expect("Movies page all-titles-mode")
        press(.select)
        expect("Movies library ")
        press(.down, 2)
        let control = expect("Movies library ")
        if control == "Movies library library-sources" {
            press(.select)
            expect("Sources page libraries-enabled")
            press(.menu)
            expect(control)
        }
        press(.menu)
        expect("Movies page all-titles-mode")
        press(.down)
        expect("Movies page feature-info")
        press(.select)
        expect("Movies detail feature-start")
        press(.menu)
        expect("Movies page feature-info")
    }

    func testPublicPlayback() throws {
        guard ProcessInfo.processInfo.environment["BLUEFIN_LIVE_PLAYBACK"] == "1" else {
            throw XCTSkip("Opt in to streaming the public catalog fixture")
        }
        launch()
        press(.down)
        press(.right)
        expect("Movies page feature-start")
        press(.playPause)
        let player = app.descendants(matching: .any)["bluefinPublicPlayback"]
        XCTAssertTrue(player.waitForExistence(timeout: 12))
        XCTAssertTrue(player.wait(for: \.label, toEqual: "playing", timeout: 20))
        press(.playPause)
        XCTAssertTrue(player.wait(for: \.label, toEqual: "paused", timeout: 5))
        press(.playPause)
        XCTAssertTrue(player.wait(for: \.label, toEqual: "playing", timeout: 10))
        press(.menu)
        expect("Movies page feature-start")
    }
}
#endif
