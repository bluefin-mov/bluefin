#if targetEnvironment(simulator)
import XCTest

@MainActor final class TVNavigationUITests: XCTestCase {
    private func capture(_ app: XCUIApplication, _ name: String) {
        let attachment = XCTAttachment(screenshot: app.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    func testSelectedGlassInBothAppearances() {
        continueAfterFailure = false
        for (name, mode) in [("Light", "1"), ("Dark", "2")] {
            let app = XCUIApplication()
            app.launchArguments = ["-bluefin.appearance", mode]
            app.launchEnvironment["BLUEFIN_TV_TEST_SUITE"] = UUID().uuidString
            app.launchEnvironment["BLUEFIN_HOME_FIXTURE"] = "1"
            app.launch()
            defer { app.terminate() }
            let home = app.buttons["top-0"]
            XCTAssertTrue(home.waitForExistence(timeout: 15))
            XCTAssertTrue(app.buttons["featuredPlay"].waitForExistence(timeout: 8))
            XCTAssertTrue(home.hasFocus)
            capture(app, "TV\(name)")
            XCUIRemote.shared.press(.down)
            capture(app, "Hero\(name)")
        }
    }

    func testReturnFromLaterResumeCardsToNavigation() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["BLUEFIN_TV_TEST_SUITE"] = UUID().uuidString
        app.launchEnvironment["BLUEFIN_HOME_FIXTURE"] = "1"
        let remote = XCUIRemote.shared
        app.launch()
        defer { app.terminate() }
        let home = app.buttons["top-0"]
        XCTAssertTrue(home.waitForExistence(timeout: 12))
        let play = app.buttons["featuredPlay"]
        let ready = play.waitForExistence(timeout: 6)
        capture(app, "Home")
        XCTAssertTrue(ready, String(app.debugDescription.prefix(4800)))
        XCTAssertTrue(home.hasFocus, app.debugDescription.split(separator: "\n").filter { $0.contains("Focused") }.joined())
        remote.press(.down)
        XCTAssertTrue(play.hasFocus || app.buttons["featuredDetails"].hasFocus)
        remote.press(.down)
        XCTAssertTrue(app.buttons["media-focus-1"].hasFocus)
        remote.press(.right)
        remote.press(.right)
        capture(app, "Later item")
        func focused() -> String { app.debugDescription.split(separator: "\n").filter { $0.contains("Focused") }.joined() }
        XCTAssertTrue(app.buttons["media-focus-3"].hasFocus, focused())
        remote.press(.up)
        XCTAssertTrue(play.hasFocus || app.buttons["featuredDetails"].hasFocus, focused())
        remote.press(.up)
        capture(app, "BackToBar")
        let back = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            [0,5,1,2,6,4].contains { app.buttons["top-\($0)"].hasFocus }
        }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [back], timeout: 3), .completed, focused())
    }

    func testGuideIsLiveTVAndRightMovesWindow() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["BLUEFIN_TV_TEST_SUITE"] = UUID().uuidString
        app.launchEnvironment["BLUEFIN_CATEGORY_FIXTURE"] = "4"
        app.launch()
        defer { app.terminate() }
        let remote = XCUIRemote.shared
        XCTAssertTrue(app.buttons["guideSearch"].waitForExistence(timeout: 15))
        XCTAssertFalse(app.buttons["liveTVGuide"].exists)
        let initial = app.staticTexts["guideDate"].value as? String
        let channel = app.buttons["guide-channel-public-live-ebs"]
        XCTAssertTrue(channel.waitForExistence(timeout: 14))
        capture(app, "Guide")
        for _ in 0..<2 { remote.press(.down) }
        for _ in 0..<20 where !channel.hasFocus {
            if app.debugDescription.split(separator: "\n").contains(where: { $0.contains("Focused") && $0.contains("guide-channel-") }) {
                remote.press(.up)
            } else { remote.press(.left) }
        }
        func focus() -> String { app.debugDescription.split(separator: "\n").filter { $0.contains("Focused") }.joined() }
        XCTAssertTrue(channel.hasFocus, focus())
        remote.press(.select)
        XCTAssertTrue(app.buttons["guideToggleFavorite"].waitForExistence(timeout: 4), focus())
        capture(app, "GuideActions")
        remote.press(.menu)
        for _ in 0..<20 where initial == app.staticTexts["guideDate"].value as? String {
            remote.press(.right)
        }
        capture(app, "GuideLater")
        XCTAssertNotEqual(initial, app.staticTexts["guideDate"].value as? String, focus())
        let later = app.staticTexts["guideDate"].value as? String
        for _ in 0..<20 where later == app.staticTexts["guideDate"].value as? String {
            remote.press(.right)
        }
        XCTAssertNotEqual(later, app.staticTexts["guideDate"].value as? String, focus())
        for _ in 0..<20 where later != app.staticTexts["guideDate"].value as? String {
            remote.press(.left)
        }
        XCTAssertEqual(later, app.staticTexts["guideDate"].value as? String, focus())
        capture(app, "GuideBack")
    }

    func testSportsReorderWithRemote() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["BLUEFIN_TV_TEST_SUITE"] = UUID().uuidString
        app.launchEnvironment["BLUEFIN_CATEGORY_FIXTURE"] = "6"
        let remote = XCUIRemote.shared
        app.launch()
        defer { app.terminate() }
        let more = app.buttons["sportsMore"]
        XCTAssertTrue(more.waitForExistence(timeout: 12))
        func focus() -> String { app.debugDescription.split(separator: "\n").filter { $0.contains("Focused") }.joined() }
        remote.press(.down)
        for _ in 0..<8 where !more.hasFocus { remote.press(.right) }
        XCTAssertTrue(more.hasFocus, focus())
        remote.press(.select)
        let edit = app.buttons["sportsEdit"]
        XCTAssertTrue(edit.waitForExistence(timeout: 6))
        capture(app, "SportsMore")
        if !edit.hasFocus { remote.press(.up) }
        if !edit.hasFocus { remote.press(.left) }
        if !edit.hasFocus { remote.press(.up) }
        XCTAssertTrue(edit.hasFocus, focus())
        remote.press(.select)
        let hockey = app.buttons["move-espn:hockey:nhl"]
        let football = app.buttons["move-espn:football:nfl"]
        XCTAssertTrue(hockey.waitForExistence(timeout: 6))
        if !hockey.hasFocus { remote.press(.down) }
        XCTAssertTrue(hockey.hasFocus, focus())
        remote.press(.select)
        remote.press(.down)
        capture(app, "SportsEdit")
        XCTAssertGreaterThan(hockey.frame.midY, football.frame.midY, focus())
        XCTAssertTrue(hockey.hasFocus, focus())
        remote.press(.select)
        app.terminate()
        app.launch()
        let first = app.buttons["league-espn:football:nfl"]
        XCTAssertTrue(first.waitForExistence(timeout: 12))
        XCTAssertLessThan(first.frame.midX, app.buttons["league-espn:hockey:nhl"].frame.midX)
    }

    func testDestinationCatalogs() throws {
        let app = XCUIApplication()
        app.launchEnvironment["BLUEFIN_TV_TEST_SUITE"] = UUID().uuidString
        for (id, title) in [(11, "Audiobooks"), (12, "Books"), (13, "YouTube"), (6, "Sports"), (2, "Music")] {
            app.launchEnvironment["BLUEFIN_CATEGORY_FIXTURE"] = String(id)
            app.launch()
            XCTAssertTrue(app.buttons["top-0"].waitForExistence(timeout: 12))
            if id == 11 || id == 12 {
                XCTAssertTrue(app.buttons["editionTopic"].waitForExistence(timeout: 8))
                XCTAssertTrue(app.buttons["editionSort"].exists)
                _ = app.staticTexts["Featured"].waitForExistence(timeout: 14)
                XCTAssertFalse(app.staticTexts["News & conversation"].exists)
            } else if id == 13 {
                let video = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "youtubeVideo-")).firstMatch
                _ = video.waitForExistence(timeout: 15)
            } else { _ = app.buttons.element(boundBy: 13).waitForExistence(timeout: 9) }
            capture(app, title)
            app.terminate()
        }
    }

    func testDiscoverSections() throws {

        let app = XCUIApplication()
        app.launchEnvironment["BLUEFIN_TV_TEST_SUITE"] = UUID().uuidString
        let remote = XCUIRemote.shared
        app.launch()
        defer { app.terminate() }
        XCTAssertTrue(app.buttons["top-0"].waitForExistence(timeout: 12))
        for _ in 0..<6 where !app.buttons["top-0"].hasFocus { remote.press(.up) }
        for _ in 0..<6 { remote.press(.right) }
        remote.press(.select)
        XCTAssertTrue(app.buttons["more-10"].waitForExistence(timeout: 6))
        remote.press(.down)
        if app.buttons["editTabs"].hasFocus { remote.press(.left) }
        if app.buttons["more-settings"].hasFocus { remote.press(.left) }
        remote.press(.down)
        capture(app, "BeforePodcast")
        if app.buttons["more-11"].hasFocus { remote.press(.left) }
        XCTAssertTrue(app.buttons["more-10"].hasFocus)
        remote.press(.select)
        XCTAssertTrue(app.textFields["mediaSearch"].waitForExistence(timeout: 5))
        _ = app.staticTexts["News & conversation"].waitForExistence(timeout: 8)
        capture(app, "Podcasts")
        remote.press(.menu)
        if app.buttons["top--1"].hasFocus { remote.press(.down) }
    }

    func testMoreReordersWithRemoteAndPersists() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["BLUEFIN_TV_TEST_SUITE"] = UUID().uuidString
        let remote = XCUIRemote.shared
        app.launch()
        defer { app.terminate() }
        let bar = app.buttons["top-0"]
        XCTAssertTrue(bar.waitForExistence(timeout: 12))
        let more = app.buttons["top--1"]
        let edit = app.buttons["editTabs"]
        for _ in 0..<6 where !bar.hasFocus { remote.press(.up) }
        for _ in 0..<7 {
            if edit.exists || (more.exists && more.hasFocus) { break }
            remote.press(.right)
        }
        if !more.hasFocus { capture(app, "BeforeMore") }
        XCTAssertTrue(more.hasFocus, app.debugDescription.split(separator: "\n").filter { $0.contains("Focused") }.joined())
        remote.press(.select)
        XCTAssertTrue(edit.waitForExistence(timeout: 6))
        capture(app, "More")
        for id in [10, 11, 12, 13] {
            let tile = app.buttons["more-\(id)"]
            XCTAssertTrue(tile.exists)
            XCTAssertTrue(app.windows.firstMatch.frame.contains(tile.frame))
        }
        func checkFocus(_ target: XCUIElement) {
            XCTAssertTrue(target.hasFocus, app.debugDescription.split(separator: "\n").filter { $0.contains("Focused") }.joined())
        }
        if more.exists && more.hasFocus { remote.press(.down) }
        if app.buttons["more-10"].hasFocus { remote.press(.right) }
        if !edit.hasFocus && !app.buttons["more-settings"].hasFocus { remote.press(.up) }
        if !edit.hasFocus { remote.press(.right) }
        checkFocus(edit)
        remote.press(.select)
        let podcasts = app.buttons["reorder-10"]
        XCTAssertTrue(podcasts.waitForExistence(timeout: 6))
        for _ in 0..<9 {
            if podcasts.hasFocus { break }
            remote.press(.down)
        }
        checkFocus(podcasts)
        remote.press(.select)
        remote.press(.up)
        checkFocus(podcasts)
        XCTAssertEqual(podcasts.value as? String, "6")
        remote.press(.select)
        let save = app.buttons["saveTabs"]
        for _ in 0..<8 {
            if save.hasFocus || app.buttons["Cancel"].hasFocus { break }
            remote.press(.up)
        }
        if !save.hasFocus { remote.press(.right) }
        checkFocus(save)
        remote.press(.select)
        XCTAssertTrue(edit.waitForExistence(timeout: 6))
        XCTAssertTrue(app.buttons["more-4"].exists)
        app.terminate()
        app.launch()
        XCTAssertTrue(bar.waitForExistence(timeout: 12))
        XCTAssertTrue(app.buttons["top-10"].exists)
        XCTAssertFalse(app.buttons["top-4"].exists)
    }

    func testNavigationPreferenceSurvivesRelaunch() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["BLUEFIN_TV_TEST_SUITE"] = UUID().uuidString
        let remote = XCUIRemote.shared
        app.launch()
        defer { app.terminate() }
        let tabs = app.buttons["top-0"]
        let sidebar = app.buttons["sidebar-bluefin-connect"]
        XCTAssertTrue(tabs.waitForExistence(timeout: 12),
                      "Sidebar visible = \(sidebar.exists), alerts = \(app.alerts.count)")
        for _ in 0..<6 where !tabs.hasFocus { remote.press(.up) }
        let more = app.buttons["top--1"]
        let settings = app.buttons["more-settings"]
        let preference = app.buttons["tvNavigationLayout"].firstMatch
        for _ in 0..<7 {
            if settings.exists || (more.exists && more.hasFocus) { break }
            remote.press(.right)
        }
        XCTAssertFalse(tabs.descendants(matching: .any)["Library"].exists)
        XCTAssertFalse(tabs.descendants(matching: .any)["Settings"].exists)
        if !more.hasFocus { capture(app, "BeforeMore") }
        XCTAssertTrue(more.hasFocus, app.debugDescription.split(separator: "\n").filter { $0.contains("Focused") }.joined())
        remote.press(.select)
        XCTAssertTrue(settings.waitForExistence(timeout: 6))
        if more.exists && more.hasFocus { remote.press(.down) }
        if app.buttons["more-10"].hasFocus { remote.press(.right) }
        if !settings.hasFocus && !app.buttons["editTabs"].hasFocus { remote.press(.up) }
        if !settings.hasFocus { remote.press(.left) }
        XCTAssertTrue(settings.hasFocus, app.debugDescription.split(separator: "\n").filter { $0.contains("Focused") }.joined())
        remote.press(.select)
        XCTAssertTrue(preference.waitForExistence(timeout: 6))
        capture(app, "Settings")
        XCTAssertTrue(app.buttons["openWatchRooms"].exists)
        XCTAssertTrue(app.buttons["connect"].exists)
        let row = app.cells["Navigation"].firstMatch
        for expected in ["Sidebar", "Top bar", "Sidebar"] {
            for _ in 0..<9 {
                if preference.hasFocus || (row.exists && row.hasFocus) { break }
                remote.press(.down)
            }
            XCTAssertTrue(preference.hasFocus || (row.exists && row.hasFocus),
                          "Before switching to \(expected), focus was on " +
                          app.debugDescription.split(separator: "\n").filter { $0.contains("Focused") }.joined())
            remote.press(.select)
            XCTAssertTrue(preference.waitForExistence(timeout: 5))
            XCTAssertEqual(preference.value as? String, expected)
        }
        XCTAssertTrue(sidebar.waitForExistence(timeout: 5))
        app.terminate()
        app.launch()
        XCTAssertTrue(sidebar.waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["sidebar-more"].exists)
        XCTAssertTrue(app.buttons["Search"].exists)
        XCTAssertFalse(tabs.exists)
    }
}
#endif
