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
        let settings = app.buttons["openAccount"]
        remote.press(.up)
        let library = tabs.descendants(matching: .any)["Library"].firstMatch
        for _ in 0..<8 {
            if settings.exists || (library.exists && library.hasFocus) { break }
            remote.press(.right)
        }
        if library.exists && library.hasFocus { remote.press(.select) }
        XCTAssertTrue(settings.waitForExistence(timeout: 4))
        remote.press(.down)
        if !settings.hasFocus { remote.press(.right) }
        if !settings.hasFocus { remote.press(.down) }
        XCTAssertTrue(settings.hasFocus)
        remote.press(.select)
        let preference = app.buttons["tvNavigationLayout"].firstMatch
        XCTAssertTrue(preference.waitForExistence(timeout: 6))
        let row = app.cells["Navigation"].firstMatch
        for _ in 0..<8 {
            if preference.hasFocus || (row.exists && row.hasFocus) { break }
            remote.press(.down)
        }
        XCTAssertTrue(preference.hasFocus || (row.exists && row.hasFocus))
        XCTAssertEqual(preference.value as? String, "Top bar")
        for expected in ["Sidebar", "Top bar", "Sidebar"] {
            remote.press(.select)
            XCTAssertEqual(preference.value as? String, expected)
        }
        remote.press(.menu)
        XCTAssertTrue(sidebar.waitForExistence(timeout: 5))
        app.terminate()
        app.launch()
        XCTAssertTrue(sidebar.waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["More"].exists)
        XCTAssertTrue(app.buttons["Search"].exists)
        XCTAssertFalse(tabs.exists)
    }
}
#endif
