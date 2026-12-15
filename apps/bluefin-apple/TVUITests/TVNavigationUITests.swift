#if targetEnvironment(simulator)
import XCTest

@MainActor final class TVNavigationUITests: XCTestCase {
    func testNavigationPreferenceSurvivesRelaunch() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["BLUEFIN_TV_TEST_SUITE"] = UUID().uuidString
        let remote = XCUIRemote.shared
        app.launch()
        defer { app.terminate() }
        let tabs = app.tabBars.firstMatch
        let sidebar = app.buttons["sidebar-bluefin-connect"]
        XCTAssertTrue(tabs.waitForExistence(timeout: 12),
                      "Sidebar visible = \(sidebar.exists), alerts = \(app.alerts.count)")
        remote.press(.up)
        let settings = tabs.descendants(matching: .any)["Settings"].firstMatch
        let preference = app.buttons["tvNavigationLayout"].firstMatch
        for _ in 0..<8 {
            if preference.exists || (settings.exists && settings.hasFocus) { break }
            remote.press(.right)
        }
        XCTAssertFalse(tabs.descendants(matching: .any)["Library"].exists)
        if settings.exists && settings.hasFocus { remote.press(.select) }
        XCTAssertTrue(preference.waitForExistence(timeout: 6))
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
        XCTAssertTrue(app.buttons["sidebar-settings"].exists)
        XCTAssertTrue(app.buttons["Search"].exists)
        XCTAssertFalse(tabs.exists)
    }
}
#endif
