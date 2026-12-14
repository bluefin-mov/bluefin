import XCTest
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

@MainActor final class BluefinSavedLibrariesTests: XCTestCase {
    private func account(_ id: String) -> AccountSession {
        var value = AccountSession(server: "https://library.example", token: "", userId: "user-" + id,
            username: "Library " + id, deviceId: "device", allowHttp: false)
        value.companionGeneration = nil
        value.meshSessionId = String(repeating: id, count: 64)
        value.meshServerIdentity = String(repeating: "f", count: 64)
        return value
    }
    func testTwoLibrariesRemainSeparateAcrossRestartAndRemoval() throws {
        var saved: [BluefinSavedLibrary] = []
        let first = BluefinSavedLibraries(read: { saved }, write: { saved = $0 })
        try first.save(account("a"), label: "Library A")
        try first.save(account("b"), label: "Library B")
        let restored = BluefinSavedLibraries(read: { saved }, write: { saved = $0 })
        XCTAssertEqual(try restored.load().map(\.account), [account("a"), account("b")])
        try restored.remove(account("a").meshSessionId!)
        XCTAssertEqual(try restored.load().map(\.account), [account("b")])
    }
    func testSameReferenceCannotAcquireAnotherAccount() throws {
        var saved: [BluefinSavedLibrary] = []
        let libraries = BluefinSavedLibraries(read: { saved }, write: { saved = $0 })
        let original = account("a"); try libraries.save(original, label: "A")
        var changed = original; changed.userId = "other"
        XCTAssertThrowsError(try libraries.save(changed, label: "Other"))
        XCTAssertEqual(try libraries.load().first?.account, original)
    }
    func testWriteFailureDoesNotPublishSelectableLibrary() throws {
        let libraries = BluefinSavedLibraries(read: { [] }, write: { _ in throw BluefinError.message("Protected write failed") })
        XCTAssertThrowsError(try libraries.save(account("a"), label: "A"))
        XCTAssertTrue(libraries.libraries.isEmpty)
    }
    func testGenericDeviceNamesAreDistinguishableWithoutSpecialHardwareCases() {
        XCTAssertEqual(BluefinDeviceLabel.make(custom: nil, systemName: "iPhone", installation: "install-abcdef"), "iPhone · ABCDEF")
        XCTAssertNotEqual(BluefinDeviceLabel.make(custom: nil, systemName: "iPhone", installation: "install-abcdef"),
            BluefinDeviceLabel.make(custom: nil, systemName: "iPhone", installation: "install-123456"))
        XCTAssertEqual(BluefinDeviceLabel.make(custom: "Duo", systemName: "iPhone", installation: "install-abcdef"), "Duo")
        XCTAssertLessThanOrEqual(BluefinDeviceLabel.make(custom: String(repeating: "é", count: 200), systemName: "iPhone", installation: nil).utf8.count, 128)
    }

}
