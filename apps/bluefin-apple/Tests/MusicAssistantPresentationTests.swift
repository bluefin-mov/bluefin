import XCTest
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

final class MusicAssistantPresentationTests: XCTestCase {
    func testInspectedServerCannotCarryCredentialsQueriesOrUnapprovedHTTP() throws {
        let account = UUID()
        for server in ["https://user:secret@music.example.com", "https://music.example.com?token=secret",
            "https://music.example.com#secret", "http://192.168.1.2:8095", "file:///private/data", "data:text/html,test"] {
            XCTAssertNil(AssistantPage(server: server, allowLocal: false, account: account))
        }
        let local = try XCTUnwrap(AssistantPage(server: "http://192.168.1.2:8095/ma/", allowLocal: true, account: account))
        XCTAssertTrue(local.permits(URL(string: "http://192.168.1.2:8095/ma/library"), account: account))
        XCTAssertFalse(local.permits(URL(string: "http://192.168.1.2/ma/library"), account: account))
    }
    func testRedirectsStayOnTheInspectedOrigin() throws {
        let account = UUID()
        let page = try XCTUnwrap(AssistantPage(server: "https://music.example.com/ma/", allowLocal: false, account: account))
        for destination in ["https://music.example.com/ma/library", "https://MUSIC.example.com:443/ma/?view=albums#current"] {
            XCTAssertTrue(page.permits(URL(string: destination), account: account))
        }
        for destination in ["https://music.example.com.evil.test/", "https://evil.test/", "http://music.example.com/",
            "https://music.example.com:444/", "https://user:secret@music.example.com/", "javascript:alert(1)", "about:blank"] {
            XCTAssertFalse(page.permits(URL(string: destination), account: account))
        }
        XCTAssertFalse(page.permits(nil, account: account))
    }
    func testRetiredOrDifferentAccountCannotNavigateEvenOnTheSameOrigin() throws {
        let owner = UUID()
        let page = try XCTUnwrap(AssistantPage(server: "https://music.example.com/", allowLocal: false, account: owner))
        XCTAssertTrue(page.permits(page.url, account: owner))
        XCTAssertFalse(page.permits(page.url, account: UUID()))
        XCTAssertFalse(page.permits(page.url, account: nil))
    }
}
