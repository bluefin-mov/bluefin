import XCTest
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

@MainActor final class BluefinLibraryHandoffTests: XCTestCase {
    private let peer = BluefinDevicePeer(endpointID: Array(repeating: 2, count: 32),
        certificateSHA256: Array(repeating: 3, count: 32))
    private let request = String(repeating: "4", count: 32)
    private var issuer: AccountSession {
        var value = AccountSession(server: "https://library.example", token: "", userId: "account",
            username: "Account", deviceId: "issuer", allowHttp: false)
        value.meshSessionId = "original-session"
        return value
    }
    private var route: BluefinLibraryRoute {
        .init(routeId: String(repeating: "5", count: 64),
            serverAddress: .object(["service": .string("bluefin/connect/1"),
                "endpoint_id": .array(Array(repeating: .integer(6), count: 32)),
                "server_certificate_sha256": .array(Array(repeating: .integer(7), count: 32))]),
            userId: "account", label: "Library")
    }
    private func notice(id: String = String(repeating: "8", count: 64),
                        fingerprint: String = String(repeating: "9", count: 64)) -> BluefinLibraryNotice {
        .init(peer: peer, route: route, requestId: String(repeating: "a", count: 64),
            registrationId: id, recipientFingerprint: fingerprint)
    }
    func testOriginalAccountConsentSurvivesRestartAndCannotFollowCurrentAccount() throws {
        var saved: [BluefinLibraryHandoffIntent] = []
        let first = BluefinLibraryHandoffs(read: { saved }, write: { saved = $0 }, savedWork: {})
        try first.begin(request, issuer: issuer)
        var other = issuer; other.meshSessionId = "new-session"
        try first.begin(request, issuer: other)
        try first.peerSaved(peer, requestId: request)
        let restarted = BluefinLibraryHandoffs(read: { saved }, write: { saved = $0 }, savedWork: {})
        XCTAssertTrue(try restarted.offeredPeers([peer], route: route, issuer: other).isEmpty)
        XCTAssertEqual(try restarted.offeredPeers([peer], route: route, issuer: issuer), [peer])
        XCTAssertTrue(try restarted.authorize(notice(), issuer: issuer))
    }
    func testEnrollmentKeyAndConsumedRegistrationAreFixedByOriginalConsent() throws {
        var saved: [BluefinLibraryHandoffIntent] = []
        let handoffs = BluefinLibraryHandoffs(read: { saved }, write: { saved = $0 }, savedWork: {})
        try handoffs.begin(request, issuer: issuer); try handoffs.peerSaved(peer, requestId: request)
        _ = try handoffs.offeredPeers([peer], route: route, issuer: issuer)
        XCTAssertTrue(try handoffs.authorize(notice(), issuer: issuer))
        XCTAssertFalse(try handoffs.authorize(notice(fingerprint: String(repeating: "b", count: 64)), issuer: issuer))
        XCTAssertTrue(try handoffs.pending(requestId: request))
        try handoffs.approved(notice(), issuer: issuer)
        XCTAssertFalse(try handoffs.pending(requestId: request))
        XCTAssertTrue(try handoffs.authorize(notice(), issuer: issuer))
        XCTAssertFalse(try handoffs.authorize(notice(id: String(repeating: "c", count: 64)), issuer: issuer))
    }
    func testPeerRemovalCancelsPendingAuthorityBeforeAnotherNotice() throws {
        var saved: [BluefinLibraryHandoffIntent] = []
        let handoffs = BluefinLibraryHandoffs(read: { saved }, write: { saved = $0 }, savedWork: {})
        try handoffs.begin(request, issuer: issuer); try handoffs.peerSaved(peer, requestId: request)
        _ = try handoffs.offeredPeers([peer], route: route, issuer: issuer)
        try handoffs.cancel(peer: peer)
        XCTAssertFalse(try handoffs.pending())
        XCTAssertFalse(try handoffs.authorize(notice(), issuer: issuer))
    }
    func testLegacyPendingPeerCannotInventNewAccountConsent() throws {
        var saved: [BluefinLibraryHandoffIntent] = []
        let handoffs = BluefinLibraryHandoffs(read: { saved }, write: { saved = $0 }, savedWork: {})
        try handoffs.peerSaved(peer, requestId: request)
        XCTAssertFalse(try handoffs.pending())
        XCTAssertTrue(try handoffs.offeredPeers([peer], route: route, issuer: issuer).isEmpty)
        XCTAssertFalse(try handoffs.authorize(notice(), issuer: issuer))
    }
    func testSelectedScopeRequiresNativeAccessAndBindsTheOriginalNASBeforeDiscovery() throws {
        let store = LibraryStore(loadSession: { nil })
        XCTAssertTrue(try BluefinLibraryIssuerScope.selected(in: store).isEmpty)
        store.session = issuer
        XCTAssertThrowsError(try BluefinLibraryIssuerScope.selected(in: store))
        var account = issuer
        account.meshServerIdentity = MeshServerIdentity.digest(route.serverAddress)
        store.session = account
        let scopes = try BluefinLibraryIssuerScope.selected(in: store)
        XCTAssertEqual(scopes, [try XCTUnwrap(BluefinLibraryIssuerScope(account))])
        var saved: [BluefinLibraryHandoffIntent] = []
        let handoffs = BluefinLibraryHandoffs(read: { saved }, write: { saved = $0 }, savedWork: {})
        try handoffs.begin(request, scopes: scopes)
        try handoffs.peerSaved(peer, requestId: request)
        var changed = account
        changed.meshServerIdentity = String(repeating: "d", count: 64)
        XCTAssertTrue(try handoffs.offeredPeers([peer], route: route, issuer: changed).isEmpty)
        let other = BluefinLibraryRoute(routeId: route.routeId, serverAddress: .object([
            "service": .string("bluefin/connect/1"), "endpoint_id": route.serverAddress["endpoint_id"],
            "server_certificate_sha256": .array(Array(repeating: .integer(42), count: 32))
        ]), userId: route.userId, label: route.label)
        XCTAssertTrue(try handoffs.offeredPeers([peer], route: other, issuer: account).isEmpty)
        XCTAssertNil(saved.first?.route)
        XCTAssertEqual(try handoffs.offeredPeers([peer], route: route, issuer: account), [peer])
        XCTAssertFalse(try handoffs.authorize(notice(fingerprint: String(repeating: "0", count: 64)), issuer: account))
        XCTAssertTrue(try handoffs.authorize(notice(), issuer: account))
        try handoffs.approved(notice(), issuer: account)
        XCTAssertTrue(try handoffs.offeredPeers([peer], route: route, issuer: account).isEmpty)
        store.session?.token = "synthetic"
        XCTAssertThrowsError(try BluefinLibraryIssuerScope.selected(in: store))
        store.session = account
        store.session?.allowHttp = true
        XCTAssertThrowsError(try BluefinLibraryIssuerScope.selected(in: store))
    }
    func testHandoffAloneAndProtectedReadFailureKeepBackgroundRecoveryPending() throws {
        var saved: [BluefinLibraryHandoffIntent] = []
        let handoffs = BluefinLibraryHandoffs(read: { saved }, write: { saved = $0 }, savedWork: {})
        try handoffs.begin(request, issuer: issuer); try handoffs.peerSaved(peer, requestId: request)
        var io = BluefinLibraryLinkIO()
        io.load = { .init() }; io.handoffs = handoffs
        XCTAssertTrue(BluefinLibraryLinks(io: io, automaticallyRecover: false).hasPendingWork)
        io.load = { throw BluefinError.message("Protected state is locked") }
        XCTAssertTrue(BluefinLibraryLinks(io: io, automaticallyRecover: false).hasPendingWork)
    }
    func testEveryOriginalLibraryMustSettleBeforePairingReceipt() throws {
        var saved: [BluefinLibraryHandoffIntent] = []
        let handoffs = BluefinLibraryHandoffs(read: { saved }, write: { saved = $0 }, savedWork: {})
        var second = issuer; second.meshSessionId = "second-session"; second.userId = "second"
        var late = issuer; late.meshSessionId = "late-session"
        try handoffs.begin(request, scopes: [BluefinLibraryIssuerScope(issuer)!, BluefinLibraryIssuerScope(second)!])
        try handoffs.peerSaved(peer, requestId: request)
        try handoffs.begin(request, issuer: late)
        XCTAssertTrue(try handoffs.offeredPeers([peer], route: route, issuer: late).isEmpty)
        _ = try handoffs.offeredPeers([peer], route: route, issuer: issuer)
        XCTAssertTrue(try handoffs.authorize(notice(), issuer: issuer)); try handoffs.approved(notice(), issuer: issuer)
        XCTAssertTrue(try handoffs.pending(requestId: request))
        let secondRoute = BluefinLibraryRoute(routeId: String(repeating: "e", count: 64), serverAddress: route.serverAddress,
            userId: "second", label: "Second")
        _ = try handoffs.offeredPeers([peer], route: secondRoute, issuer: second)
        XCTAssertTrue(try handoffs.available(.init(peer: peer, route: secondRoute, recipientFingerprint: String(repeating: "9", count: 64)), issuer: second))
        XCTAssertFalse(try handoffs.pending(requestId: request))
    }

}
