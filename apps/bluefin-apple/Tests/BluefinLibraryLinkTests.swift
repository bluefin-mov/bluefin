import XCTest
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

@MainActor final class BluefinLibraryLinkTests: XCTestCase {
    private let peer = BluefinDevicePeer(endpointID: Array(repeating: 2, count: 32),
        certificateSHA256: Array(repeating: 3, count: 32))
    private var route: BluefinLibraryRoute {
        .init(routeId: String(repeating: "4", count: 64), serverAddress: .object(["service": .string("bluefin/connect/1")]),
            userId: "account", label: "Library")
    }
    private var identity: MeshIdentity {
        .init(deviceSeed: String(repeating: "1", count: 64), deviceId: "recipient",
            beginRequestId: String(repeating: "5", count: 64), finishRequestId: String(repeating: "6", count: 64))
    }
    private var snapshot: BluefinLibraryPairingSnapshot { .init(seed: String(repeating: "7", count: 64), peers: [peer], routes: []) }
    private func json<T: Encodable>(_ value: T) throws -> MeshJSON {
        try JSONDecoder().decode(MeshJSON.self, from: JSONEncoder().encode(value))
    }
    private func receiver(registered: Bool) -> BluefinLibraryReceiver {
        .init(peer: peer, route: route, requestId: String(repeating: "8", count: 64),
            revokeRequestId: String(repeating: "9", count: 64), deviceId: identity.deviceId,
            registrationId: registered ? String(repeating: "a", count: 64) : nil,
            shortCode: registered ? "ABCD-EFGH" : nil, state: registered ? "pending" : "registering")
    }
    private func isolatedIO() -> BluefinLibraryLinkIO {
        var io = BluefinLibraryLinkIO()
        io.identity = { self.identity }
        io.isPeerSaved = { $0 == self.peer }
        io.canBegin = { true }
        io.directory = { nil }
        io.savedWork = {}
        io.accept = { _, _ in XCTFail("Unexpected account adoption") }
        return io
    }

    func testSavedNASRequestCompletesBeforeContactingSleepingPhone() async throws {
        var saved = BluefinLibraryJournal(receivers: [receiver(registered: true)])
        let store = LibraryStore(loadSession: { nil })
        var operations: [String] = []
        var accepted = false
        var io = isolatedIO()
        io.load = { saved }; io.save = { saved = $0 }
        let prepared = MeshSavedSession(serverAddress: route.serverAddress, sessionId: "session",
            deviceSeed: identity.deviceSeed, apiOrigin: "https://library.example",
            deviceId: identity.deviceId, userId: route.userId)
        io.accept = { _, session in
            XCTAssertEqual(saved.receivers.first?.session?.sessionId, session.sessionId,
                "Persist the exact device session before account adoption")
            accepted = true
        }
        io.call = { operation, fields, _ in
            operations.append(operation)
            switch operation {
            case "meshLibraryLinkListen": return .object(["listening": .bool(true)])
            case "meshLibraryLinkStatus": return .object(["notices": .array([])])
            case "meshDeviceAccessResolve":
                XCTAssertFalse(accepted)
                return try MeshJSON.from(["kind": "approved", "requestId": fields["requestId"]!,
                    "registrationId": fields["registrationId"]!, "session": ["kind": "session"]])
            case "meshDeviceAccessSessionPrepare": return try self.json(prepared)
            case "meshLibraryLinkExchange":
                XCTAssertTrue(accepted, "The phone must not be needed after NAS approval")
                throw BluefinError.message("Phone asleep")
            default: XCTFail("Unexpected operation " + operation); throw CancellationError()
            }
        }
        let worker = BluefinLibraryLinks(io: io)
        try await worker.advance(pairing: snapshot, store: store, context: store.accountContext)
        XCTAssertTrue(accepted)
        XCTAssertEqual(saved.receivers.first?.state, "connected")
        XCTAssertLessThan(try XCTUnwrap(operations.firstIndex(of: "meshDeviceAccessResolve")),
            try XCTUnwrap(operations.firstIndex(of: "meshLibraryLinkExchange")))
    }

    func testLostRegistrationReplyReplaysTheExactSavedIdentityAndRequestAfterRestart() async throws {
        let initial = receiver(registered: false)
        var saved = BluefinLibraryJournal(receivers: [initial])
        let store = LibraryStore(loadSession: { nil })
        var requests: [MeshJSON] = []
        var io = isolatedIO()
        io.load = { saved }; io.save = { saved = $0 }
        io.call = { operation, fields, _ in
            switch operation {
            case "meshLibraryLinkListen": return .object(["listening": .bool(true)])
            case "meshLibraryLinkStatus": return .object(["notices": .array([])])
            case "meshDeviceAccessRegister":
                XCTAssertEqual(saved.receivers.first?.requestId, fields["requestId"] as? String)
                XCTAssertEqual(saved.receivers.first?.route, self.route)
                requests.append(try MeshJSON.from(fields))
                throw BluefinError.message("Reply lost")
            default: XCTFail("Unexpected operation " + operation); throw CancellationError()
            }
        }
        for _ in 0..<2 {
            let restarted = BluefinLibraryLinks(io: io)
            do {
                try await restarted.advance(pairing: snapshot, store: store, context: store.accountContext)
                XCTFail("Synthetic network failure was swallowed")
            } catch {}
        }
        XCTAssertEqual(requests.count, 2)
        XCTAssertEqual(requests.first, requests.last)
        XCTAssertEqual(saved.receivers.first?.requestId, initial.requestId)
        XCTAssertNil(saved.receivers.first?.registrationId)
    }

    func testChangingIssuerCannotApproveThePreviouslyVisibleLibrary() async throws {
        let store = LibraryStore(loadSession: { nil })
        var issuer = AccountSession(server: "https://library.example", token: "", userId: "account",
            username: "Account", deviceId: "issuer", allowHttp: false)
        issuer.meshSessionId = "issuer-session"
        store.session = issuer
        let notice = BluefinLibraryNotice(peer: peer, route: route, requestId: String(repeating: "8", count: 64),
            registrationId: String(repeating: "a", count: 64), recipientFingerprint: String(repeating: "b", count: 64))
        var saved = BluefinLibraryJournal()
        var approvals = 0
        var io = isolatedIO()
        io.load = { saved }; io.save = { saved = $0 }
        io.call = { operation, _, _ in
            switch operation {
            case "meshLibraryLinkRoute": return try self.json(self.route)
            case "meshLibraryLinkListen": return .object(["listening": .bool(true)])
            case "meshLibraryLinkStatus": return .object(["notices": try self.json([notice])])
            case "meshRequestIdCreate":
                store.session?.userId = "different-account"
                return .object(["requestId": .string(String(repeating: "c", count: 64))])
            case "meshDeviceAccessApprove":
                approvals += 1
                return .object(["approved": .bool(true)])
            default: XCTFail("Unexpected operation " + operation); throw CancellationError()
            }
        }
        try await BluefinLibraryLinks(io: io).advance(pairing: snapshot, store: store, context: store.accountContext)
        XCTAssertEqual(approvals, 0)
        XCTAssertTrue(saved.approvals.isEmpty)
    }
    func testManualInputUsesShortCodeApprovalWithoutDecodingACapsule() async throws {
        let store = LibraryStore(loadSession: { nil })
        var issuer = AccountSession(server: "https://library.example", token: "", userId: "account",
            username: "Account", deviceId: "issuer", allowHttp: false)
        issuer.meshSessionId = "issuer-session"; store.session = issuer
        var inputs: [String] = []
        var io = MeshPairingIO()
        io.approveShortCode = { code, captured in
            XCTAssertTrue(captured === store)
            inputs.append(code)
        }
        let model = MeshPairingModel(io: io) { _ in
            XCTFail("Short code entry must not invoke the capsule decoder")
            throw CancellationError()
        }
        let owner = UUID()
        XCTAssertTrue(model.claimPresentation(owner))
        try await XCTUnwrap(model.decode(" abcd-oefl ", owner: owner, store: store)).value
        XCTAssertEqual(inputs, ["ABCD0EF1"])
        model.releasePresentation(owner)
    }

    func testShortCodeApprovalSavesLookupAndReplaysExactApprovalAfterRestart() async throws {
        var saved = BluefinLibraryJournal()
        let store = LibraryStore(loadSession: { nil })
        var issuer = AccountSession(server: "https://library.example", token: "", userId: "account",
            username: "Account", deviceId: "issuer", allowHttp: false)
        issuer.meshSessionId = "issuer-session"; store.session = issuer
        var sent: [MeshJSON] = []
        var previews = 0
        var io = isolatedIO()
        io.load = { saved }; io.save = { saved = $0 }
        io.call = { operation, fields, current in
            XCTAssertEqual(current, operation == "meshRequestIdCreate" ? nil : issuer)
            switch operation {
            case "meshRequestIdCreate": return .object(["requestId": .string(String(repeating: "c", count: 64))])
            case "meshDeviceAccessPreview":
                previews += 1
                XCTAssertEqual(saved.manual?.first?.shortCode, "ABCD0EF1")
                return .object(["registrationId": .string(String(repeating: "a", count: 64)),
                    "recipientFingerprint": .string(String(repeating: "b", count: 64))])
            case "meshDeviceAccessApprove":
                XCTAssertEqual(saved.manual?.first?.registrationId, fields["registrationId"] as? String)
                sent.append(try MeshJSON.from(fields))
                if sent.count == 1 { throw BluefinError.message("Reply lost") }
                return .object(["approved": .bool(true)])
            default: XCTFail("Unexpected " + operation); throw CancellationError()
            }
        }
        let first = BluefinLibraryLinks(io: io, automaticallyRecover: false)
        try await first.approveShortCode(" abcd-oefl ", store: store)
        XCTAssertEqual(previews, 0, "Commit the intent before looking up the code")
        do {
            try await first.advanceManualOnly(store: store, context: store.accountContext)
            XCTFail("Synthetic lost reply must retain pending approval")
        } catch {}
        let restarted = BluefinLibraryLinks(io: io, automaticallyRecover: false)
        try await restarted.advanceManualOnly(store: store, context: store.accountContext)
        XCTAssertEqual(sent.count, 2)
        XCTAssertEqual(sent.first, sent.last)
        XCTAssertEqual(previews, 1)
        XCTAssertEqual(saved.manual?.first?.approved, true)
    }

    func testDirectoryFailureDoesNotFallThroughToAccountApproval() async throws {
        var saved = BluefinLibraryJournal()
        let store = LibraryStore(loadSession: { nil })
        var requests: [MeshJSON] = []
        var io = isolatedIO()
        io.load = { saved }; io.save = { saved = $0 }; io.directory = { self.route.serverAddress }
        io.call = { operation, fields, _ in
            switch operation {
            case "meshRequestIdCreate": return .object(["requestId": .string(String(repeating: "c", count: 64))])
            case "meshConnectOfferResolve":
                XCTAssertEqual(saved.lookups?.first?.requestId, fields["requestId"] as? String)
                requests.append(try MeshJSON.from(fields))
                throw BluefinError.message("Directory unavailable")
            default: XCTFail("An unavailable directory cannot approve a different code: " + operation); throw CancellationError()
            }
        }
        let first = BluefinLibraryLinks(io: io, automaticallyRecover: false)
        try await first.approveShortCode("ABCD-EFGH", store: store)
        for _ in 0..<2 {
            let restarted = BluefinLibraryLinks(io: io, automaticallyRecover: false)
            do {
                try await restarted.advanceManualOnly(store: store, context: store.accountContext)
                XCTFail("Synthetic failure was swallowed")
            } catch {}
        }
        XCTAssertEqual(requests.count, 2); XCTAssertEqual(requests.first, requests.last)
        XCTAssertTrue((saved.manual ?? []).isEmpty)
        XCTAssertEqual(saved.lookups?.first?.state, "pending")
    }

    func testSavedPeerReceiptFinishesLookupWithoutClaimingAgain() async throws {
        var lookup = BluefinConnectLookup(shortCode: "ABCDEFGH", requestId: String(repeating: "c", count: 64),
            deviceId: identity.deviceId, serverAddress: route.serverAddress, issuerSessionId: nil)
        lookup.code = "MC1-EXACT-SAVED-CAPSULE"; lookup.peer = peer; lookup.state = "resolved"
        var saved = BluefinLibraryJournal(lookups: [lookup])
        let store = LibraryStore(loadSession: { nil })
        var io = isolatedIO()
        io.load = { saved }; io.save = { saved = $0 }
        io.receivePeer = { _, _ in XCTFail("The confirmed peer is already durable"); return false }
        io.call = { operation, _, _ in XCTFail("A saved receipt needs no new resolve or claim: " + operation); throw CancellationError() }
        try await BluefinLibraryLinks(io: io, automaticallyRecover: false)
            .advanceManualOnly(store: store, context: store.accountContext)
        XCTAssertEqual(saved.lookups?.first?.state, "connected")
    }

}
