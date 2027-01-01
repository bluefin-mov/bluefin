import XCTest
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

@MainActor final class BluefinLibraryLinkTests: XCTestCase {
    func testNumericOfferSurvivesRestartAndCannotDeliverTwice() throws {
        typealias Offer = BluefinDeviceLinks.NumericOffer
        var offer = Offer(handle: "original")
        XCTAssertThrowsError(try offer.applying(attempt: 1, consume: true, approved: true))
        for attempt in 1...5 {
            XCTAssertTrue(offer.available)
            offer = try XCTUnwrap(offer.applying(attempt: attempt, consume: false, approved: false))
            offer = try JSONDecoder().decode(Offer.self, from: JSONEncoder().encode(offer))
            XCTAssertEqual(offer.handle, "original")
            XCTAssertEqual(offer.attempts, attempt)
            XCTAssertThrowsError(try offer.applying(attempt: attempt, consume: false, approved: false))
        }
        XCTAssertFalse(offer.available)
        XCTAssertThrowsError(try offer.applying(attempt: 6, consume: false, approved: false))
        XCTAssertThrowsError(try offer.applying(attempt: 5, consume: true, approved: false))
        let consumed = try offer.applying(attempt: 5, consume: true, approved: true)
        XCTAssertNil(try JSONDecoder().decode(Offer?.self, from: JSONEncoder().encode(consumed)))
    }

    func testSignedUpdateFindsExactOlderDeviceGrantDespiteFreshPublicPeer() {
        let grant = String(repeating: "a", count: 64)
        let bundle = "example.signed.tv"
        let prefix = BluefinKeychainServices.namespace(bundleID: bundle, reference: grant) { service, account in
            (service == bundle + ".mesh.device" && account == grant) || service == "mov.bluefin.app.device-links"
        }
        XCTAssertEqual(prefix, bundle)
        XCTAssertEqual(BluefinKeychainServices.namespace(bundleID: bundle, reference: grant) { _, _ in true }, "mov.bluefin.app")
        XCTAssertEqual(BluefinKeychainServices.namespace(bundleID: bundle, reference: grant) { service, account in
            service == bundle + ".mesh.device" && account != grant
        }, "mov.bluefin.app")
    }

    func testKeychainNamespaceKeepsSignedOutIdentityAndRejectsInvalidReferences() {
        let bundle = "example.signed.phone"
        XCTAssertEqual(BluefinKeychainServices.namespace(bundleID: bundle, reference: nil) { service, account in
            service == bundle + ".mesh.installation" && account == "account-device"
        }, bundle)
        for app in [nil, "mov.bluefin.app", bundle] {
            XCTAssertEqual(BluefinKeychainServices.namespace(bundleID: app, reference: "bad") { _, _ in
                XCTFail("Must not inspect a malformed credential reference")
                return true
            }, "mov.bluefin.app")
        }
    }

    func testRestoringPairingBeforeAccountSelectionUsesRealBridge() async throws {
        struct Status: Decodable, Sendable {
            let notices: [BluefinLibraryNotice]
            let reachable: Int
        }
        let status: Status = try await RustBridge.call("meshLibraryLinkStatus",
            fields: ["pairingSeed": String(repeating: "47", count: 32)])
        XCTAssertTrue(status.notices.isEmpty)
        XCTAssertEqual(status.reachable, 0)
    }

    private let peer = BluefinDevicePeer(endpointID: Array(repeating: 2, count: 32),
        certificateSHA256: Array(repeating: 3, count: 32))
    private var route: BluefinLibraryRoute {
        .init(routeId: String(repeating: "4", count: 64), serverAddress: .object(["service": .string("bluefin/connect/1"),
            "endpoint_id": .array(Array(repeating: .integer(21), count: 32)),
            "server_certificate_sha256": .array(Array(repeating: .integer(22), count: 32))]),
            userId: "account", label: "Library")
    }
    private var selectedAccount: AccountSession {
        var selected = AccountSession(server: "https://library.example", token: "", userId: route.userId,
            username: "Selected", deviceId: "tv", allowHttp: false)
        selected.meshSessionId = String(repeating: "1", count: 64)
        selected.meshServerIdentity = MeshServerIdentity.digest(route.serverAddress)
        return selected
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
        io.isLibraryPeerEligible = { $0 == self.peer }
        var handoffs: [BluefinLibraryHandoffIntent] = []
        io.handoffs = BluefinLibraryHandoffs(read: { handoffs }, write: { handoffs = $0 }, savedWork: {})
        io.canBegin = { true }
        io.directory = { nil }
        io.savedWork = {}
        io.accounts = { $0.session.map { [$0] } ?? [] }
        io.accept = { _, _, _ in XCTFail("Unexpected account adoption") }
        return io
    }

    func testNativeNetworkContactRestoresWithoutPromotingOrWaitingForPhone() async throws {
        let nas = BluefinDevicePeer(endpointID: Array(repeating: 11, count: 32),
            certificateSHA256: Array(repeating: 12, count: 32))
        let contact = BluefinNetworkContact(peer: nas, via: peer)
        var saved = BluefinLibraryJournal()
        let store = LibraryStore(loadSession: { nil })
        var io = isolatedIO()
        var online = true
        var expectedDirectCount = 1
        var observed: [String] = []
        io.load = { saved }; io.save = { saved = $0 }
        io.call = { operation, fields, _ in
            switch operation {
            case "meshLibraryLinkListen":
                XCTAssertEqual((fields["confirmedPeers"] as? [Any])?.count, expectedDirectCount)
                XCTAssertEqual((fields["offers"] as? [Any])?.count, 0)
                return .object([:])
            case "meshLibraryLinkStatus":
                return .object(["notices": .array([]), "contacts": try self.json(online ? [contact] : [])])
            case "meshLibraryLinkExchange":
                let target = try JSONDecoder().decode(BluefinDevicePeer.self,
                    from: JSONSerialization.data(withJSONObject: fields["peer"]!))
                observed.append(target.id)
                if target == nas { return .object(["routes": try self.json([self.route])]) }
                throw BluefinError.message("Phone asleep")
            case "meshRequestIdCreate": return .object(["requestId": .string(String(repeating: "b", count: 64))])
            case "meshDeviceAccessRegister":
                return .object(["requestId": .string(fields["requestId"] as! String),
                    "registrationId": .string(String(repeating: "a", count: 64)), "shortCode": .string("ABCD-EFGH")])
            case "meshDeviceAccessResolve":
                return .object(["kind": .string("pending"), "requestId": .string(fields["requestId"] as! String),
                    "registrationId": .string(fields["registrationId"] as! String)])
            default: XCTFail("Unexpected operation " + operation); throw CancellationError()
            }
        }
        let worker = BluefinLibraryLinks(io: io, automaticallyRecover: false)
        try await worker.advance(pairing: snapshot, store: store, context: store.accountContext)
        XCTAssertEqual(worker.reachablePeers, [nas])
        XCTAssertEqual(saved.contacts, [contact])
        XCTAssertEqual(observed, [nas.id])
        XCTAssertEqual(saved.receivers.first?.peer, nas)
        online = false
        let restored = BluefinLibraryLinks(io: io, automaticallyRecover: false)
        try await restored.advance(pairing: snapshot, store: store, context: store.accountContext)
        XCTAssertTrue(restored.reachablePeers.isEmpty)
        XCTAssertEqual(saved.receivers.first?.state, "pending")
        XCTAssertEqual(observed[1], nas.id)
        io.isPeerSaved = { _ in false }; io.isLibraryPeerEligible = { _ in false }
        expectedDirectCount = 0
        let removed = BluefinLibraryLinks(io: io, automaticallyRecover: false)
        try await removed.advance(pairing: .init(seed: snapshot.seed, peers: [], routes: []),
            store: store, context: store.accountContext)
        XCTAssertTrue(saved.contacts?.isEmpty == true)
        XCTAssertEqual(saved.receivers.first?.state, "denied")
    }

    func testSharePreviouslyLinkedPeerOnceAndRespectWithdrawal() throws {
        let scope = try XCTUnwrap(BluefinLibraryIssuerScope(selectedAccount))
        var journal: [BluefinLibraryHandoffIntent] = []
        let grants = BluefinLibraryHandoffs(read: { journal }, write: { journal = $0 }, savedWork: {})
        XCTAssertFalse(try grants.hasGrant(scope, peer: peer))
        XCTAssertThrowsError(try grants.share(scope, with: [peer, peer], automatic: true))
        try grants.share(scope, with: [peer], automatic: false)
        try grants.share(scope, with: [peer], automatic: false)
        XCTAssertEqual(journal.count, 1)
        XCTAssertTrue(try grants.hasGrant(scope, peer: peer))
        try grants.cancel(peer: peer)
        XCTAssertThrowsError(try grants.share(scope, with: [peer], automatic: true))
        XCTAssertFalse(try grants.hasGrant(scope, peer: peer))
        try grants.share(scope, with: [peer], automatic: false)
        XCTAssertTrue(try grants.hasGrant(scope, peer: peer))
    }

    func testQRPreviewRequiresConfirmationAndCannotFollowAnotherLibrary() async throws {
        for image in [false, true] {
            let store = LibraryStore(loadSession: { nil })
            store.session = selectedAccount
            let invitation = MeshInvitePreview(code: "MC1-SYNTHETIC", link: "bluefin://connect/MC1-SYNTHETIC",
                expiresAtUnixMs: 4102444800000, intent: "login", accountLinked: false, singleUse: true,
                service: "bluefin/device-link/2")
            var io = MeshPairingIO()
            io.decodeImage = { _ in invitation }
            var received = 0
            io.receiveDevice = { code, approved in
                XCTAssertTrue(approved.isEmpty)
                XCTAssertEqual(code, invitation.code)
                received += 1
            }
            let model = MeshPairingModel(io: io) { _ in invitation }
            let owner = UUID()
            XCTAssertTrue(model.claimPresentation(owner))
            XCTAssertTrue(model.restore(owner: owner, reconnectTarget: nil, reconnectContext: nil, peerOnly: true))
            let work = image ? model.decodeImage(Data([1]), owner: owner, store: store) :
                model.decode(invitation.link, owner: owner, linkAutomatically: true, store: store)
            try await XCTUnwrap(work).value
            XCTAssertEqual(received, 0)
            if image {
                store.session?.meshSessionId = String(repeating: "2", count: 64)
                try await XCTUnwrap(model.begin(store: store, owner: owner)).value
                XCTAssertEqual(received, 0)
                XCTAssertNotNil(model.problem)
            } else {
                try await XCTUnwrap(model.begin(store: store, owner: owner)).value
                XCTAssertEqual(received, 1)
                XCTAssertTrue(model.deviceLinked)
            }
            model.releasePresentation(owner)
        }
    }

    func testAnotherPersonRejectsEnrollmentAndAllowsSeparateSharing() async throws {
        let store = LibraryStore(loadSession: { nil })
        let originalAccount = selectedAccount
        store.session = originalAccount
        let scope = try XCTUnwrap(BluefinLibraryIssuerScope(store.session))
        let grants = isolatedIO().handoffs
        let request = String(repeating: "1", count: 32)
        let enrollment = MeshInvitePreview(code: "synthetic-device", link: "bluefin://synthetic",
            expiresAtUnixMs: 4102444800000, intent: "device_connect", accountLinked: true,
            singleUse: true, service: "bluefin/connect/1")
        let approval = MeshInvitePreview(code: "synthetic-request", link: "bluefin://synthetic",
            expiresAtUnixMs: 4102444800000, intent: "device_request", accountLinked: false,
            singleUse: false, service: "bluefin/device-approval-request/2",
            recipientFingerprint: String(repeating: "a", count: 64), deviceLabel: "Test device",
            automaticReturn: true, requestHash: String(repeating: "b", count: 64))
        let link = MeshInvitePreview(code: "synthetic-link", link: "bluefin://synthetic",
            expiresAtUnixMs: 4102444800000, intent: "login", accountLinked: false,
            singleUse: true, service: "bluefin/device-link/2")
        var io = MeshPairingIO()
        io.load = { XCTFail("A share cannot resume account enrollment"); return nil }
        io.decodeImage = { _ in approval }
        io.receiveDevice = { code, scopes in
            XCTAssertEqual(code, link.code)
            try grants.begin(request, scopes: scopes)
            try grants.peerSaved(self.peer, requestId: request)
        }
        let model = MeshPairingModel(io: io) { $0 == link.code ? link : enrollment }
        let owner = UUID()
        XCTAssertTrue(model.claimPresentation(owner))
        defer { model.releasePresentation(owner) }
        XCTAssertTrue(model.restore(owner: owner, reconnectTarget: nil, reconnectContext: nil, sharingOnly: true))
        try await XCTUnwrap(model.decode(enrollment.code, owner: owner, store: store)).value
        XCTAssertNil(model.preview)
        XCTAssertNotNil(model.problem)
        try await XCTUnwrap(model.decodeImage(Data([1]), owner: owner, store: store)).value
        XCTAssertNil(model.preview)
        XCTAssertNil(model.approveDevice(store: store, owner: owner))
        XCTAssertNotNil(model.problem)
        try await XCTUnwrap(model.decode(link.code, owner: owner, linkAutomatically: true, store: store)).value
        XCTAssertEqual(model.preview?.code, link.code)
        model.chooseAnotherCode(owner: owner)
        XCTAssertNil(model.begin(store: store, owner: owner))
        try await XCTUnwrap(model.decode(link.code, owner: owner, linkAutomatically: true, store: store)).value
        try await XCTUnwrap(model.begin(store: store, owner: owner)).value
        XCTAssertTrue(model.deviceLinked)
        XCTAssertFalse(try grants.hasGrant(scope, peer: peer))
        XCTAssertFalse(try grants.pending(requestId: request))
        try grants.share(scope, with: [peer], automatic: false)
        XCTAssertTrue(try grants.hasGrant(scope, peer: peer))
        XCTAssertEqual(store.session, originalAccount)
    }

    func testNewPairingPreemptsUnrelatedDiscoveryAndDropsItsLateReply() async throws {
        let store = LibraryStore(loadSession: { nil })
        store.session = selectedAccount
        let sleeping = BluefinDevicePeer(endpointID: Array(repeating: 5, count: 32), certificateSHA256: peer.certificateSHA256)
        let old = BluefinLibraryPairingSnapshot(seed: snapshot.seed, peers: [sleeping], routes: [])
        var io = isolatedIO()
        io.isPeerSaved = { _ in true }; io.isLibraryPeerEligible = { _ in true }
        io.load = { .init() }; io.save = { _ in XCTFail("A late reply cannot enroll another library") }
        let entered = expectation(description: "Waiting on a sleeping peer")
        let finished = expectation(description: "A new pairing releases the approval worker")
        var reply: CheckedContinuation<MeshJSON, Never>?
        io.call = { operation, _, _ in
            switch operation {
            case "meshLibraryLinkRoute": return try self.json(self.route)
            case "meshLibraryLinkListen": return .object([:])
            case "meshLibraryLinkStatus": return .object(["notices": .array([])])
            case "meshLibraryLinkExchange":
                return await withCheckedContinuation { reply = $0; entered.fulfill() }
            default: XCTFail("Unexpected " + operation); throw CancellationError()
            }
        }
        let worker = BluefinLibraryLinks(io: io, automaticallyRecover: false)
        let task = Task {
            defer { finished.fulfill() }
            try await worker.advance(pairing: old, store: store, context: store.accountContext)
        }
        await fulfillment(of: [entered], timeout: 3)
        let request = String(repeating: "a", count: 32)
        try worker.beginPairing(request, scopes: BluefinLibraryIssuerScope.selected(in: store))
        try worker.savedPairingPeer(peer, requestId: request)
        await fulfillment(of: [finished], timeout: 3)
        reply?.resume(returning: .object(["routes": try json([route])]))
        try await task.value
        XCTAssertNil(worker.problem)
        XCTAssertTrue(try worker.waitingForHandoff(request))
    }

    func testNewPeerUsesOnlySelectedNASAndApprovesBeforeAnyReverseDial() async throws {
        let store = LibraryStore(loadSession: { nil })
        let selected = selectedAccount
        store.session = selected
        let request = String(repeating: "a", count: 32)
        let notice = BluefinLibraryNotice(peer: peer, route: route, requestId: String(repeating: "b", count: 64),
            registrationId: String(repeating: "c", count: 64), recipientFingerprint: String(repeating: "d", count: 64))
        let sleeping = BluefinDevicePeer(endpointID: Array(repeating: 5, count: 32), certificateSHA256: peer.certificateSHA256)
        let pairing = BluefinLibraryPairingSnapshot(seed: snapshot.seed, peers: [sleeping, peer], routes: [],
            handoffRequestId: request)
        var saved = BluefinLibraryJournal()
        var io = isolatedIO()
        var peerVisible = true
        io.isPeerSaved = { $0 == sleeping || (peerVisible && $0 == self.peer) }
        io.accounts = { _ in XCTFail("An active pairing must not load unrelated grants"); return [] }
        io.identity = { XCTFail("The NAS recipient supplies its own enrollment key"); throw CancellationError() }
        io.load = { saved }; io.save = { saved = $0 }
        let handoffs = io.handoffs
        var delivered = false
        var attempts: [String] = []
        io.call = { operation, fields, owner in
            switch operation {
            case "meshLibraryLinkRoute":
                XCTAssertEqual(owner, selected)
                return try self.json(self.route)
            case "meshLibraryLinkListen":
                XCTAssertNil(owner)
                XCTAssertEqual(try MeshJSON.from(fields["offers"]!),
                    try self.json(peerVisible ? [BluefinLibraryOffer(peer: self.peer, routes: [self.route])] : []))
                return .object(["listening": .bool(true)])
            case "meshLibraryLinkStatus":
                return .object(["notices": try self.json(delivered ? [notice] : [])])
            case "meshRequestIdCreate":
                XCTAssertTrue(attempts.isEmpty)
                return .object(["requestId": .string(String(repeating: "e", count: 64))])
            case "meshDeviceAccessApprove":
                XCTAssertEqual(owner, selected)
                XCTAssertEqual(fields["recipientFingerprint"] as? String, notice.recipientFingerprint)
                XCTAssertEqual(fields["registrationId"] as? String, notice.registrationId)
                let id = try XCTUnwrap(fields["requestId"] as? String)
                XCTAssertEqual(saved.approvals.first?.requestId, id)
                attempts.append(id)
                return try MeshJSON.from(["state":"approved", "registrationId": notice.registrationId,
                    "recipientFingerprint": attempts.count == 1 ? String(repeating: "f", count: 64) : notice.recipientFingerprint])
            case "meshLibraryLinkAcknowledge":
                XCTAssertNil(owner)
                XCTAssertTrue(saved.approvals.first?.approved == true)
                XCTAssertFalse(try handoffs.pending(requestId: request))
                return .object(["acknowledged": .bool(true)])
            default: XCTFail("Unexpected issuer call " + operation); throw CancellationError()
            }
        }
        let worker = BluefinLibraryLinks(io: io, automaticallyRecover: false)
        try worker.beginPairing(request, scopes: BluefinLibraryIssuerScope.selected(in: store))
        try worker.savedPairingPeer(peer, requestId: request)
        try await worker.advance(pairing: pairing, store: store, context: store.accountContext)
        XCTAssertTrue(try worker.waitingForHandoff(request))
        delivered = true
        do {
            try await worker.advance(pairing: pairing, store: store, context: store.accountContext)
            XCTFail("A receipt for a different recipient cannot complete the link")
        } catch {}
        XCTAssertTrue(try worker.waitingForHandoff(request))
        delivered = false
        let resumed = BluefinLibraryLinks(io: io, automaticallyRecover: false)
        peerVisible = false
        try await resumed.advance(pairing: pairing, store: store, context: store.accountContext)
        XCTAssertEqual(attempts.count, 1)
        XCTAssertNotEqual(saved.approvals.first?.superseded, true)
        peerVisible = true
        try await resumed.advance(pairing: pairing, store: store, context: store.accountContext)
        XCTAssertEqual(attempts.count, 2)
        XCTAssertEqual(attempts.first, attempts.last)
        XCTAssertEqual(saved.approvals.first?.acknowledged, true)
        XCTAssertFalse(try resumed.waitingForHandoff(request))
        XCTAssertFalse(resumed.hasPendingWork)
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
        io.accept = { _, session, _ in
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

    func testChangingSelectedAccountUsesOnlyPreviouslyCapturedOriginalConsent() async throws {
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
        try io.handoffs.begin(String(repeating: "d", count: 32), issuer: issuer)
        try io.handoffs.peerSaved(peer, requestId: String(repeating: "d", count: 32))
        io.load = { saved }; io.save = { saved = $0 }
        io.call = { operation, fields, captured in
            switch operation {
            case "meshLibraryLinkRoute": return try self.json(self.route)
            case "meshLibraryLinkListen": return .object(["listening": .bool(true)])
            case "meshLibraryLinkStatus": return .object(["notices": try self.json([notice])])
            case "meshRequestIdCreate":
                store.session?.userId = "different-account"
                return .object(["requestId": .string(String(repeating: "c", count: 64))])
            case "meshDeviceAccessApprove":
                approvals += 1
                XCTAssertEqual(captured?.meshSessionId, "issuer-session")
                XCTAssertEqual(captured?.userId, "account")
                XCTAssertEqual(store.session?.userId, "different-account")
                return try MeshJSON.from(["state": "approved", "registrationId": fields["registrationId"]!,
                    "recipientFingerprint": fields["recipientFingerprint"]!])
            case "meshLibraryLinkAcknowledge": return .object(["acknowledged": .bool(true)])
            case "meshLibraryLinkExchange":
                XCTAssertNil(captured, "Peer discovery must not borrow the newly selected account")
                XCTAssertEqual(try self.json(self.peer), try MeshJSON.from(fields["peer"]!))
                return .object(["routes": .array([])])
            default: XCTFail("Unexpected operation " + operation); throw CancellationError()
            }
        }
        try await BluefinLibraryLinks(io: io).advance(pairing: snapshot, store: store, context: store.accountContext)
        XCTAssertEqual(approvals, 1)
        XCTAssertEqual(saved.approvals.count, 1)
        XCTAssertTrue(try XCTUnwrap(saved.approvals.first).approved)
        XCTAssertEqual(saved.approvals.first?.issuerSessionId, "issuer-session")
    }
    func testDecimalLocatorIsPublicAndPreservesLeadingZeroes() {
        for number in 0...999 {
            let code = String(format: "%03d", number)
            var typed = ""
            for digit in code { typed = BluefinShortCode.entry(typed + String(digit), previous: typed) }
            XCTAssertEqual(typed, code)
            XCTAssertEqual(BluefinShortCode.entry(" " + code + " ", pasted: true), code)
            XCTAssertEqual(BluefinShortCode.locator(code), code)
            XCTAssertEqual(BluefinNearbyCode.locator(Data(code.utf8)), code)
            XCTAssertNil(BluefinShortCode.normalized(code))
            XCTAssertNil(BluefinShortCode.peer(code))
        }
        for bad in ["12", "1234", "1-23", "1 23", "01!", "O12", "１２３", "١٢٣"] {
            XCTAssertNil(BluefinShortCode.locator(bad))
            XCTAssertNil(BluefinNearbyCode.locator(Data(bad.utf8)))
            XCTAssertEqual(BluefinShortCode.entry(bad, pasted: true), "")
        }
        XCTAssertNil(BluefinShortCode.publicLocator("ABCD-0123"))
        XCTAssertEqual(BluefinShortCode.locator("ABCD-0123"), "ABCD0123")
        XCTAssertEqual(BluefinShortCode.normalized("ABCD-0123"), "ABCD0123")
        let local = "bluefin://connect/MC1-SYNTHETIC"
        XCTAssertEqual(BluefinQrCode.copyInvitation(local, code: "007"),
                       "https://bluefin.mov/#bluefin-connect=MC1-SYNTHETIC")
        for link in [local, "MC1-SYNTHETIC", "mesh-connect://invite/MC1-SYNTHETIC"] {
            XCTAssertNil(BluefinShortCode.publicLocator(link))
            XCTAssertEqual(BluefinShortCode.entry(link, pasted: true), link)
        }
        XCTAssertEqual(BluefinShortCode.entry("MC1-" + String(repeating: "0", count: 8192), pasted: true), "")
    }

    func testConnectEntryFormatsSixSymbolsWithoutChangingPrivateLinks() {
        var typed = ""
        for character in "aB1--!c2D" {
            typed = BluefinShortCode.entry(typed + String(character), previous: typed)
        }
        XCTAssertEqual(typed, "AB1-C2D")
        // A seventh symbol is an incomplete longer code, never a six-symbol lookup.
        let partial = BluefinShortCode.entry(typed + "9", previous: typed)
        XCTAssertNil(BluefinShortCode.locator(partial))
        XCTAssertEqual(BluefinShortCode.entry(partial + "0", previous: partial), "AB1C-2D90")
        var manual = ""
        let privateKey = "0123456789ABCDEFGHJKMNPQRS"
        for digit in privateKey {
            manual = BluefinShortCode.entry(manual + String(digit), previous: manual)
        }
        XCTAssertEqual(BluefinShortCode.peer(manual), privateKey)
        XCTAssertNil(BluefinShortCode.locator(manual))
        XCTAssertEqual(BluefinShortCode.entry("ab1c2d", pasted: true), typed)
        XCTAssertEqual(BluefinShortCode.entry(" ab1-c2d ", pasted: true), typed)
        XCTAssertEqual(BluefinShortCode.entry("ABC-1234", pasted: true), "")
        XCTAssertEqual(BluefinShortCode.entry("12!3-456", pasted: true), "")
        XCTAssertEqual(BluefinShortCode.entry("001-", previous: "001"), "001")
        XCTAssertEqual(BluefinShortCode.entry("001-002", pasted: true), "001-002")
        XCTAssertNil(BluefinShortCode.normalized("001-002"))
        let url = "https://bluefin.mov/#bluefin-connect=MC1-SYNTHETIC"
        XCTAssertEqual(BluefinShortCode.entry(url, pasted: true), url)
        XCTAssertEqual(BluefinShortCode.entry(url, previous: url + "LONGER"), url)
        let local = "bluefin://connect/MC1-TEST"
        let copy = BluefinQrCode.copyInvitation(local, code: "AB1-C2D")
        XCTAssertEqual(copy, "https://bluefin.mov/#bluefin-connect=MC1-TEST")
        XCTAssertEqual(BluefinShortCode.entry(copy ?? "", pasted: true), copy)
        XCTAssertNil(BluefinQrCode.copyInvitation(local, code: "AB12-CD34"))
        XCTAssertEqual(BluefinQrCode.copyInvitation(local, code: nil, compact: true), copy)
        XCTAssertNil(BluefinQrCode.copyInvitation(local, code: nil))
        XCTAssertNil(BluefinQrCode.copyInvitation("bluefin://connect/BR1-TEST", code: nil, compact: true))
        XCTAssertNil(BluefinQrCode.copyInvitation("bluefin://connect/BR1-TEST", code: "123-456"))
    }

    func testNearbyAcceptsOnlyCanonicalPublicLocators() {
        XCTAssertEqual(BluefinNearbyCode.locator(Data("ABC123".utf8)), "ABC123")
        XCTAssertEqual(BluefinNearbyCode.locator(Data("ABCD0123".utf8)), "ABCD0123")
        for input in ["", "abcd0123", "ABCD-0123", "ABCDEFGI", "ABCDEFGHJKMNPQRSTVWXYZ0123"] {
            XCTAssertNil(BluefinNearbyCode.locator(Data(input.utf8)))
        }
    }

    func testShortPeerCodeUsesTheDeviceClaimWithoutDirectoryApproval() async throws {
        let store = LibraryStore(loadSession: { nil })
        var io = MeshPairingIO()
        io.approveShortCode = { _, _ in XCTFail("Device locator sent to a library") }
        io.findShortCode = { code in
            XCTAssertEqual(code, "ABC013")
            return MeshInvitePreview(code: "MC1-SYNTHETIC", link: "bluefin://connect/MC1-SYNTHETIC",
                expiresAtUnixMs: 4102444800000, intent: "login", accountLinked: false, singleUse: true,
                service: "bluefin/device-link/2")
        }
        var received = 0
        io.receiveDevice = { value, scopes in
            XCTAssertEqual(value, "MC1-SYNTHETIC")
            XCTAssertTrue(scopes.isEmpty)
            received += 1
        }
        let model = MeshPairingModel(io: io) { _ in throw CancellationError() }
        let owner = UUID()
        XCTAssertTrue(model.claimPresentation(owner))
        XCTAssertTrue(model.restore(owner: owner, reconnectTarget: nil, reconnectContext: nil, peerOnly: true))
        let task = model.decode("abc-ol3", owner: owner, linkAutomatically: true, store: store)
        try await XCTUnwrap(task).value
        XCTAssertEqual(received, 1)
        model.releasePresentation(owner)
    }

    func testNumericLocatorRequiresReviewAndUsesOnlyTheReturnedInvitation() async throws {
        for signedIn in [false, true] {
            let store = LibraryStore(loadSession: { nil })
            if signedIn { store.session = selectedAccount }
            var io = MeshPairingIO()
            var calls: [String] = []
            io.approveShortCode = { _, _ in XCTFail("A public locator cannot approve a library") }
            io.resolveManualCode = { _ in
                XCTFail("A public locator is not a private manual key")
                throw CancellationError()
            }
            io.findShortCode = { code in
                calls.append(code)
                return MeshInvitePreview(code: "MC1-SYNTHETIC", link: "bluefin://connect/MC1-SYNTHETIC",
                    expiresAtUnixMs: 4102444800000, intent: "login", accountLinked: false, singleUse: true,
                    service: "bluefin/device-link/2")
            }
            io.receiveDevice = { code, consent in
                calls.append(code)
                XCTAssertTrue(consent.isEmpty)
            }
            let model = MeshPairingModel(io: io) { _ in
                XCTFail("Never decode the locator as an invitation")
                throw CancellationError()
            }
            let owner = UUID()
            XCTAssertTrue(model.claimPresentation(owner))
            XCTAssertTrue(model.restore(owner: owner, reconnectTarget: nil, reconnectContext: nil, peerOnly: true))
            try await XCTUnwrap(model.decode("007", owner: owner, linkAutomatically: true, store: store)).value
            if signedIn {
                XCTAssertEqual(calls, ["007"])
                XCTAssertEqual(model.preview?.code, "MC1-SYNTHETIC")
                try await XCTUnwrap(model.begin(store: store, owner: owner)).value
            }
            XCTAssertEqual(calls, ["007", "MC1-SYNTHETIC"])
            XCTAssertTrue(model.deviceLinked)
            model.releasePresentation(owner)
        }
    }

    func testNumericLocatorCannotFallBackToManualOrLibraryAfterDenial() async throws {
        let store = LibraryStore(loadSession: { nil })
        var io = MeshPairingIO()
        var lookups = 0
        io.findShortCode = { _ in
            lookups += 1
            throw BluefinError.message("Comparison declined")
        }
        io.approveShortCode = { _, _ in XCTFail("Unexpected library request") }
        io.receiveDevice = { _, _ in XCTFail("No invitation was approved") }
        io.resolveManualCode = { _ in
            XCTFail("Unexpected private lookup")
            throw CancellationError()
        }
        let model = MeshPairingModel(io: io) { _ in
            XCTFail("Unexpected capsule lookup")
            throw CancellationError()
        }
        let owner = UUID()
        XCTAssertTrue(model.claimPresentation(owner))
        try await XCTUnwrap(model.decode("000", owner: owner, shortCodePurpose: .libraryApproval, store: store)).value
        XCTAssertEqual(lookups, 0)
        try await XCTUnwrap(model.decode("000", owner: owner, linkAutomatically: true, store: store)).value
        XCTAssertEqual(lookups, 1)
        XCTAssertNil(model.preview)
        XCTAssertFalse(model.deviceLinked)
        model.releasePresentation(owner)
    }

    func testManualPeerCodeUsesFullInvitationWithoutLibraryConsent() async throws {
        let invitation = MeshInvitePreview(code: "MC1-SYNTHETIC", link: "bluefin://connect/MC1-SYNTHETIC",
            expiresAtUnixMs: 4102444800000, intent: "login", accountLinked: false, singleUse: true,
            service: "bluefin/device-link/2")
        for signedIn in [false, true] {
            let store = LibraryStore(loadSession: { nil })
            if signedIn { store.session = selectedAccount }
            var io = MeshPairingIO()
            var received = 0
            io.approveShortCode = { _, _ in XCTFail("Peer codes must bypass the directory") }
            io.resolveManualCode = { code in
                XCTAssertEqual(code, "0123456789ABCDEFGHJKMNPQRS")
                return invitation
            }
            io.receiveDevice = { code, consent in
                XCTAssertEqual(code, signedIn ? invitation.code : "0123456789ABCDEFGHJKMNPQRS")
                XCTAssertTrue(consent.isEmpty)
                received += 1
            }
            let model = MeshPairingModel(io: io) { _ in
                XCTFail("The manual code itself is not a capsule")
                throw CancellationError()
            }
            let owner = UUID()
            XCTAssertTrue(model.claimPresentation(owner))
            XCTAssertTrue(model.restore(owner: owner, reconnectTarget: nil, reconnectContext: nil, peerOnly: true))
            let work = model.decode(" ol234 56789-abcde-fghjk-mnpqrs ", owner: owner, linkAutomatically: true, store: store)
            try await XCTUnwrap(work).value
            if signedIn {
                XCTAssertEqual(received, 0)
                XCTAssertEqual(model.preview?.code, invitation.code)
                try await XCTUnwrap(model.begin(store: store, owner: owner)).value
            }
            XCTAssertEqual(received, 1)
            XCTAssertTrue(model.deviceLinked)
            model.releasePresentation(owner)
        }
        XCTAssertNil(BluefinShortCode.peer("ABCD-EFGH"))
        XCTAssertNil(BluefinShortCode.peer(invitation.link))
        XCTAssertNil(BluefinShortCode.peer(String(repeating: "U", count: 26)))
    }

    func testQueuedPrivateCodeRestoresWithoutGrantingAccessAndKeepsItsOperation() throws {
        let now = Date(timeIntervalSince1970: 100)
        let claim = BluefinDeviceClaim(requestId: "operation", code: "0123456789ABCDEFGHJKMNPQRS",
            phase: .preparing, lookupDeadline: now.addingTimeInterval(120))
        var saved = try JSONDecoder().decode(BluefinDeviceClaim.self, from: JSONEncoder().encode(claim))
        let invite = MeshInvitePreview(code: "MC1-SYNTHETIC", link: "", expiresAtUnixMs: 500_000,
            intent: "login", accountLinked: false, singleUse: true, service: "bluefin/device-link/2")
        XCTAssertTrue(saved.canCancel)
        XCTAssertNil(saved.provisionalLibraryPeer)
        XCTAssertThrowsError(try saved.resolve(invite, now: now.addingTimeInterval(121)))
        try saved.resolve(invite, now: now)
        XCTAssertNil(saved.lookupDeadline)
        XCTAssertEqual(saved.requestId, claim.requestId)
        XCTAssertEqual(saved.code, invite.code)
        XCTAssertFalse(saved.isComplete)
        XCTAssertThrowsError(try saved.resolve(invite, now: now))
    }

    func testManualLookupCannotSkipReviewWhenSelectionChangesDuringResolution() async throws {
        let store = LibraryStore(loadSession: { nil })
        store.session = selectedAccount
        var io = MeshPairingIO()
        io.resolveManualCode = { _ in
            store.session = nil
            return MeshInvitePreview(code: "MC1-SYNTHETIC", link: "bluefin://connect/MC1-SYNTHETIC",
                expiresAtUnixMs: 4102444800000, intent: "login", accountLinked: false, singleUse: true,
                service: "bluefin/device-link/2")
        }
        io.receiveDevice = { _, _ in XCTFail("A changed library must not result in an automatic claim") }
        let model = MeshPairingModel(io: io) { _ in throw CancellationError() }
        let owner = UUID()
        XCTAssertTrue(model.claimPresentation(owner))
        let work = model.decode("01234-56789-ABCDE-FGHJK-MNPQRS", owner: owner, linkAutomatically: true, store: store)
        try await XCTUnwrap(work).value
        XCTAssertNotNil(model.problem)
        XCTAssertNil(model.preview)
        XCTAssertFalse(model.deviceLinked)
        model.releasePresentation(owner)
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
        try await XCTUnwrap(model.decode(" abcd-oefl ", owner: owner, shortCodePurpose: .libraryApproval, store: store)).value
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
                return try MeshJSON.from(["state": "approved", "registrationId": fields["registrationId"]!,
                    "recipientFingerprint": fields["recipientFingerprint"]!])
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

    func testExplicitLibraryApprovalNeverConsultsDeviceDirectory() async throws {
        let store = LibraryStore(loadSession: { nil })
        store.session = selectedAccount
        var saved = BluefinLibraryJournal()
        var io = isolatedIO()
        io.load = { saved }
        io.save = { saved = $0 }
        io.directory = { XCTFail("A library code is private to its selected issuer"); return self.route.serverAddress }
        io.call = { operation, _, _ in
            XCTAssertEqual(operation, "meshRequestIdCreate")
            return .object(["requestId": .string(String(repeating: "c", count: 64))])
        }
        let links = BluefinLibraryLinks(io: io, automaticallyRecover: false)
        try await links.approveShortCode("ABCD-EFGH", store: store)
        XCTAssertEqual(saved.manual?.first?.shortCode, "ABCDEFGH")
        XCTAssertEqual(saved.manual?.first?.issuerSessionId, store.session?.meshSessionId)
        XCTAssertTrue((saved.lookups ?? []).isEmpty)
    }

    func testDirectoryMissNeverApprovesLibraryOnSignedInDevice() async throws {
        let store = LibraryStore(loadSession: { nil })
        store.session = selectedAccount
        var saved = BluefinLibraryJournal()
        var io = isolatedIO()
        io.load = { saved }
        io.save = { saved = $0 }
        io.directory = { self.route.serverAddress }
        io.call = { operation, _, _ in
            switch operation {
            case "meshRequestIdCreate": return .object(["requestId": .string(String(repeating: "c", count: 64))])
            case "meshConnectOfferResolve": return .object(["kind": .string("not_found")])
            default: XCTFail("A device code cannot approve a library"); throw CancellationError()
            }
        }
        let links = BluefinLibraryLinks(io: io, automaticallyRecover: false)
        try await links.linkDirectoryCode("ABCD-EFGH", store: store)
        XCTAssertEqual(saved.lookups?.first?.issuerScopes, [])
        try await links.advanceManualOnly(store: store, context: store.accountContext)
        XCTAssertEqual(saved.lookups?.first?.state, "not_found")
        XCTAssertTrue((saved.manual ?? []).isEmpty)
    }

    func testUnfinishedCombinedCodeRequiresFreshConsentAndKeepsSavedPeers() async throws {
        let store = LibraryStore(loadSession: { nil })
        store.session = selectedAccount
        let scopes = try BluefinLibraryIssuerScope.selected(in: store)
        for state in ["pending", "resolved", "saved"] {
            var lookup = BluefinConnectLookup(shortCode: "ABCDEFGH", requestId: String(repeating: "c", count: 64),
                deviceId: identity.deviceId, serverAddress: route.serverAddress,
                issuerSessionId: selectedAccount.meshSessionId, issuerScopes: scopes)
            if state != "pending" {
                lookup.state = "resolved"
                lookup.peer = peer
                lookup.code = "synthetic-link"
            }
            var saved = BluefinLibraryJournal(lookups: [lookup])
            var io = isolatedIO()
            io.load = { saved }
            io.save = { saved = $0 }
            io.isPeerSaved = { $0 == self.peer && state == "saved" }
            io.receivePeer = { _, _, _ in XCTFail("Old library consent cannot start a claim"); return false }
            io.call = { _, _, _ in XCTFail("Do not transmit an ambiguous code"); throw CancellationError() }
            let links = BluefinLibraryLinks(io: io, automaticallyRecover: false)
            try await links.advanceManualOnly(store: store, context: store.accountContext)
            XCTAssertEqual(saved.lookups?.first?.state, state == "saved" ? "connected" : "not_found")
            XCTAssertTrue((saved.manual ?? []).isEmpty)
        }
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
        try await first.linkDirectoryCode("ABCD-EFGH", store: store)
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
        io.receivePeer = { _, _, _ in XCTFail("The confirmed peer is already durable"); return false }
        io.call = { operation, _, _ in XCTFail("A saved receipt needs no new resolve or claim: " + operation); throw CancellationError() }
        try await BluefinLibraryLinks(io: io, automaticallyRecover: false)
            .advanceManualOnly(store: store, context: store.accountContext)
        XCTAssertEqual(saved.lookups?.first?.state, "connected")
    }


    func testExpiredPendingRequestRenewsItsDurableIDsWithoutAnotherPairing() async throws {
        var saved = BluefinLibraryJournal(receivers: [receiver(registered: true)])
        let store = LibraryStore(loadSession: { nil })
        var io = isolatedIO()
        io.load = { saved }; io.save = { saved = $0 }
        var requests = [String(repeating: "d", count: 64), String(repeating: "e", count: 64)]
        io.call = { operation, fields, _ in
            switch operation {
            case "meshLibraryLinkListen": return .object(["listening": .bool(true)])
            case "meshLibraryLinkStatus": return .object(["notices": .array([])])
            case "meshDeviceAccessResolve":
                return try MeshJSON.from(["kind": "expired", "requestId": fields["requestId"]!,
                    "registrationId": fields["registrationId"]!])
            case "meshRequestIdCreate": return .object(["requestId": .string(requests.removeFirst())])
            case "meshLibraryLinkExchange": return .object(["routes": .array([]), "acknowledged": .array([])])
            default: XCTFail("Unexpected " + operation); throw CancellationError()
            }
        }
        try await BluefinLibraryLinks(io: io, automaticallyRecover: false).advance(pairing: snapshot, store: store, context: store.accountContext)
        XCTAssertEqual(saved.receivers.first?.state, "registering")
        XCTAssertEqual(saved.receivers.first?.requestId, String(repeating: "d", count: 64))
        XCTAssertEqual(saved.receivers.first?.revokeRequestId, String(repeating: "e", count: 64))
        XCTAssertNil(saved.receivers.first?.registrationId)
        XCTAssertEqual(saved.receivers.first?.peer, peer)
    }

    func testExistingPeerCannotBorrowTheCurrentAccountWithoutPairingConsent() async throws {
        var saved = BluefinLibraryJournal()
        let store = LibraryStore(loadSession: { nil })
        var issuer = AccountSession(server: "https://library.example", token: "", userId: "account",
            username: "Account", deviceId: "issuer", allowHttp: false)
        issuer.meshSessionId = "unrelated-session"; store.session = issuer
        let notice = BluefinLibraryNotice(peer: peer, route: route, requestId: String(repeating: "8", count: 64),
            registrationId: String(repeating: "a", count: 64), recipientFingerprint: String(repeating: "b", count: 64))
        var io = isolatedIO()
        io.load = { saved }; io.save = { saved = $0 }
        io.call = { operation, fields, _ in
            switch operation {
            case "meshLibraryLinkRoute": return try self.json(self.route)
            case "meshLibraryLinkListen":
                XCTAssertEqual((fields["offers"] as? [Any])?.count, 0)
                return .object(["listening": .bool(true)])
            case "meshLibraryLinkStatus": return .object(["notices": try self.json([notice])])
            case "meshLibraryLinkExchange": return .object(["routes": .array([]), "acknowledged": .array([])])
            default: XCTFail("A peer without saved consent cannot approve: " + operation); throw CancellationError()
            }
        }
        try await BluefinLibraryLinks(io: io, automaticallyRecover: false).advance(pairing: snapshot, store: store, context: store.accountContext)
        XCTAssertTrue(saved.approvals.isEmpty)
    }

    func testDeniedGrantRemainsTerminalAndNeverRegistersAgain() async throws {
        var item = receiver(registered: true); item.state = "denied"
        var saved = BluefinLibraryJournal(receivers: [item])
        let store = LibraryStore(loadSession: { nil })
        var io = isolatedIO()
        io.load = { saved }; io.save = { saved = $0 }
        io.call = { operation, _, _ in
            switch operation {
            case "meshLibraryLinkListen": return .object(["listening": .bool(true)])
            case "meshLibraryLinkStatus": return .object(["notices": .array([])])
            case "meshLibraryLinkExchange": return .object(["routes": .array([]), "acknowledged": .array([])])
            default: XCTFail("Denied access cannot renew: " + operation); throw CancellationError()
            }
        }
        try await BluefinLibraryLinks(io: io, automaticallyRecover: false).advance(pairing: snapshot, store: store, context: store.accountContext)
        XCTAssertEqual(saved.receivers.first?.state, "denied")
        XCTAssertEqual(saved.receivers.first?.requestId, item.requestId)
    }

    func testLocalCodePresentationUsesSeparateAdmissionFromNetworkLookup() async throws {
        for operation in ["meshIdentityCreate", "meshDeviceLinkIssue", "meshDeviceLinkPersisted",
                          "meshDeviceLinkStatus", "bluefinQr", "meshDeviceLinkResolveManual"] {
            let admission = try await RustBridge.acquireAdmission(for: operation)
            await admission.release()
            switch (operation, admission) {
            case ("meshDeviceLinkResolveManual", .ordinary): break
            case ("meshDeviceLinkResolveManual", _): XCTFail("Peer lookup needs network admission")
            case (_, .invitation): break
            default: XCTFail("Local invitation work must not queue behind network calls")
            }
        }
    }

    func testIssuedPeerCodeSkipsDirectoryPublication() async throws {
        let store = LibraryStore(loadSession: { nil })
        let invite = MeshIssuedInvite(code: "MC1-SYNTHETIC", link: "bluefin://connect/MC1-SYNTHETIC",
            expiresAtUnixMs: 4102444800000, intent: "deviceLink", singleUse: true,
            handle: String(repeating: "2", count: 64), manualCode: "01234-56789-ABCDE-FGHJK-MNPQRS")
        let pairing = BluefinLibraryPairingSnapshot(seed: snapshot.seed, peers: [], routes: [], invitation: invite)
        var io = isolatedIO()
        io.load = { .init() }
        io.save = { _ in XCTFail("A native peer code needs no directory journal") }
        io.directory = { XCTFail("A native peer code needs no directory configuration"); return nil }
        io.call = { operation, _, _ in
            switch operation {
            case "meshLibraryLinkListen": return .object(["listening": .bool(true)])
            case "meshLibraryLinkStatus": return .object(["notices": .array([])])
            default: XCTFail("Unexpected operation " + operation); throw CancellationError()
            }
        }
        let links = BluefinLibraryLinks(io: io, automaticallyRecover: false)
        try await links.advance(pairing: pairing, store: store, context: store.accountContext)
        XCTAssertNil(links.pairingCode)
    }

    func testFreshPublisherReplaysItsOwnKeyWithoutBorrowingAnAccount() async throws {
        var saved = BluefinLibraryJournal()
        let store = LibraryStore(loadSession: { nil })
        let directory = MeshJSON.object(["service": .string("bluefin/connect/1"),
            "endpoint_id": .array(Array(repeating: .integer(24), count: 32)),
            "server_certificate_sha256": .array(Array(repeating: .integer(25), count: 32))])
        let invite = MeshIssuedInvite(code: "MC1-SYNTHETIC-PUBLISH", link: "bluefin://connect/MC1-SYNTHETIC-PUBLISH",
            expiresAtUnixMs: 9_999_999, intent: "deviceLink", singleUse: true, handle: String(repeating: "2", count: 64))
        let pairing = BluefinLibraryPairingSnapshot(seed: String(repeating: "7", count: 64), peers: [], routes: [], invitation: invite)
        var io = isolatedIO()
        io.load = { saved }; io.save = { saved = $0 }; io.directory = { directory }
        var publications: [MeshJSON] = []
        io.call = { operation, fields, owner in
            switch operation {
            case "meshRequestIdCreate": return .object(["requestId": .string(String(repeating: "d", count: 64))])
            case "meshConnectOfferPublish":
                XCTAssertNil(owner)
                XCTAssertEqual(saved.offers?.first?.publisherSeed, fields["deviceSeed"] as? String)
                XCTAssertEqual(saved.offers?.first?.requestId, fields["requestId"] as? String)
                XCTAssertEqual(fields["invitation"] as? String, invite.code)
                publications.append(try MeshJSON.from(fields))
                if publications.count == 1 { throw BluefinError.message("Publication reply lost") }
                return .object(["requestId": .string(String(repeating: "d", count: 64)),
                    "shortCode": .string("ABCD-EFGH"), "offerId": .string(String(repeating: "e", count: 64))])
            case "meshLibraryLinkListen": return .object(["listening": .bool(true)])
            case "meshLibraryLinkStatus": return .object(["notices": .array([])])
            default: XCTFail("Fresh publication cannot borrow an account: " + operation); throw CancellationError()
            }
        }
        do {
            try await BluefinLibraryLinks(io: io, automaticallyRecover: false).advance(pairing: pairing, store: store, context: store.accountContext)
            XCTFail("Lost publication reply must retain saved work")
        } catch {}
        let recovered = BluefinLibraryLinks(io: io, automaticallyRecover: false)
        try await recovered.advance(pairing: pairing, store: store, context: store.accountContext)
        XCTAssertEqual(publications.count, 2)
        XCTAssertEqual(publications.first, publications.last)
        XCTAssertEqual(recovered.pairingCode, "ABCD-EFGH")
        XCTAssertTrue(saved.approvals.isEmpty)
    }
    func testExistingLibraryIsVerifiedAndPersistedBeforeAvailabilityReceipt() async throws {
        let store = LibraryStore(loadSession: { nil })
        var owner = AccountSession(server: "https://library.example", token: "", userId: "account",
            username: "Account", deviceId: "issuer", allowHttp: false)
        owner.meshSessionId = "issuer-session"; store.session = owner
        var saved = BluefinLibraryJournal(); var verifies = 0; var sent = 0
        var io = isolatedIO(); io.load = { saved }; io.save = { saved = $0 }
        io.call = { operation, fields, captured in
            switch operation {
            case "meshLibraryLinkRoute": return try self.json(self.route)
            case "meshLibraryLinkListen": return .object([:])
            case "meshLibraryLinkStatus": return .object(["notices": .array([])])
            case "libraries":
                XCTAssertEqual(captured, owner); verifies += 1
                return .object(["Items": .array([])])
            case "meshLibraryLinkExchange":
                if !(fields["availableRoutes"] as? [String] ?? []).isEmpty {
                    XCTAssertEqual(saved.available?.first?.ownerSessionId, owner.meshSessionId)
                    XCTAssertEqual(verifies, 1); sent += 1
                    if sent == 1 { throw BluefinError.message("Lost availability reply") }
                }
                return .object(["routes": try self.json([self.route])])
            default: XCTFail("Unexpected " + operation); throw CancellationError()
            }
        }
        for _ in 0..<3 {
            try await BluefinLibraryLinks(io: io, automaticallyRecover: false)
                .advance(pairing: snapshot, store: store, context: store.accountContext)
        }
        XCTAssertEqual(verifies, 1); XCTAssertEqual(sent, 2)
        XCTAssertEqual(saved.available?.first?.sent, true)
        XCTAssertTrue(saved.receivers.isEmpty)
    }

    func testAvailabilityCompletesOnlyOriginalIntentBeforeAcknowledgement() async throws {
        let store = LibraryStore(loadSession: { nil })
        var owner = AccountSession(server: "https://library.example", token: "", userId: "account",
            username: "Account", deviceId: "issuer", allowHttp: false)
        owner.meshSessionId = "issuer-session"; store.session = owner
        var saved = BluefinLibraryJournal(); var acknowledged = false
        var io = isolatedIO(); io.load = { saved }; io.save = { saved = $0 }
        let handoffs = io.handoffs
        let request = String(repeating: "d", count: 32)
        try handoffs.begin(request, issuer: owner); try handoffs.peerSaved(peer, requestId: request)
        let notice = BluefinLibraryAvailableNotice(peer: peer, route: route, recipientFingerprint: String(repeating: "b", count: 64))
        io.call = { operation, _, _ in
            switch operation {
            case "meshLibraryLinkRoute": return try self.json(self.route)
            case "meshLibraryLinkListen": return .object([:])
            case "meshLibraryLinkStatus": return .object(["notices": .array([]), "available": try self.json([notice])])
            case "meshLibraryLinkAcknowledgeAvailability":
                XCTAssertFalse(try handoffs.pending(requestId: request)); acknowledged = true
                let registration = BluefinLibraryNotice(peer: self.peer, route: self.route,
                    requestId: String(repeating: "8", count: 64), registrationId: String(repeating: "a", count: 64),
                    recipientFingerprint: notice.recipientFingerprint)
                XCTAssertFalse(try handoffs.authorize(registration, issuer: owner))
                return .object([:])
            case "meshLibraryLinkExchange": return .object(["routes": .array([])])
            default: XCTFail("Unexpected " + operation); throw CancellationError()
            }
        }
        try await BluefinLibraryLinks(io: io, automaticallyRecover: false)
            .advance(pairing: snapshot, store: store, context: store.accountContext)
        XCTAssertTrue(acknowledged)
    }

    func testAdditionalLibraryAdoptionPreservesPrimaryAndOriginalScope() async throws {
        let store = LibraryStore(loadSession: { nil })
        var primary = AccountSession(server: "https://primary.example", token: "", userId: "primary",
            username: "Primary", deviceId: "device", allowHttp: false)
        primary.meshSessionId = "primary-session"; store.session = primary
        let primaryRoute = BluefinLibraryRoute(routeId: String(repeating: "2", count: 64),
            serverAddress: route.serverAddress, userId: "primary", label: "Primary")
        var item = receiver(registered: true); item.ownerSessionId = primary.meshSessionId
        var saved = BluefinLibraryJournal(receivers: [item]); var adopted = false
        var io = isolatedIO(); io.load = { saved }; io.save = { saved = $0 }
        let prepared = MeshSavedSession(serverAddress: route.serverAddress, sessionId: "secondary",
            deviceSeed: identity.deviceSeed, apiOrigin: "https://library.example", deviceId: identity.deviceId, userId: route.userId)
        io.accept = { captured, session, route in
            XCTAssertEqual(captured.session, primary); XCTAssertEqual(session.sessionId, prepared.sessionId)
            XCTAssertEqual(saved.receivers.first?.ownerSessionId, primary.meshSessionId)
            XCTAssertEqual(route, self.route); adopted = true
        }
        io.call = { operation, fields, _ in
            switch operation {
            case "meshLibraryLinkRoute": return try self.json(primaryRoute)
            case "meshLibraryLinkListen": return .object([:])
            case "meshLibraryLinkStatus": return .object(["notices": .array([])])
            case "meshDeviceAccessResolve": return try MeshJSON.from(["kind": "approved", "requestId": fields["requestId"]!,
                "registrationId": fields["registrationId"]!, "session": [:]])
            case "meshDeviceAccessSessionPrepare": return try self.json(prepared)
            case "meshLibraryLinkExchange": return .object(["routes": .array([])])
            default: XCTFail("Unexpected " + operation); throw CancellationError()
            }
        }
        try await BluefinLibraryLinks(io: io, automaticallyRecover: false).advance(pairing: snapshot, store: store, context: store.accountContext)
        XCTAssertTrue(adopted); XCTAssertEqual(store.session, primary); XCTAssertEqual(saved.receivers.first?.state, "connected")
    }

    func testCancelledApprovalWithdrawsWithOriginalAccountAndExactRequestAfterRestart() async throws {
        let store = LibraryStore(loadSession: { nil })
        var original = AccountSession(server: "https://library.example", token: "", userId: "account",
            username: "Original", deviceId: "issuer", allowHttp: false)
        original.meshSessionId = "original-session"
        var other = original; other.userId = "other"; other.meshSessionId = "other-session"; store.session = other
        var saved = BluefinLibraryJournal(); var io = isolatedIO()
        let consent = io.handoffs; let pairing = String(repeating: "d", count: 32)
        try consent.begin(pairing, issuer: original); try consent.peerSaved(peer, requestId: pairing)
        _ = try consent.offeredPeers([peer], route: route, issuer: original)
        let notice = BluefinLibraryNotice(peer: peer, route: route, requestId: String(repeating: "8", count: 64),
            registrationId: String(repeating: "a", count: 64), recipientFingerprint: String(repeating: "b", count: 64))
        XCTAssertTrue(try consent.authorize(notice, issuer: original))
        saved.approvals = [.init(notice: notice, requestId: String(repeating: "c", count: 64), issuerSessionId: original.meshSessionId!)]
        try consent.cancel(peer: peer)
        io.load = { saved }; io.save = { saved = $0 }; io.originalAccount = { scope in
            XCTAssertEqual(scope.sessionId, original.meshSessionId); return original
        }
        var sent: [MeshJSON] = []
        io.call = { operation, fields, captured in
            switch operation {
            case "meshDeviceAccessWithdraw":
                XCTAssertEqual(captured, original); sent.append(try MeshJSON.from(fields))
                if sent.count == 1 { throw BluefinError.message("Reply lost") }
                return try MeshJSON.from(["state": "removed", "registrationId": fields["registrationId"]!,
                    "recipientFingerprint": sent.count == 2 ? String(repeating: "f", count: 64) : fields["recipientFingerprint"]!])
            case "meshLibraryLinkRoute": return try self.json(BluefinLibraryRoute(routeId: String(repeating: "e", count: 64),
                serverAddress: self.route.serverAddress, userId: "other", label: "Other"))
            case "meshLibraryLinkListen": return .object([:])
            case "meshLibraryLinkStatus": return .object(["notices": .array([])])
            case "meshLibraryLinkExchange": return .object(["routes": .array([])])
            default: XCTFail("Unexpected " + operation); throw CancellationError()
            }
        }
        let first = BluefinLibraryLinks(io: io, automaticallyRecover: false)
        XCTAssertTrue(first.hasPendingWork)
        do { try await first.advance(pairing: snapshot, store: store, context: store.accountContext); XCTFail("Lost reply") } catch {}
        let invalid = BluefinLibraryLinks(io: io, automaticallyRecover: false)
        do { try await invalid.advance(pairing: snapshot, store: store, context: store.accountContext); XCTFail("Wrong receipt key") } catch {}
        XCTAssertNotEqual(saved.approvals.first?.withdrawn, true)
        XCTAssertFalse(try consent.withdrawalScopes().isEmpty)
        let restarted = BluefinLibraryLinks(io: io, automaticallyRecover: false)
        try await restarted.advance(pairing: snapshot, store: store, context: store.accountContext)
        XCTAssertEqual(sent.count, 3); XCTAssertEqual(sent.first, sent.last)
        XCTAssertEqual(saved.approvals.first?.withdrawn, true); XCTAssertFalse(restarted.hasPendingWork)
        XCTAssertTrue(try consent.withdrawalScopes().isEmpty)
    }

    func testManualApprovalRequiresExactBoundReceiptBeforeCompleting() async throws {
        var saved = BluefinLibraryJournal()
        let store = LibraryStore(loadSession: { nil })
        var issuer = AccountSession(server: "https://library.example", token: "", userId: "account",
            username: "Account", deviceId: "issuer", allowHttp: false)
        issuer.meshSessionId = "issuer-session"; store.session = issuer
        let registration = String(repeating: "a", count: 64), fingerprint = String(repeating: "b", count: 64)
        var response = MeshJSON.object([:]); var io = isolatedIO()
        io.load = { saved }; io.save = { saved = $0 }
        io.call = { operation, _, _ in
            switch operation {
            case "meshRequestIdCreate": return .object(["requestId": .string(String(repeating: "c", count: 64))])
            case "meshDeviceAccessPreview": return .object(["registrationId": .string(registration), "recipientFingerprint": .string(fingerprint)])
            case "meshDeviceAccessApprove": return response
            default: XCTFail("Unexpected " + operation); throw CancellationError()
            }
        }
        try await BluefinLibraryLinks(io: io, automaticallyRecover: false).approveShortCode("ABCD-EFGH", store: store)
        let exact: [String: MeshJSON] = ["state": .string("approved"), "registrationId": .string(registration), "recipientFingerprint": .string(fingerprint)]
        for wrong in [[:], exact.merging(["state": .string("pending")]) { _, new in new },
            exact.merging(["registrationId": .string(String(repeating: "f", count: 64))]) { _, new in new },
            exact.merging(["recipientFingerprint": .string(String(repeating: "f", count: 64))]) { _, new in new }] {
            response = .object(wrong)
            do {
                try await BluefinLibraryLinks(io: io, automaticallyRecover: false).advanceManualOnly(store: store, context: store.accountContext)
                XCTFail("A mismatched receipt cannot complete approval")
            } catch {}
            XCTAssertEqual(saved.manual?.first?.approved, false)
        }
        response = .object(exact)
        try await BluefinLibraryLinks(io: io, automaticallyRecover: false).advanceManualOnly(store: store, context: store.accountContext)
        XCTAssertEqual(saved.manual?.first?.approved, true)
    }

    func testFirstPreparedLibraryRestoresOwnershipOfOtherRoutesBeforeFurtherEffects() async throws {
        let store = LibraryStore(loadSession: { nil })
        var primary = AccountSession(server: "https://library.example", token: "", userId: "account", username: "Account",
            deviceId: identity.deviceId, allowHttp: false)
        primary.meshSessionId = "first-created-session"; store.session = primary
        let prepared = MeshSavedSession(serverAddress: route.serverAddress, sessionId: primary.meshSessionId!,
            deviceSeed: identity.deviceSeed, apiOrigin: primary.server, deviceId: identity.deviceId, userId: primary.userId)
        var first = receiver(registered: true); first.state = "connecting"; first.session = prepared
        let secondRoute = BluefinLibraryRoute(routeId: String(repeating: "d", count: 64),
            serverAddress: route.serverAddress, userId: "second", label: "Second")
        let second = BluefinLibraryReceiver(peer: peer, route: secondRoute, requestId: String(repeating: "e", count: 64),
            revokeRequestId: String(repeating: "f", count: 64), deviceId: identity.deviceId,
            registrationId: String(repeating: "2", count: 64), state: "pending")
        let lookup = BluefinConnectLookup(shortCode: "ABCD-EFGH", requestId: String(repeating: "3", count: 64),
            deviceId: identity.deviceId, serverAddress: route.serverAddress, issuerSessionId: nil,
            state: "resolved", code: "MC1-FIXTURE", peer: peer, issuerScopes: [])
        var saved = BluefinLibraryJournal(lookups: [lookup], receivers: [first, second])
        var io = isolatedIO(); var reject = true; var operations: [String] = []; var accepted = false
        io.load = { saved }; io.save = { value in
            if reject { throw BluefinError.message("Synthetic protected write failure") }
            saved = value
        }
        io.accept = { captured, session, _ in
            XCTAssertTrue(captured === store); XCTAssertEqual(session.sessionId, "second-created-session")
            XCTAssertEqual(saved.receivers[1].ownerSessionId, primary.meshSessionId); accepted = true
        }
        io.call = { operation, fields, _ in
            operations.append(operation)
            switch operation {
            case "meshLibraryLinkRoute": return try self.json(self.route)
            case "meshLibraryLinkListen": return .object([:])
            case "meshLibraryLinkStatus": return .object(["notices": .array([])])
            case "meshLibraryLinkExchange": return .object(["routes": .array([])])
            case "meshDeviceAccessResolve":
                XCTAssertEqual(fields["requestId"] as? String, second.requestId)
                return try MeshJSON.from(["kind": "approved", "requestId": second.requestId,
                    "registrationId": second.registrationId!, "session": [:]])
            case "meshDeviceAccessSessionPrepare": return try self.json(MeshSavedSession(serverAddress: secondRoute.serverAddress,
                sessionId: "second-created-session", deviceSeed: self.identity.deviceSeed, apiOrigin: primary.server,
                deviceId: self.identity.deviceId, userId: secondRoute.userId))
            default: XCTFail("Unexpected " + operation); throw CancellationError()
            }
        }
        do {
            try await BluefinLibraryLinks(io: io, automaticallyRecover: false).advance(pairing: snapshot, store: store, context: store.accountContext)
            XCTFail("Ownership transfer must be durable before continuation")
        } catch {}
        XCTAssertTrue(operations.isEmpty); XCTAssertNil(saved.receivers[1].ownerSessionId)
        reject = false
        try await BluefinLibraryLinks(io: io, automaticallyRecover: false).advance(pairing: snapshot, store: store, context: store.accountContext)
        XCTAssertTrue(accepted); XCTAssertEqual(store.session, primary)
        XCTAssertEqual(saved.receivers.map(\.state), ["connected", "connected"])
        XCTAssertTrue(saved.receivers.allSatisfy { $0.ownerSessionId == primary.meshSessionId })
        XCTAssertEqual(saved.lookups?.first?.state, "connected"); XCTAssertEqual(saved.lookups?.first?.issuerScopes, [])
    }

}
