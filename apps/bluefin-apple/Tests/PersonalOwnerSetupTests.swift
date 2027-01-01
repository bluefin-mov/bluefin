#if BLUEFIN_NATIVE_REMOTE && BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS)
import XCTest
@testable import Bluefin

final class PersonalOwnerSetupTests: XCTestCase {
    private func target(_ marker: UInt8 = 2) throws -> PersonalAccountHead {
        try PersonalAccountHead(account: Data(repeating: 1, count: 32),
                                head: Data(repeating: marker, count: 32), sequence: 1)
    }

    func testRecoveryNeedsIndependentCodeAndAuthenticatesEntireFile() throws {
        let recovery = try PersonalRecovery(target: target(), archive: Data(repeating: 4, count: 8192),
                                            credential: Data(repeating: 7, count: 4096))
        let a = try recovery.seal()
        let b = try recovery.seal()
        XCTAssertEqual(a.code.count, 71)
        XCTAssertNil(a.file.range(of: Data(a.code.utf8)))
        XCTAssertNil(a.file.range(of: recovery.credential))
        XCTAssertThrowsError(try PersonalRecovery(file: a.file, code: b.code))
        let opened = try PersonalRecovery(file: a.file, code: a.code.lowercased().replacingOccurrences(of: "-", with: " "))
        XCTAssertEqual(opened.target, recovery.target)
        XCTAssertEqual(opened.archive, recovery.archive)
        XCTAssertTrue(opened.credential == recovery.credential)
        for i in [0, 36, 72, 100, 101, 400, a.file.count-1] {
            var damaged = a.file
            damaged[i] ^= 1
            XCTAssertThrowsError(try PersonalRecovery(file: damaged, code: a.code))
        }
        for size in [0, 12, 81, 98, 100, 128, a.file.count - 1] {
            XCTAssertThrowsError(try PersonalRecovery(file: a.file.prefix(size), code: a.code))
        }
        XCTAssertThrowsError(try PersonalRecovery(file: a.file, code: String(repeating: "-", count: 71)))
        XCTAssertThrowsError(try PersonalRecovery(file: Data(count: PersonalRecovery.maximum+1), code: a.code))
    }

    func testNoActivationWithoutExactStagedOwnerAndHistory() throws {
        let key = Data(repeating: 8, count: 32)
        let first = try target()
        let wrong = try target(3)
        let reserve = try OwnerAnchor(Data([4]) + key)
        XCTAssertThrowsError(try reserve.publish(first))
        let pending = try OwnerAnchor(reserve.bind(first))
        XCTAssertTrue(pending.canDiscard(first))
        XCTAssertFalse(pending.canDiscard(wrong))
        XCTAssertThrowsError(try pending.publish(first))
        XCTAssertThrowsError(try pending.stage(wrong, Data([1])))
        XCTAssertThrowsError(try pending.stage(first, Data()))
        let staged = try OwnerAnchor(pending.stage(first, Data([9])))
        XCTAssertFalse(staged.canDiscard(first))
        XCTAssertThrowsError(try staged.bind(first))
        XCTAssertEqual(try staged.stage(first, Data([9])), staged.data)
        XCTAssertThrowsError(try staged.stage(first, Data([10])))
        XCTAssertThrowsError(try staged.publish(wrong))
        let active = try staged.publish(first)
        XCTAssertEqual(active, Data([1]) + first.encoded + key)
        XCTAssertThrowsError(try OwnerAnchor(active))
        XCTAssertThrowsError(try OwnerAnchor(Data([3]) + first.encoded + key))
        XCTAssertThrowsError(try OwnerAnchor(Data([4]) + Data(count: 32)))
    }

    func testCanonicalNativePathsKeepFinalComponentsUnresolved() throws {
        let manager = FileManager.default
        let root = manager.temporaryDirectory.resolvingSymlinksInPath().appendingPathComponent(UUID().uuidString)
        let directory = root.appendingPathComponent("private folder")
        let redirect = root.appendingPathComponent("alias")
        try manager.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? manager.removeItem(at: root) }
        try manager.createSymbolicLink(at: redirect, withDestinationURL: directory)
        let parent = try XCTUnwrap(realpath(directory.path, nil))
        defer { free(parent) }
        for name in PersonalFile.allCases {
            let file = directory.appendingPathComponent(name.rawValue)
            try manager.createSymbolicLink(at: file, withDestinationURL: root)
            let expected = Array((String(cString: parent) + "/" + name.rawValue).utf8)
            XCTAssertEqual(try name.path(in: directory), expected)
            XCTAssertThrowsError(try name.path(in: redirect))
        }
    }

    func testBoundedRecoveryFile() throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: url) }
        try Data(count: PersonalRecovery.maximum+1).write(to: url)
        XCTAssertThrowsError(try PersonalRecovery.read(url))
        try Data([1, 2, 3]).write(to: url)
        XCTAssertEqual(try PersonalRecovery.read(url), Data([1, 2, 3]))
    }
}
#endif
