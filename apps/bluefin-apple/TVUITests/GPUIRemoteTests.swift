#if os(tvOS) && BLUEFIN_GPUI_TV && DEBUG
import XCTest

@MainActor final class GPUIRemoteTests: XCTestCase {
    private let app = XCUIApplication()
    private let remote = XCUIRemote.shared
    private var input: XCUIElement { app.descendants(matching: .any)["bluefinGPUIRemote"] }

    private func launch(legacyTopBar: Bool = false, reader: Bool = false) {
        continueAfterFailure = false
        app.launchArguments = ["--gpui-remote-test"]
        if reader { app.launchArguments.append("--gpui-reader-test") }
        if legacyTopBar { app.launchArguments.append("--gpui-legacy-top-bar") }
        app.launch()
        XCTAssertTrue(input.waitForExistence(timeout: 15))
        expect("Home page menu-0")
    }

    // A page can be loading or scrolling for several frames. Check the painted
    // control and UIKit focus, independently of changes in artwork or video.
    @discardableResult private func expect(_ prefix: String, atTop: Bool? = nil, file: StaticString = #filePath,
                                           line: UInt = #line) -> String {
        let element = input
        let deadline = Date().addingTimeInterval(6)
        var state = ""
        repeat {
            if element.exists {
                state = element.label
                let top = state.hasSuffix(" top visible")
                let suffix = top ? " top visible" : " scrolled visible"
                let control = String(state.dropLast(suffix.count))
                let match = prefix.hasSuffix(" ") || prefix.hasSuffix("-")
                    ? control.hasPrefix(prefix) : control == prefix
                if match, state.hasSuffix(suffix), atTop == nil || atTop == top, element.hasFocus {
                    print("Remote focus", state)
                    return control
                }
            }
            Thread.sleep(forTimeInterval: 0.08)
        } while Date() < deadline
        print("Unexpected focus", prefix, state, input.value as? String ?? "")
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

    func testReaderCoverAndSpread() throws {
        guard ProcessInfo.processInfo.environment["BLUEFIN_LIVE_PLAYBACK"] == "1" else {
            throw XCTSkip("Opt in to loading a public book")
        }
        launch(reader: true)
        press(.down, 7)
        press(.select)
        let start = expect("Books page feature-start")
        press(.select)
        XCTAssertTrue(input.wait(for: \.label, toEqual: "Books page reader-cover top visible", timeout: 25))
        capture("Book closed")
        press(.select)
        expect("Books page reader-first")
        Thread.sleep(forTimeInterval: 0.55)
        capture("Book open")
        press(.right)
        expect("Books page reader-spread")
        press(.left)
        expect("Books page reader-first")
        press(.left)
        expect("Books page reader-cover")
        Thread.sleep(forTimeInterval: 0.55)
        capture("Book closed again")
        press(.left)
        expect("Books page reader-first")
        press(.menu)
        expect(start)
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
        // Shelf labels are decorative. Down lands on the first card.
        expect("Movies page card-0")
        press(.right)
        expect("Movies page card-1")
        XCTAssertEqual(input.value as? String, "21413")
        press(.right, 8)
        let last = expect("Movies page card-9")
        capture("End of movie row")
        remote.press(.select, forDuration: 0.9)
        expect("Movies detail ")
        XCTAssertEqual(input.value as? String, "21413" + String(repeating: "3", count: 8) + "7")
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
        let pages = ["Home", "Movies", "Series", "Guide", "Music", "Sports", "Games", "Books",
                     "Audiobooks", "Collections", "YouTube", "Podcasts", "Radio", "Search",
                     "Sources", "Settings"]
        for (index, page) in pages.enumerated() {
            if index > 0 { press(.down) }
            let row = "More page open-section-\(index)"
            expect(row)
            press(.right)
            expect(row)
            press(.select)
            if page == "Search" { dismissSearch() }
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

    func testGamesGuideAndMaker() {
        launch()
        press(.down, 6)
        press(.select)
        expect("Games page game-0")
        press(.down, 5)
        expect("Games page game-5")
        press(.select)
        press(.right)
        press(.select)
        press(.menu)
        expect("Games page game-paused-0")
        press(.down, 2)
        press(.select)
        expect("Games page game-paused-2")
        press(.select)
        expect("Games page game-cell-0")
        press(.menu, 2)
        expect("Games page game-5")
        press(.down, 4)
        expect("Games page game-9")
        press(.select)
        press(.menu)
        press(.down, 2)
        press(.select)
        expect("Games page game-cell-0")
        press(.right)
        press(.menu, 2)
        expect("Games page game-9")
    }

    func testBeaconSprintWithRemote() {
        launch()
        press(.down, 6)
        expect("Home page menu-6")
        press(.select)
        expect("Games page game-0")
        press(.down)
        expect("Games page game-1")
        press(.select)
        expect("Games page game-cell-0")
        press(.right)
        press(.select)
        press(.down)
        press(.menu)
        expect("Games page game-paused-0")
        press(.select)
        expect("Games page game-cell-0")
        press(.menu)
        press(.menu)
        expect("Games page game-1")
    }

    func testGamesRemoteAndBack() {
        launch()
        press(.down, 6)
        expect("Home page menu-6")
        press(.select)
        expect("Games page game-0")
        press(.select)
        expect("Games page game-cell-5")
        press(.right)
        expect("Games page game-cell-6")
        press(.select)
        press(.menu)
        expect("Games page game-paused-0")
        press(.menu)
        expect("Games page game-0")
        press(.menu)
        expect("Games page menu-6")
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

    func testRightLeavesEverySidebarRowWithoutOpeningIt() {
        launch()
        for i in [4, 1, 2, 3, 5, 6, 7, 8, 9, 10, 0] {
            press(.down, i)
            expect("Home page menu-\(i)")
            press(.right)
            expect("Home page feature-start")
            press(.left)
            expect("Home page menu-0")
        }
        press(.down, 4)
        press(.select)
        expect("Music page ")
        press(.menu)
        expect("Music page menu-4")
        press(.up, 4)
        press(.right)
        expect("Music page ")
        press(.menu)
        expect("Music page menu-4")
    }

    func testHoldReordersSidebarWithoutSwitchingPages() {
        launch()
        press(.down, 4)
        remote.press(.select, forDuration: 0.8)
        expect("Home moving menu-4")
        press(.up)
        expect("Home moving menu-3")
        press(.menu)
        expect("Home page menu-4")
        remote.press(.select, forDuration: 0.8)
        press(.down, 5)
        expect("Home moving menu-9")
        press(.select)
        expect("Home page menu-9")
        press(.select)
        expect("Music page feature-start")
        press(.menu)
        expect("Music page menu-9")
    }

    func testHomeHeadingLongPressMovesAndCancels() {
        launch()
        press(.right)
        for _ in 0..<8 {
            press(.down)
            if expect("Home page ").contains("shelf-heading-") { break }
        }
        expect("Home page shelf-heading-0")
        remote.press(.select, forDuration: 0.8)
        expect("Home moving shelf-heading-0")
        press(.down)
        expect("Home moving shelf-heading-1")
        press(.menu)
        expect("Home page shelf-heading-0")
        remote.press(.select, forDuration: 0.8)
        press(.down)
        press(.select)
        expect("Home page shelf-heading-1")
    }

    func testHoldScrollsHomeAndStopsWhenReleased() {
        launch()
        press(.right)
        expect("Home page feature-start")
        remote.press(.down, forDuration: 2.2)
        let landing = expect("Home page ", atTop: false)
        let keys = input.value as? String ?? ""
        print("Home held movement", keys, landing)
        XCTAssertGreaterThanOrEqual(keys.filter { $0 == "1" }.count, 6)
        Thread.sleep(forTimeInterval: 0.45)
        XCTAssertEqual(input.value as? String, keys)
        expect(landing, atTop: false)
    }

    func testReorderShelfWithoutCollapsingIt() {
        launch()
        press(.down)
        press(.select)
        press(.down)
        expect("Movies page shelf-heading-0")
        capture("Movies shelf title")
        press(.select)
        expect("Movies moving shelf-heading-0")
        press(.down)
        expect("Movies moving shelf-heading-1")
        press(.menu)
        expect("Movies page shelf-heading-0")
        press(.select)
        press(.down)
        press(.select)
        expect("Movies page shelf-heading-1")
        press(.down)
        expect("Movies page card-")
    }

    func testLegacyLayoutUsesSidebarAndFeatureButtons() {
        launch(legacyTopBar: true)
        press(.down)
        expect("Home page menu-1")
        press(.select)
        expect("Movies page feature-start", atTop: true)
        press(.right)
        expect("Movies page feature-info", atTop: true)
        press(.left)
        expect("Movies page feature-start")
        press(.left)
        expect("Movies page menu-1")
        press(.up)
        press(.select)
        expect("Home page feature-start")
        press(.right)
        // A listing already opens its details, so it has no Details pill.
        if expect("Home page ") == "Home page feature-info" { press(.right) }
        expect("Home page previous-feature")
        press(.right)
        expect("Home page next-feature")
        press(.select)
        expect("Home page next-feature", atTop: true)
        press(.left)
        expect("Home page previous-feature")
    }

    func testHomeShortcutsFitBelowTheFeatureAndOpenOnSelect() {
        launch()
        press(.right)
        expect("Home page feature-start", atTop: true)
        press(.down)
        // When discovery is available, New picks precedes Movies.
        if expect("Home page ", atTop: true) == "Home page home-online" {
            press(.right)
        }
        expect("Home page Movies", atTop: true)
        capture("Home shortcuts below the feature")
        press(.select)
        expect("Movies page ", atTop: true)
    }

    func testSidebarFromDeepHomeAndFullReturnToTop() {
        launch()
        press(.right)
        expect("Home page feature-start", atTop: true)
        var steps = 0
        var deep = ""
        // Home rows may change as the catalog arrives. Walk past the
        // shortcuts and several shelves before checking the actual offset.
        repeat {
            press(.down)
            steps += 1
            if steps >= 10 {
                let control = expect("Home page ")
                if control.hasPrefix("Home page card-"), control.last?.isNumber == true {
                    deep = control
                    break
                }
            }
        } while steps < 24
        XCTAssertFalse(deep.isEmpty, "Could not reach a poster deep in Home")
        expect(deep, atTop: false)
        capture("Scrolled Home")
        press(.menu)
        expect("Home page menu-0", atTop: false)
        press(.down, 4)
        expect("Home page menu-4", atTop: false)
        capture("Sidebar from deep Home")
        press(.right)
        expect(deep, atTop: false)
        for _ in 0..<(steps + 6) {
            press(.up)
            if expect("Home page ").contains(" feature-") { break }
        }
        expect("Home page feature-", atTop: true)
        capture("Full Home after Up")
        press(.up)
        let header = expect("Home page ", atTop: true)
        XCTAssertFalse(header.contains(" feature-"), header)
    }

    func testShelfButtonsAndLeftEdgeFromScrolledMovies() {
        launch()
        press(.down)
        press(.select)
        press(.down)
        expect("Movies page shelf-heading-0")
        for name in ["one", "two", "all"] {
            press(.right)
            expect("Movies page " + name)
        }
        press(.left, 3)
        expect("Movies page shelf-heading-0")
        press(.down)
        expect("Movies page card-0", atTop: false)
        press(.left)
        expect("Movies page menu-1", atTop: false)
        press(.right)
        expect("Movies page card-0", atTop: false)
        press(.up, 2)
        expect("Movies page feature-start", atTop: true)
        capture("Full Movies after Up")
    }

    func testPosterInfoCanBeSelectedWithoutAHold() {
        launch()
        press(.down)
        press(.select)
        // The public catalog can insert a shelf ahead of Watch Now during
        // launch. Check each actual landing before using poster indices.
        expect("Movies page feature-start", atTop: true)
        press(.down)
        expect("Movies page shelf-heading-0")
        press(.down)
        expect("Movies page card-0")
        press(.right)
        expect("Movies page card-1")
        press(.down)
        expect("Movies page card-info")
        capture("Poster information button")
        press(.select)
        expect("Movies detail ")
        press(.menu)
        expect("Movies page card-info")
        press(.up)
        expect("Movies page card-1")
        press(.left)
        expect("Movies page card-0")
    }

    private func dismissSearch() {
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 6))
        XCTAssertFalse(app.buttons["Cancel"].exists)
        press(.menu)
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 6))
    }

    func testSearchAcceptsTextOnFirstSelect() {
        launch()
        press(.down, 9)
        press(.select)
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 6))
        capture("Native search keyboard")
        // Enter two letters on the system keyboard and submit with its
        // Search key. The test catalog has no connected library.
        press(.select)
        press(.right)
        press(.select)
        XCTAssertEqual(app.textFields.firstMatch.value as? String, "ab")
        press(.down, 3)
        press(.select)
        XCTAssertTrue(keyboard.waitForNonExistence(timeout: 6))
        expect("Search page search-field")
        press(.right)
        expect("Search page clear-search")
    }

    func testSearchKeyboardFiltersAndCategories() {
        launch()
        press(.down, 9)
        press(.select)
        dismissSearch()
        expect("Search page search-field")
        press(.select)
        dismissSearch()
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
        press(.select)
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
        press(.select)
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
