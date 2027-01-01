#if os(iOS) && BLUEFIN_NATIVE_REMOTE && BLUEFIN_NATIVE_PERSONAL_REMOTE
import XCTest
@testable import Bluefin

final class PersonalJoinJournalTests: XCTestCase {
    func testBrowserApprovalLabelMatchesConnect() {
        let peer = BluefinDevicePeer(endpointID: Array(repeating: 0xab, count: 32),
                                     certificateSHA256: Array(repeating: 5, count: 32))
        XCTAssertEqual(peer.browserApprovalLabel, "Bluefin abababab · 050505050505")
    }

    func testInterruptedViewerAndAdministratorPublishOnlyTheReviewedTransition() throws {
        let original = try PersonalAccountHead(account: Data(repeating: 1, count: 32),
                                                head: Data(repeating: 2, count: 32), sequence: 1)
        let next = try PersonalAccountHead(account: original.account, head: Data(repeating: 3, count: 32), sequence: 2)
        let later = try PersonalAccountHead(account: original.account, head: Data(repeating: 4, count: 32), sequence: 3)
        let foreign = try PersonalAccountHead(account: next.head, head: later.head, sequence: 2)
        let peer = BluefinDevicePeer(endpointID: Array(repeating: 5, count: 32),
                                     certificateSHA256: Array(repeating: 6, count: 32))
        let other = BluefinDevicePeer(endpointID: peer.certificateSHA256, certificateSHA256: peer.endpointID)
        let key = Data(repeating: 7, count: 32)
        let proof = Data("public test evidence".utf8)
        for role in [PersonalJoinIntent.Role.administrator, .viewer, .browser] {
            let manager = FileManager.default
            let folder = manager.temporaryDirectory.resolvingSymlinksInPath().appendingPathComponent(UUID().uuidString)
            try manager.createDirectory(at: folder, withIntermediateDirectories: false)
            defer { try? manager.removeItem(at: folder) }
            let initial = role == .viewer ? PersonalJoinJournal.prepared(prior: original, peer: peer, key: key) :
                PersonalJoinIntent.active(original, key: key)
            let target = role == .viewer ? later : next
            var anchor = initial
            var denied = false
            func reopen(_ selected: BluefinDevicePeer) throws -> PersonalJoinJournal {
                try PersonalJoinJournal(role: role, peer: selected, prior: original, key: key,
                                        original: anchor, directory: folder) { old, new in
                    guard !denied, old == anchor else { throw PersonalRemoteError.changed }
                    anchor = new
                }
            }
            let journal = try reopen(peer)
            XCTAssertThrowsError(try journal.publish(target))
            XCTAssertThrowsError(try journal.stage(next, later, proof))
            XCTAssertThrowsError(try journal.stage(original, foreign, proof))
            XCTAssertThrowsError(try journal.stage(original, target, Data()))
            XCTAssertThrowsError(try journal.stage(original, target, Data(count: PersonalJoinJournal.limit + 1)))
            if role != .viewer { XCTAssertThrowsError(try journal.stage(original, later, proof)) }
            if role == .browser {
                let retry = try reopen(peer)
                denied = true
                XCTAssertThrowsError(try retry.publish(original))
                denied = false
                try retry.publish(original)
                XCTAssertTrue(retry.published)
                XCTAssertEqual(anchor, initial)
                XCTAssertThrowsError(try retry.publish(original))
            }
            denied = true
            XCTAssertThrowsError(try journal.stage(original, target, proof))
            XCTAssertEqual(anchor, initial)
            XCTAssertNil(journal.pending)
            denied = false
            journal.withCallbacks { context, stage, publish in
                var old = original.native
                var new = target.native
                XCTAssertFalse(stage(nil, &old, &new, nil, 0))
                XCTAssertFalse(publish(context, nil))
                let ok = proof.withUnsafeBytes { bytes in
                    stage(context, &old, &new, bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count)
                }
                XCTAssertTrue(ok)
            }
            let staged = anchor
            if role != .viewer {
                let otherRole: PersonalJoinIntent.Role = role == .administrator ? .browser : .administrator
                XCTAssertThrowsError(try PersonalJoinJournal(role: otherRole, peer: peer, prior: original,
                    key: key, original: staged, directory: folder, replace: { _, _ in XCTFail() }))
            }
            XCTAssertThrowsError(try journal.stage(original, target, proof))
            XCTAssertThrowsError(try journal.publish(original))
            let stale = try reopen(peer)
            let recovered = try stale.recovery()
            XCTAssertEqual(recovered.0, target)
            XCTAssertEqual(recovered.1, proof)
            denied = true
            XCTAssertThrowsError(try stale.publish(target))
            denied = false
            XCTAssertEqual(anchor, staged)
            XCTAssertThrowsError(try reopen(other))
            let file = try XCTUnwrap(try manager.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil).first)
            try Data("changed".utf8).write(to: file)
            XCTAssertThrowsError(try stale.recovery())
            XCTAssertThrowsError(try stale.publish(target))
            try manager.removeItem(at: file)
            try manager.createSymbolicLink(at: file, withDestinationURL: folder)
            XCTAssertThrowsError(try stale.recovery())
            try manager.removeItem(at: file)
            try proof.write(to: file)
            let resumed = try reopen(peer)
            resumed.withCallbacks { context, _, publish in
                var new = target.native
                XCTAssertTrue(publish(context, &new))
                XCTAssertFalse(publish(context, &new))
            }
            XCTAssertEqual(anchor, PersonalJoinIntent.active(target, key: key))
            XCTAssertFalse(manager.fileExists(atPath: file.path))
            try proof.write(to: file)
            XCTAssertThrowsError(try stale.publish(target))
        }
    }
}
#endif
