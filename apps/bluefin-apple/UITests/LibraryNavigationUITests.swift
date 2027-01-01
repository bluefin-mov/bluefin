import XCTest
import SwiftUI
import UIKit

@MainActor final class LibraryNavigationUITests: XCTestCase {
    private var application: XCUIApplication?

    override func tearDownWithError() throws {
        if let application {
            attach(application, phase: "final")
            application.terminate()
        }
        XCUIDevice.shared.orientation = .portrait
        try super.tearDownWithError()
    }

    func testMusicHomeTabsAndCompactPlayer() {
        continueAfterFailure = false
        let app = XCUIApplication()
        application = app
        app.launchArguments = ["--bluefin-ui-music-dock", "-bluefin.appearance", "2", "-bluefin.tabOrder", "0,5,1,2"]
        app.launch()
        let bar = app.tabBars.firstMatch, mini = app.buttons["expandMusicPlayer"]
        XCTAssertTrue(bar.waitForExistence(timeout: 20))
        XCTAssertTrue(mini.waitForExistence(timeout: 10))
        let music = bar.buttons["Music"]
        XCTAssertTrue(music.waitForExistence(timeout: 10))
        music.tap()
        let menu = app.buttons["musicSource"]
        XCTAssertTrue(menu.waitForExistence(timeout: 10))
        XCTAssertEqual(menu.value as? String, "Library")
        // Use the same catalog and section selector as a real launch. There
        // should be a single tab bar with no second strip above the player.
        for name in ["Home", "New", "Radio", "Library", "Search"] {
            XCTAssertTrue(music.isSelected)
            XCTAssertEqual(app.tabBars.count, 1)
            menu.tap()
            let control = app.buttons["musicTab_" + name]
            XCTAssertTrue(control.waitForExistence(timeout: 8), name)
            control.tap()
            let selected = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == %@", name), object: menu)
            XCTAssertEqual(XCTWaiter.wait(for: [selected], timeout: 5), .completed)
            XCTAssertTrue(mini.waitForExistence(timeout: 5))
            attach(app, phase: name, fullScreen: true)
            if name == "Library" {
                XCTAssertTrue(app.buttons["musicLibrary_Playlists"].isHittable)
                XCTAssertTrue(app.buttons["musicLibrary_Songs"].isHittable)
            }
        }
        mini.tap()
        let title = app.staticTexts["nowPlayingTitle"]
        XCTAssertTrue(title.waitForExistence(timeout: 10))
        // A named element swipe is constrained to the 26pt title. Start on
        // that title and pull down through the full player, as a person would.
        let start = title.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        start.press(forDuration: 0.05, thenDragTo: start.withOffset(CGVector(dx: 0, dy: 170)))
        XCTAssertTrue(title.waitForNonExistence(timeout: 5))
        XCTAssertTrue(mini.waitForExistence(timeout: 10))
        XCTAssertTrue(mini.isHittable)
        mini.tap()
        XCTAssertTrue(title.waitForExistence(timeout: 5))
        app.buttons["Close Now Playing"].tap()
        XCTAssertTrue(title.waitForNonExistence(timeout: 5))
    }

    func testMusicLibraryKeepsSearchPlayerAndTabsReachableInsideSongs() {
        continueAfterFailure = false
        let app = XCUIApplication()
        application = app
        app.launchArguments = ["--bluefin-ui-music-dock", "-bluefin.tabOrder", "0,5,1,2"]
        app.launch()
        let music = app.tabBars.buttons["Music"]
        XCTAssertTrue(music.waitForExistence(timeout: 20))
        music.tap()
        let menu = app.buttons["musicSource"]
        XCTAssertTrue(menu.waitForExistence(timeout: 10))
        XCTAssertEqual(menu.value as? String, "Library")
        let songs = app.buttons["musicLibrary_Songs"]
        XCTAssertTrue(songs.waitForExistence(timeout: 20))
        songs.tap()
        let filter = app.textFields["musicCollectionFilter"]
        let mini = app.buttons["expandMusicPlayer"]
        let tabs = app.tabBars.firstMatch
        XCTAssertTrue(filter.waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["Shuffle"].waitForExistence(timeout: 10))
        XCTAssertTrue(filter.isHittable && mini.isHittable && tabs.exists)
        XCTAssertLessThan(filter.frame.maxY, mini.frame.minY)
        XCTAssertLessThanOrEqual(mini.frame.maxY, tabs.frame.minY + 8)
        mini.tap()
        let close = app.buttons["Close Now Playing"]
        XCTAssertTrue(close.waitForExistence(timeout: 10))
        close.tap()
        XCTAssertTrue(mini.waitForExistence(timeout: 10))
        XCTAssertTrue(mini.isHittable && filter.isHittable)
    }

    func testNowPlayingScrollBackBeforeMinimizing() {
        continueAfterFailure = false
        let app = XCUIApplication()
        application = app
        app.launchArguments = ["--bluefin-ui-music-dock", "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"]
        app.launch()
        XCUIDevice.shared.orientation = .landscapeLeft
        let mini = app.buttons["expandMusicPlayer"]
        XCTAssertTrue(mini.waitForExistence(timeout: 20))
        mini.tap()
        let viewport = app.scrollViews["nowPlayingViewport"]
        let title = app.staticTexts["nowPlayingTitle"]
        XCTAssertTrue(viewport.waitForExistence(timeout: 10))
        XCTAssertTrue(title.waitForExistence(timeout: 5))
        let top = title.frame.minY
        func drag(_ from: CGFloat, _ to: CGFloat) {
            let start = viewport.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: from))
            let end = viewport.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: to))
            start.press(forDuration: 0.1, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.3)
        }
        drag(0.75, 0.45)
        XCTAssertLessThan(title.frame.minY, top - 10)
        drag(0.2, 0.85)
        XCTAssertTrue(viewport.exists && title.exists)
        XCTAssertEqual(title.frame.minY, top, accuracy: 3)
        drag(0.2, 0.85)
        XCTAssertTrue(viewport.waitForNonExistence(timeout: 5))
        XCTAssertTrue(mini.isHittable)
        mini.tap()
        XCTAssertTrue(title.waitForExistence(timeout: 5))
        drag(0.75, 0.45)
        let minimize = app.buttons["minimizeFromBottom"]
        XCTAssertTrue(minimize.isHittable)
        minimize.tap()
        XCTAssertTrue(viewport.waitForNonExistence(timeout: 5))
        XCTAssertTrue(mini.isHittable)
    }

    func testNowPlayingCollapsesAndReopensFromSharedCatalog() {
        continueAfterFailure = false
        let app = XCUIApplication()
        application = app
        app.launchArguments = ["--bluefin-ui-music-dock", "-bluefin.appearance", "2"]
        app.launch()
        let mini = app.buttons["expandMusicPlayer"]
        let title = app.staticTexts["nowPlayingTitle"]
        for orientation in [UIDeviceOrientation.portrait, .landscapeLeft] {
            XCUIDevice.shared.orientation = orientation
            XCTAssertTrue(mini.waitForExistence(timeout: 20))
            let window = app.windows.firstMatch
            let rotated = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
                let frame = window.frame
                return !frame.isEmpty && (frame.width > frame.height) == (orientation == .landscapeLeft)
            }, object: nil)
            XCTAssertEqual(XCTWaiter.wait(for: [rotated], timeout: 10), .completed)
            let screen = window.frame
            XCTAssertTrue(screen.contains(mini.frame))
            XCTAssertTrue(mini.isHittable)
            attach(app, phase: "Dock \(orientation.rawValue)", fullScreen: true)
            mini.tap()
            XCTAssertTrue(title.waitForExistence(timeout: 10))
            XCTAssertEqual(title.label, "Original audio check")
            XCTAssertFalse(app.buttons["minimizeFromBottom"].exists)
            XCTAssertTrue(app.buttons["Close Now Playing"].isHittable)
            XCTAssertTrue(app.buttons["musicPlayPause"].isHittable)
            for element in [title, app.buttons["Close Now Playing"], app.buttons["musicPlayPause"]] {
                XCTAssertTrue(screen.contains(element.frame), "Player control \(element.frame) outside \(screen)")
            }
            attach(app, phase: "Now Playing \(orientation.rawValue)", fullScreen: true)
            let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.28, dy: 0.3))
            start.press(forDuration: 0.08, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.28, dy: 0.77)))
            XCTAssertTrue(mini.waitForExistence(timeout: 10))
            mini.swipeUp()
            XCTAssertTrue(title.waitForExistence(timeout: 10))
            XCTAssertEqual(title.label, "Original audio check")
            app.buttons["Close Now Playing"].tap()
            XCTAssertTrue(mini.waitForExistence(timeout: 10))
        }
        app.buttons["room-close"].tap()
        XCTAssertTrue(mini.waitForNonExistence(timeout: 5))
    }

    func testSelectedGlassInBothAppearances() {
        continueAfterFailure = false
        for (name, mode) in [("Light", "1"), ("Dark", "2")] {
            let app = XCUIApplication()
            app.launchArguments = ["-bluefin.appearance", mode]
            app.launch()
            XCUIDevice.shared.orientation = .landscapeLeft
            defer { app.terminate() }
            let selected = app.buttons["sidebar-category-0"]
            XCTAssertTrue(selected.waitForExistence(timeout: 15))
            XCTAssertTrue(selected.isSelected)
            // Home omits the title in landscape. The utility group must
            // remain at the trailing safe edge even with no title view.
            let window = app.windows.firstMatch
            let connect = app.buttons["connect"].firstMatch
            let settings = app.buttons["openAccount"].firstMatch
            let search = app.buttons["openSearch"].firstMatch
            XCTAssertTrue(connect.waitForExistence(timeout: 5))
            XCTAssertTrue(settings.isHittable && search.isHittable && connect.isHittable)
            XCTAssertLessThan(search.frame.midX, settings.frame.midX)
            XCTAssertLessThan(settings.frame.midX, connect.frame.midX)
            let trailingGap = window.frame.maxX - connect.frame.maxX
            XCTAssertGreaterThanOrEqual(trailingGap, 0)
            XCTAssertLessThan(trailingGap, window.frame.width * 0.18)
            let initialControls = connect.frame
            let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            attachment.name = "Phone\(name)"
            attachment.lifetime = .keepAlways
            add(attachment)
            let rail = app.scrollViews["navigationSidebar"]
            if rail.exists {
                rail.swipeUp()
                XCTAssertEqual(connect.frame.midX, initialControls.midX, accuracy: 1)
                XCTAssertEqual(connect.frame.midY, initialControls.midY, accuracy: 1)
                let bottom = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
                bottom.name = "Scrolled\(name)"
                bottom.lifetime = .keepAlways
                add(bottom)
            }
            XCUIDevice.shared.orientation = .portrait
            XCTAssertTrue(app.tabBars.firstMatch.waitForExistence(timeout: 8))
            let portrait = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            portrait.name = "Portrait\(name)"
            portrait.lifetime = .keepAlways
            add(portrait)
        }
    }

    func testRemoteOffersPersonalDevicesBeforeGatewayReview() {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .portrait
        let app = XCUIApplication()
        application = app
        app.launchArguments = ["--bluefin-ui-library-navigation", "-bluefin.tabOrder", "1,2,3,4,5,0"]
        app.launch()
        let back = app.buttons["backToMore"]
        XCTAssertTrue(back.waitForExistence(timeout: 10))
        back.tap()
        XCTAssertTrue(app.buttons["editTabs"].waitForExistence(timeout: 10))

        // The fixture uses large accessibility text. Scroll within More and
        // the sheet without opening a website or contacting a gateway.
        func reveal(_ button: XCUIElement) {
            for _ in 0..<6 {
                if button.exists && button.isHittable { return }
                app.swipeUp()
            }
            XCTAssertTrue(button.isHittable)
        }
        let remote = app.buttons["more-remote"]
        reveal(remote)
        remote.tap()
        let personal = app.buttons["openPersonalRemote"]
        let gateway = app.buttons["openRemoteGateway"]
        let review = app.buttons["reviewRemote"]
        let linked = app.buttons["remoteLinkedDevices"]
        XCTAssertTrue(linked.waitForExistence(timeout: 10))
        XCTAssertFalse(personal.isHittable)
        let alternatives = app.buttons["alternateRemoteConnections"]
        reveal(alternatives)
        alternatives.tap()
        reveal(personal)
        XCTAssertTrue(personal.waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["openRemoteInBrowser"].exists)
        XCTAssertTrue(app.buttons["copyPersonalRemote"].exists)
        XCTAssertLessThan(personal.frame.minY, gateway.frame.minY)
        XCTAssertFalse(review.exists)
        reveal(gateway)
        gateway.tap()
        XCTAssertTrue(review.waitForExistence(timeout: 5))
        XCTAssertFalse(personal.exists)
        XCTAssertFalse(app.buttons["disconnectRemote"].exists)
        let returnToRemote = app.buttons["Back to Remote"]
        reveal(returnToRemote)
        returnToRemote.tap()
        XCTAssertTrue(personal.waitForExistence(timeout: 5))
        XCTAssertFalse(review.exists)
    }

    func testOverflowAndExpandedMoreKeepTheProductionFallbackPlayer() throws {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .portrait
        let app = XCUIApplication()
        application = app
        // The argument domain is process-local; the test does not rewrite the
        // user's saved tab order or any account/credential vault.
        app.launchArguments = ["--bluefin-ui-library-navigation",
                               "-bluefin.tabOrder", "1,2,3,4,5,0"]
        app.launch()

        let status = app.staticTexts["navigation-fixture-state"]
        XCTAssertTrue(status.waitForExistence(timeout: 10))
        let initial = try fixtureState(status)
        XCTAssertTrue(initial.preview)
        XCTAssertTrue(initial.samePlayback)
        XCTAssertFalse(initial.playbackID.isEmpty)
        XCTAssertEqual(initial.failure, "")
        XCTAssertEqual(initial.horizontalSizeClass, UIUserInterfaceSizeClass.compact.rawValue)
        XCTAssertEqual(initial.contentSizeCategory, UIContentSizeCategory(DynamicTypeSize.accessibility3).rawValue)

        let player = app.buttons["Now playing, Original audio check"]
        XCTAssertTrue(player.waitForExistence(timeout: 10))
        assertPlayer(player, in: app, clearOf: app.tabBars.firstMatch)
        attach(app, phase: "initial-overflow")

        let back = app.buttons["backToMore"]
        XCTAssertTrue(back.waitForExistence(timeout: 10))
        XCTAssertTrue(back.isHittable)
        back.tap()
        let edit = app.buttons["editTabs"]
        XCTAssertTrue(edit.waitForExistence(timeout: 10))
        XCTAssertTrue(edit.isHittable)

        // Use the real on-screen window. Production selects its sidebar when
        // width exceeds height; an oversized off-screen window is unnecessary.
        XCUIDevice.shared.orientation = .landscapeLeft
        let expanded = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            let frame = app.windows.firstMatch.frame
            return frame.width > frame.height
        }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [expanded], timeout: 10), .completed)

        let sidebar = app.descendants(matching: .any).matching(identifier: "navigationSidebar").firstMatch
        XCTAssertTrue(sidebar.waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["sidebar-more"].exists)
        let home = app.buttons["more-0"]
        XCTAssertTrue(home.waitForExistence(timeout: 10))
        XCTAssertTrue(home.isHittable)
        home.tap()
        let category = app.descendants(matching: .any).matching(identifier: "category-0").firstMatch
        XCTAssertTrue(category.waitForExistence(timeout: 10))
        let leftMore = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in !edit.exists }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [leftMore], timeout: 10), .completed)
        XCTAssertTrue(player.waitForExistence(timeout: 10))
        assertPlayer(player, in: app, clearOf: sidebar)
        XCTAssertFalse(app.tabBars.firstMatch.isHittable, "Wide navigation must use the visible sidebar")
        attach(app, phase: "expanded-home")

        let final = try fixtureState(status)
        XCTAssertEqual(final.failure, "")
        XCTAssertGreaterThan(final.width, final.height)
        XCTAssertEqual(final.horizontalSizeClass, UIUserInterfaceSizeClass.regular.rawValue)
        XCTAssertEqual(final.contentSizeCategory, initial.contentSizeCategory)
        XCTAssertEqual(final.playbackID, initial.playbackID)
        XCTAssertTrue(final.samePlayback, "Rotation and navigation must retain the original playback object")
    }

    private struct FixtureState: Decodable {
        let preview: Bool
        let samePlayback: Bool
        let playbackID: String
        let contentSizeCategory: String
        let horizontalSizeClass: Int
        let width: Double
        let height: Double
        let failure: String
    }

    private func fixtureState(_ element: XCUIElement) throws -> FixtureState {
        let value = try XCTUnwrap(element.value as? String)
        return try JSONDecoder().decode(FixtureState.self, from: Data(value.utf8))
    }

    private func assertPlayer(_ player: XCUIElement, in app: XCUIApplication, clearOf navigation: XCUIElement,
                              file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertTrue(player.isHittable, file: file, line: line)
        XCTAssertGreaterThanOrEqual(player.frame.height, 44, file: file, line: line)
        let window = app.windows.firstMatch.frame
        XCTAssertTrue(window.insetBy(dx: -1, dy: -1).contains(player.frame), file: file, line: line)
        XCTAssertTrue(navigation.exists, file: file, line: line)
        XCTAssertGreaterThan(navigation.frame.height, 0, file: file, line: line)
        XCTAssertTrue(window.intersects(navigation.frame), file: file, line: line)
        let playerFrame = player.frame, navigationFrame = navigation.frame
        XCTAssertTrue(playerFrame.maxX <= navigationFrame.minX || navigationFrame.maxX <= playerFrame.minX ||
                      playerFrame.maxY <= navigationFrame.minY || navigationFrame.maxY <= playerFrame.minY,
                      "The production player must not overlap visible native navigation", file: file, line: line)
    }

    private func attach(_ app: XCUIApplication, phase: String, fullScreen: Bool = false) {
        // Cropping to the app during rotation can use the previous orientation's bounds.
        let screenshot = XCTAttachment(screenshot: fullScreen ? XCUIScreen.main.screenshot() : app.screenshot())
        screenshot.name = "LibraryTabs \(phase) actual screen"
        screenshot.lifetime = .keepAlways
        add(screenshot)
        let hierarchy = XCTAttachment(string: app.debugDescription)
        hierarchy.name = "LibraryTabs \(phase) XCUI hierarchy"
        hierarchy.lifetime = .keepAlways
        add(hierarchy)
    }
}
