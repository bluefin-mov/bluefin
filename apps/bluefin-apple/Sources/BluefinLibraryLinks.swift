import Foundation
import Security
import Combine

struct BluefinLibraryRoute: Codable, Sendable, Equatable {
    let routeId: String
    let serverAddress: MeshJSON
    let userId: String
    let label: String

    func sameLibrary(as other: Self) -> Bool {
        routeId == other.routeId && userId == other.userId &&
            serverAddress["service"] == other.serverAddress["service"] &&
            serverAddress["endpoint_id"] == other.serverAddress["endpoint_id"] &&
            serverAddress["server_certificate_sha256"] == other.serverAddress["server_certificate_sha256"]
    }
}
struct BluefinLibraryOffer: Encodable {
    let peer: BluefinDevicePeer
    let routes: [BluefinLibraryRoute]
}
struct BluefinLibraryNotice: Codable, Sendable, Equatable {
    let peer: BluefinDevicePeer
    let route: BluefinLibraryRoute
    let requestId: String
    let registrationId: String
    let recipientFingerprint: String
}
struct BluefinLibraryAvailableNotice: Codable, Equatable {
    let peer: BluefinDevicePeer
    let route: BluefinLibraryRoute
    let recipientFingerprint: String
}
struct BluefinLibraryAvailability: Codable {
    let peer: BluefinDevicePeer
    let route: BluefinLibraryRoute
    let deviceId: String
    let ownerSessionId: String
    var sent = false
}
struct BluefinLibraryReceiver: Codable {
    let peer: BluefinDevicePeer
    let route: BluefinLibraryRoute
    var requestId: String
    var revokeRequestId: String
    let deviceId: String
    var registrationId: String?
    var shortCode: String?
    var expiresAtUnixMs: UInt64?
    var state = "registering"
    var session: MeshSavedSession?
    var ownerSessionId: String? = nil
}
struct BluefinLibraryApproval: Codable {
    let notice: BluefinLibraryNotice
    let requestId: String
    let issuerSessionId: String
    var approved = false
    var acknowledged: Bool? = nil
    var superseded: Bool? = nil
    var withdrawn: Bool? = nil
}
struct BluefinLibraryManualApproval: Codable {
    let shortCode: String
    let requestId: String
    let issuerSessionId: String
    var registrationId: String?
    var recipientFingerprint: String?
    var approved = false
}

enum BluefinShortCode {
    // A public locator is never a library approval or a private manual key.
    // Match web_match::normalize_locator before applying any Crockford aliases.
    static func publicLocator(_ input: String) -> String? {
        guard input.utf8.count <= 32, input.utf8.allSatisfy({ $0 < 128 }) else { return nil }
        let digits = input.trimmingCharacters(in: .whitespacesAndNewlines)
        if digits.utf8.count == 3, digits.utf8.allSatisfy({ (48...57).contains($0) }) {
            return digits
        }
        return normalize(input, symbols: 6, limit: 32)
    }

    // Older eight-symbol offers overlap library approval codes. Receive them
    // only on the device path. Never treat them as public for clipboard use.
    static func locator(_ input: String) -> String? {
        publicLocator(input) ?? normalized(input)
    }

    static func display(_ value: String) -> String {
        let width = value.count <= 6 ? 3 : (value.count <= 8 ? 4 : 5)
        return stride(from: 0, to: value.count, by: width).map {
            String(value.dropFirst($0).prefix(width))
        }.joined(separator: "-")
    }

    // Never truncate a pasted credential into a different, valid device code.
    static func entry(_ value: String, previous: String = "", pasted: Bool = false) -> String {
        guard value.utf8.count <= 8192 else { return "" }
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        // A paste can replace a longer draft. Preserve complete credentials
        // before using the edit length to distinguish typing from pasting.
        if trimmed.hasPrefix("https://bluefin.mov/#bluefin-connect=") ||
            trimmed.hasPrefix("bluefin://connect/") || trimmed.hasPrefix("mesh-connect://invite/") ||
            trimmed.prefix(4).uppercased() == "MC1-" || peer(trimmed) != nil { return trimmed }
        if pasted || value.utf8.count > previous.utf8.count + 1 {
            // Never filter a malformed paste such as 1-23 into a valid locator.
            return locator(value).map(display) ?? ""
        }
        let symbols = trimmed.filter { $0.isASCII && ($0.isLetter || $0.isNumber) }.uppercased()
        if symbols.count == 3, symbols.allSatisfy({ $0.isNumber }), publicLocator(value) == nil {
            return previous == symbols ? previous : ""
        }
        guard symbols.count <= 26 else { return "" }
        return display(symbols)
    }

    static func normalized(_ input: String) -> String? {
        normalize(input, symbols: 8, limit: 32)
    }

    static func peer(_ input: String) -> String? {
        normalize(input, symbols: 26, limit: 64)
    }

    private static func normalize(_ input: String, symbols: Int, limit: Int) -> String? {
        guard input.utf8.count <= limit, input.unicodeScalars.allSatisfy({ $0.isASCII }) else { return nil }
        let value = input.uppercased().filter { !$0.isWhitespace && $0 != "-" }
            .map { $0 == "O" ? Character("0") : ($0 == "I" || $0 == "L" ? Character("1") : $0) }
        guard value.count == symbols, value.allSatisfy({ "0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains($0) }) else { return nil }
        return String(value)
    }
}

struct BluefinConnectLookup: Codable {
    let shortCode: String
    let requestId: String
    let deviceId: String
    let serverAddress: MeshJSON
    var issuerSessionId: String?
    var state = "pending"
    var code: String?
    var peer: BluefinDevicePeer?
    var issuerScopes: [BluefinLibraryIssuerScope]? = nil
}
struct BluefinConnectOffer: Codable {
    let requestId: String
    let handle: String
    let code: String
    let issuerSessionId: String?
    var shortCode: String?
    var offerId: String?
    var publisherSeed: String? = nil
    var serverAddress: MeshJSON? = nil
}

struct BluefinNetworkContact: Codable, Equatable {
    let peer: BluefinDevicePeer
    let via: BluefinDevicePeer
}

struct BluefinLibraryJournal: Codable {
    // Inbound library discovery only. A referral is never a direct link, an
    // issuer, a sharing permission, or an account session.
    var contacts: [BluefinNetworkContact]? = nil
    var lookups: [BluefinConnectLookup]? = nil
    var offers: [BluefinConnectOffer]? = nil
    var manual: [BluefinLibraryManualApproval]? = nil
    var receivers: [BluefinLibraryReceiver] = []
    var approvals: [BluefinLibraryApproval] = []
    var available: [BluefinLibraryAvailability]? = nil
}
struct BluefinLibraryPairingSnapshot {
    let seed: String
    let peers: [BluefinDevicePeer]
    let routes: [BluefinMeshRoute]
    var invitation: MeshIssuedInvite? = nil
    var provisionalLibraryPeer: BluefinDevicePeer? = nil
    /// Set only after the authenticated peer was durably saved, in either QR direction.
    var handoffRequestId: String? = nil
    var libraryPeers: [BluefinDevicePeer] {
        guard let provisionalLibraryPeer, !peers.contains(provisionalLibraryPeer) else { return peers }
        return [provisionalLibraryPeer] + peers
    }
}

@MainActor struct BluefinLibraryLinkIO {
    var load: () throws -> BluefinLibraryJournal = { try BluefinLibraryVault.load() }
    var save: (BluefinLibraryJournal) throws -> Void = { try BluefinLibraryVault.save($0) }
    var identity: () async throws -> MeshIdentity = { try await MeshInstallationIdentity.get() }
    var isPeerSaved: (BluefinDevicePeer) -> Bool = {
        BluefinDeviceLinks.shared.libraryLinkSnapshot()?.peers.contains($0) == true
    }
    var isLibraryPeerEligible: (BluefinDevicePeer) -> Bool = {
        BluefinDeviceLinks.shared.libraryLinkSnapshot()?.libraryPeers.contains($0) == true
    }
    var handoffs: BluefinLibraryHandoffs = .shared
    var canBegin: () throws -> Bool = { try MeshPendingVault.load() == nil }
    var directory: () throws -> MeshJSON? = {
        let raw = (Bundle.main.object(forInfoDictionaryKey: "BluefinConnectDirectory") as? String ?? "")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let value: [String: Any]
        if raw.isEmpty || raw.hasPrefix("$(") {
            guard let compiled = try RustBridge.compiledConnectDirectory() else { return nil }
            guard let object = compiled.foundation as? [String: Any] else {
                throw BluefinError.message("The compiled Connect directory is invalid.")
            }
            value = object
        } else {
            guard raw.utf8.count <= 8192, let data = raw.data(using: .utf8),
                  let object = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
                throw BluefinError.message("The configured Connect directory is invalid.")
            }
            value = object
        }
        guard Set(value.keys) == Set(["version", "serverAddress"]), value["version"] as? Int == 1,
              let address = value["serverAddress"] else {
            throw BluefinError.message("The configured Connect directory is invalid.")
        }
        let server = try MeshJSON.from(address)
        guard MeshServerIdentity.digest(server) != nil else {
            throw BluefinError.message("The Connect directory needs a valid pinned server identity.")
        }
        return server
    }
    var receivePeer: (String, BluefinDevicePeer, [BluefinLibraryIssuerScope]) async throws -> Bool = { code, peer, scopes in
        if BluefinDeviceLinks.shared.libraryLinkSnapshot()?.peers.contains(peer) == true { return true }
        try await BluefinDeviceLinks.shared.receive(code, consent: scopes)
        return BluefinDeviceLinks.shared.libraryLinkSnapshot()?.peers.contains(peer) == true
    }
    var savedWork: () -> Void = { BluefinConnectBackground.schedule() }
    var call: (String, [String: Any], AccountSession?) async throws -> MeshJSON = {
        try await RustBridge.call($0, session: $2, fields: $1)
    }
    var originalAccount: (BluefinLibraryIssuerScope) throws -> AccountSession = { scope in
        let mesh = try MeshSessionVault.load(reference: scope.sessionId)
        guard mesh.userId == scope.userId, mesh.deviceId == scope.deviceId,
              scope.serverIdentity == nil || mesh.serverIdentity == scope.serverIdentity else {
            throw BluefinError.message("The original library cleanup owner changed.")
        }
        var account = AccountSession(server: scope.server, token: "", userId: scope.userId,
            username: "Library", deviceId: scope.deviceId, allowHttp: false)
        account.meshSessionId = scope.sessionId; account.meshServerIdentity = mesh.serverIdentity
        return account
    }
    var accounts: (LibraryStore) throws -> [AccountSession] = { store in
        var values = store.session.map { [$0] } ?? []
        for saved in try BluefinSavedLibraries.shared.load() {
            guard !values.contains(where: { $0.meshSessionId == saved.id }),
                  try !MeshRevocationVault.contains(saved.id) else { continue }
            let mesh = try MeshSessionVault.load(reference: saved.id)
            guard mesh.serverIdentity == saved.account.meshServerIdentity, mesh.userId == saved.account.userId,
                  mesh.deviceId == saved.account.deviceId, mesh.sessionId == saved.id else {
                throw BluefinError.message("A saved library identity changed.")
            }
            try RustBridge.admitMeshSession(mesh)
            values.append(saved.account)
        }
        return values
    }
    var accept: (LibraryStore, MeshSavedSession, BluefinLibraryRoute) async throws -> Void = {
        try await $0.acceptSharedLibrary($1, route: $2)
    }
}

/// Paired devices pass only a pinned library route and a recipient-bound request.
/// The NAS owns approval; the receiving device resolves it directly after app restart.
@MainActor final class BluefinLibraryLinks: ObservableObject {
    static let shared = BluefinLibraryLinks()
    @Published private(set) var status: String?
    @Published private(set) var shortCode: String?
    @Published private(set) var pairingCode: String?
    private(set) var pairingCodeHandle: String?
    @Published private(set) var problem: String?
    @Published private(set) var reachablePeers: [BluefinDevicePeer] = []
    private let io: BluefinLibraryLinkIO
    private let automaticallyRecover: Bool
    private let recovery = BluefinConnectRecovery(wait: {
        try await Task.sleep(nanoseconds: max($0, 1) * 1_000_000_000)
    })
    private weak var store: LibraryStore?
    private var journal: BluefinLibraryJournal?
    private var running = false
    private var lastPairingRequest: String?
    private var discovery: (id: UUID, result: CheckedContinuation<MeshJSON, Error>)?

    var hasPendingWork: Bool {
        do {
            let saved = try journal ?? io.load()
            let handoffPending = try io.handoffs.pending() || !io.handoffs.withdrawalScopes().isEmpty
            return saved.receivers.contains { !["connected", "denied"].contains($0.state) } ||
                saved.approvals.contains { !$0.approved && $0.superseded != true } ||
                (saved.manual ?? []).contains { !$0.approved } ||
                (saved.lookups ?? []).contains { !["connected", "not_found"].contains($0.state) } ||
                (saved.offers ?? []).contains { $0.shortCode == nil } ||
                (saved.available ?? []).contains { !$0.sent } || handoffPending
        } catch { return true } // A protected-state read failure must retain future recovery.
    }

    func sharing(_ scope: BluefinLibraryIssuerScope, with peer: BluefinDevicePeer) -> Bool {
        (try? io.handoffs.hasGrant(scope, peer: peer)) == true
    }

    func shareLibrary(in store: LibraryStore, with peer: BluefinDevicePeer) throws {
        guard let scope = try BluefinLibraryIssuerScope.selected(in: store).first else {
            throw BluefinError.message("Select a library to share.")
        }
        let confirmed = BluefinDeviceLinks.shared.libraryLinkSnapshot()?.peers.filter(io.isPeerSaved) ?? []
        guard confirmed.contains(peer) else { throw BluefinError.message("This device is no longer linked.") }
        try io.handoffs.share(scope, with: [peer], automatic: false)
        objectWillChange.send()
        bind(store)
    }

    func beginPairing(_ requestId: String, scopes: [BluefinLibraryIssuerScope]) throws {
        try io.handoffs.begin(requestId, scopes: scopes)
    }
    func savedPairingPeer(_ peer: BluefinDevicePeer, requestId: String) throws {
        try io.handoffs.peerSaved(peer, requestId: requestId)
        if lastPairingRequest != requestId {
            lastPairingRequest = requestId
            // An unrelated discovery can spend its whole transport timeout offline.
            // Drop only that read. Every registration and NAS write retains its owner.
            discovery?.result.resume(throwing: CancellationError())
            discovery = nil
            if !running { recovery.cancel() }
        }
        resume()
    }
    func waitingForHandoff(_ requestId: String) throws -> Bool {
        let pending = try io.handoffs.pending(requestId: requestId)
        if pending { status = "Devices saved. Finishing shared library access…"; resume() }
        return pending
    }
    func cancelPairing(_ requestId: String) throws { try io.handoffs.cancel(requestId: requestId); resume() }
    func removePeer(_ peer: BluefinDevicePeer) throws { try io.handoffs.cancel(peer: peer); resume() }

    func finishAccountWithdrawals(_ issuer: AccountSession) async throws {
        guard let reference = issuer.meshSessionId else { return }
        try io.handoffs.cancelPending(issuer: reference)
        while running { try await Task.sleep(nanoseconds: 100_000_000) }
        running = true; defer { running = false }
        _ = try await withdrawCancelled(journal ?? io.load(), only: reference)
    }

    private func withdrawCancelled(_ initial: BluefinLibraryJournal, only: String? = nil) async throws -> BluefinLibraryJournal {
        var saved = initial
        for scope in try io.handoffs.withdrawalScopes() where only == nil || scope.sessionId == only {
            for index in saved.approvals.indices {
                let approval = saved.approvals[index]
                guard approval.issuerSessionId == scope.sessionId, approval.withdrawn != true,
                      try io.handoffs.shouldWithdraw(approval.notice, scope: scope) else { continue }
                let owner = try io.originalAccount(scope)
                status = "Removing cancelled library access…"
                let receipt = try await io.call("meshDeviceAccessWithdraw", [
                    "requestId": approval.requestId, "registrationId": approval.notice.registrationId,
                    "recipientFingerprint": approval.notice.recipientFingerprint,
                ], owner)
                try requireReceipt(receipt, state: "removed", registration: approval.notice.registrationId,
                    fingerprint: approval.notice.recipientFingerprint)
                saved.approvals[index].withdrawn = true
                saved.approvals[index].superseded = true
                try persist(saved)
            }
            try io.handoffs.settledWithdrawal(scope)
            status = "Cancelled library access removed."
        }
        return saved
    }

    func performBackgroundPass(store: LibraryStore) async throws {
        recovery.cancel()
        while running { try await Task.sleep(nanoseconds: 100_000_000) }
        if let pairing = BluefinDeviceLinks.shared.libraryLinkSnapshot(),
           !pairing.libraryPeers.isEmpty || pairing.invitation != nil {
            try await advance(pairing: pairing, store: store, context: store.accountContext)
        } else {
            try await advanceManualOnly(store: store, context: store.accountContext)
        }
    }

    init(io: BluefinLibraryLinkIO? = nil, automaticallyRecover: Bool = true) {
        self.io = io ?? .init(); self.automaticallyRecover = automaticallyRecover
    }

    func bind(_ store: LibraryStore) {
        self.store = store
        resume()
    }

    func resume() {
        guard automaticallyRecover else { return }
        guard let store, !store.preview, !store.signingOut else { recovery.cancel(); return }
        let context = store.accountContext
        recovery.resume("library-links-" + context.uuidString, advance: { [weak self, weak store] in
            guard let self, let store, store.accountContext == context, !store.signingOut else { return false }
            if let current = BluefinDeviceLinks.shared.libraryLinkSnapshot(),
               !current.libraryPeers.isEmpty || current.invitation != nil {
                try await self.advance(pairing: current, store: store, context: context)
                return true
            }
            try await self.advanceManualOnly(store: store, context: context)
            return self.hasPendingWork
        }, failed: { [weak self] _ in
            self?.problem = "Connection saved. Bluefin will retry when the devices or library are reachable."
        })
    }

    var hasDirectory: Bool { (try? io.directory()) != nil }

    // Legacy directory codes and library approvals have the same shape. Only
    // an explicit directory action may send a code outside the selected NAS.
    func linkDirectoryCode(_ raw: String, store: LibraryStore) async throws {
        let context = store.accountContext
        let issuer = store.session
        guard let code = BluefinShortCode.normalized(raw), owns(store, context),
              let directory = try io.directory() else {
            throw BluefinError.message("Use a device link or compare both screens.")
        }
        while running { try await Task.sleep(nanoseconds: 100_000_000) }
        try Task.checkCancellation()
        guard owns(store, context), store.session == issuer else { throw CancellationError() }
        running = true
        defer { running = false; bind(store) }
        var saved = try journal ?? io.load()
        let issuerId = issuer?.meshSessionId
        var lookups = saved.lookups ?? []
        if !lookups.contains(where: { $0.shortCode == code && $0.issuerSessionId == issuerId && $0.state != "not_found" }) {
            guard lookups.count < 64 else { throw BluefinError.message("Too many saved connection requests.") }
            let request = try await newRequest()
            let identity = try await io.identity()
            try Task.checkCancellation()
            guard owns(store, context), store.session == issuer else { throw CancellationError() }
            lookups.append(.init(shortCode: code, requestId: request, deviceId: identity.deviceId,
                serverAddress: directory, issuerSessionId: issuerId, issuerScopes: []))
            saved.lookups = lookups
            try persist(saved)
        }
        status = "Finding the other device…"
    }

    func approveShortCode(_ raw: String, store: LibraryStore) async throws {
        let context = store.accountContext
        guard let code = BluefinShortCode.normalized(raw), owns(store, context),
              let issuer = store.session, let issuerId = issuer.meshSessionId else {
            throw BluefinError.message("Select a library and enter its eight-character approval code.")
        }
        while running { try await Task.sleep(nanoseconds: 100_000_000) }
        try Task.checkCancellation()
        guard owns(store, context), store.session == issuer else { throw CancellationError() }
        running = true
        defer { running = false; bind(store) }
        var saved = try journal ?? io.load()
        if !(saved.manual ?? []).contains(where: { $0.shortCode == code && $0.issuerSessionId == issuerId }) {
            let request = try await newRequest()
            try Task.checkCancellation()
            guard owns(store, context), store.session == issuer else { throw CancellationError() }
            var manual = saved.manual ?? []
            guard manual.count < 64 else { throw BluefinError.message("Too many saved connection requests.") }
            manual.append(.init(shortCode: code, requestId: request, issuerSessionId: issuerId))
            saved.manual = manual
            try persist(saved)
        }
        status = "Approving library access…"
    }

    func advanceManualOnly(store: LibraryStore, context: UUID) async throws {
        guard !running else { return }
        running = true; defer { running = false }
        let settled = try await withdrawCancelled(journal ?? io.load())
        let resumed = try resumeFirstLibrarySelection(settled, store: store)
        let saved = try await advanceLookups(resumed, store: store, context: context)
        _ = try await advanceManual(saved, store: store, context: context)
    }

    private func advanceLookups(_ initial: BluefinLibraryJournal, store: LibraryStore,
                                context: UUID) async throws -> BluefinLibraryJournal {
        var saved = initial
        var lookups = saved.lookups ?? []
        for index in lookups.indices where !["connected", "not_found"].contains(lookups[index].state) {
            guard owns(store, context), store.session?.meshSessionId == lookups[index].issuerSessionId else { continue }
            let identity = try await io.identity()
            guard identity.deviceId == lookups[index].deviceId else {
                throw BluefinError.message("The saved code belongs to a different device identity.")
            }
            // Older signed-in lookups could come from the library approval
            // button. Never use those to resolve a private code or start a
            // new device claim. A separately saved peer can finish its receipt.
            if lookups[index].issuerScopes?.isEmpty == false,
               lookups[index].code == nil || lookups[index].peer.map(io.isPeerSaved) != true {
                lookups[index].state = "not_found"
                saved.lookups = lookups
                try persist(saved)
                status = "Enter the code again and choose device linking or library access."
                continue
            }
            if lookups[index].code == nil {
                let result = try await io.call("meshConnectOfferResolve", [
                    "deviceSeed": identity.deviceSeed, "serverAddress": lookups[index].serverAddress.foundation,
                    "requestId": lookups[index].requestId, "shortCode": lookups[index].shortCode,
                ], nil)
                switch result["kind"].string {
                case "resolved":
                    guard let code = result["code"].string else { throw BluefinError.message("The device code is invalid.") }
                    let peer: BluefinDevicePeer = try decoded(result["peer"])
                    lookups[index].code = code; lookups[index].peer = peer; lookups[index].state = "resolved"
                case "not_found":
                    lookups[index].state = "not_found"
                    status = "This device code is unavailable. Ask for a new link or compare both screens."
                    saved.lookups = lookups; try persist(saved)
                    continue
                default: throw BluefinError.message("The Connect directory returned an unknown result.")
                }
                saved.lookups = lookups; try persist(saved)
            }
            guard owns(store, context), store.session?.meshSessionId == lookups[index].issuerSessionId,
                  let peer = lookups[index].peer, let code = lookups[index].code else { continue }
            status = "Connecting your devices…"
            let connected: Bool
            if io.isPeerSaved(peer) { connected = true }
            else { connected = try await io.receivePeer(code, peer, []) }
            if connected {
                lookups[index].state = "connected"; saved.lookups = lookups; try persist(saved)
                status = "Devices linked. Review library access in Devices & sharing."
            }
        }
        return saved
    }

    private func publishOffer(_ initial: BluefinLibraryJournal, pairing: BluefinLibraryPairingSnapshot,
                              offered: [BluefinLibraryRoute], store: LibraryStore, context: UUID) async throws -> BluefinLibraryJournal {
        guard let invite = pairing.invitation, invite.manualCode == nil else {
            pairingCode = nil; pairingCodeHandle = nil
            return initial
        }
        guard let directory = try io.directory(), MeshServerIdentity.digest(directory) != nil else { return initial }
        var saved = initial
        var offers = saved.offers ?? []
        if !offers.contains(where: { $0.handle == invite.handle && $0.code == invite.code }) {
            let request = try await newRequest()
            guard owns(store, context) else { return saved }
            // A fresh installation proves its own pairing key; publishing grants no library account.
            offers = [.init(requestId: request, handle: invite.handle, code: invite.code, issuerSessionId: nil,
                publisherSeed: pairing.seed, serverAddress: directory)]
            saved.offers = offers; try persist(saved)
        }
        guard let index = offers.firstIndex(where: { $0.handle == invite.handle && $0.code == invite.code }) else { return saved }
        if offers[index].shortCode == nil {
            let result: MeshJSON
            if let seed = offers[index].publisherSeed, let address = offers[index].serverAddress {
                guard seed == pairing.seed else { throw BluefinError.message("The saved code belongs to another device identity.") }
                result = try await io.call("meshConnectOfferPublish", [
                    "directory": ["version": 1, "serverAddress": address.foundation],
                    "deviceSeed": seed, "requestId": offers[index].requestId, "invitation": offers[index].code,
                ], nil)
            } else {
                // Replay an older account-authenticated publication without changing its owner.
                guard let issuer = store.session, issuer.meshSessionId == offers[index].issuerSessionId,
                      let route = offered.first, MeshServerIdentity.digest(directory) == MeshServerIdentity.digest(route.serverAddress) else { return saved }
                result = try await io.call("meshConnectOfferPublish", [
                    "requestId": offers[index].requestId, "invitation": offers[index].code,
                ], issuer)
            }
            guard result["requestId"].string == offers[index].requestId,
                  let raw = result["shortCode"].string, let code = BluefinShortCode.normalized(raw),
                  let offerId = result["offerId"].string else { throw BluefinError.message("The short connection code is invalid.") }
            offers[index].shortCode = String(code.prefix(4)) + "-" + String(code.suffix(4))
            offers[index].offerId = offerId; saved.offers = offers; try persist(saved)
        }
        if owns(store, context) {
            pairingCodeHandle = invite.handle; pairingCode = offers[index].shortCode
        }
        return saved
    }

    private func advanceManual(_ initial: BluefinLibraryJournal, store: LibraryStore,
                               context: UUID) async throws -> BluefinLibraryJournal {
        var saved = initial
        var manual = saved.manual ?? []
        for index in manual.indices where !manual[index].approved {
            guard owns(store, context), let issuer = store.session,
                  issuer.meshSessionId == manual[index].issuerSessionId else { continue }
            if manual[index].registrationId == nil {
                let preview = try await io.call("meshDeviceAccessPreview", ["shortCode": manual[index].shortCode], issuer)
                guard owns(store, context), store.session == issuer,
                      let registration = preview["registrationId"].string, MeshServerIdentity.valid(registration),
                      let fingerprint = preview["recipientFingerprint"].string, MeshServerIdentity.valid(fingerprint) else {
                    throw BluefinError.message("The library connection code is no longer available.")
                }
                manual[index].registrationId = registration; manual[index].recipientFingerprint = fingerprint
                saved.manual = manual; try persist(saved)
            }
            guard owns(store, context), store.session == issuer else { return saved }
            let receipt = try await io.call("meshDeviceAccessApprove", [
                "requestId": manual[index].requestId, "registrationId": manual[index].registrationId!,
                "recipientFingerprint": manual[index].recipientFingerprint!,
            ], issuer)
            try requireReceipt(receipt, state: "approved", registration: manual[index].registrationId!,
                fingerprint: manual[index].recipientFingerprint!)
            manual[index].approved = true; saved.manual = manual; try persist(saved)
            status = "Library access approved. The other device will connect automatically."
        }
        return saved
    }

    /// Selecting the first session that this journal prepared is an owned continuation,
    /// not an unrelated account switch. Save that transfer before any remaining NAS work.
    private func resumeFirstLibrarySelection(_ initial: BluefinLibraryJournal, store: LibraryStore) throws -> BluefinLibraryJournal {
        guard !store.signingOut, !store.requiresNativeReconnect, let current = store.session,
              let selected = current.meshSessionId,
              initial.receivers.contains(where: { item in
                  guard item.ownerSessionId == nil, item.state == "connecting", let prepared = item.session,
                        eligibleReceiver(item.peer) else { return false }
                  return prepared.sessionId == selected && prepared.deviceId == current.deviceId &&
                      prepared.deviceId == item.deviceId && prepared.userId == current.userId && prepared.apiOrigin == current.server
              }) else { return initial }
        var saved = initial
        for index in saved.receivers.indices where saved.receivers[index].ownerSessionId == nil &&
            saved.receivers[index].deviceId == current.deviceId && !["connected", "denied"].contains(saved.receivers[index].state) {
            saved.receivers[index].ownerSessionId = selected
        }
        if var lookups = saved.lookups {
            for index in lookups.indices where lookups[index].issuerSessionId == nil &&
                lookups[index].deviceId == current.deviceId && lookups[index].code != nil && lookups[index].peer != nil {
                lookups[index].issuerSessionId = selected
                if lookups[index].issuerScopes == nil { lookups[index].issuerScopes = [] }
            }
            saved.lookups = lookups
        }
        try persist(saved)
        return saved
    }

    private func requireReceipt(_ receipt: MeshJSON, state: String, registration: String, fingerprint: String) throws {
        guard receipt["state"].string == state, receipt["registrationId"].string == registration,
              receipt["recipientFingerprint"].string == fingerprint else {
            throw BluefinError.message("The library reply does not match this saved access request. Bluefin will retry.")
        }
    }

    private func persist(_ next: BluefinLibraryJournal) throws {
        try io.save(next)
        journal = next
        if hasPendingWork { io.savedWork() }
    }

    private func object<T: Encodable>(_ value: T) throws -> Any {
        try JSONSerialization.jsonObject(with: JSONEncoder().encode(value))
    }

    private func decoded<T: Decodable>(_ value: MeshJSON, as type: T.Type = T.self) throws -> T {
        try JSONDecoder().decode(type, from: JSONEncoder().encode(value))
    }

    private func newRequest() async throws -> String {
        let value = try await io.call("meshRequestIdCreate", [:], nil)
        guard let id = value["requestId"].string, MeshServerIdentity.valid(id) else {
            throw BluefinError.message("A connection request could not be prepared.")
        }
        return id
    }

    private func discover(_ fields: [String: Any]) async throws -> MeshJSON {
        try await withCheckedThrowingContinuation { result in
            let id = UUID()
            discovery = (id, result)
            Task {
                guard discovery?.id == id else { return }
                let reply: Result<MeshJSON, Error>
                do { reply = .success(try await io.call("meshLibraryLinkExchange", fields, nil)) }
                catch { reply = .failure(error) }
                guard discovery?.id == id else { return }
                discovery = nil
                result.resume(with: reply)
            }
        }
    }

    private func owns(_ store: LibraryStore, _ context: UUID, peer: BluefinDevicePeer? = nil) -> Bool {
        guard store.accountContext == context, !store.signingOut, !store.preview else { return false }
        guard let peer else { return true }
        return io.isLibraryPeerEligible(peer)
    }

    private func eligibleReceiver(_ peer: BluefinDevicePeer) -> Bool {
        if io.isLibraryPeerEligible(peer) { return true }
        return journal?.contacts?.contains { $0.peer == peer && io.isPeerSaved($0.via) } == true
    }

    private func ownsReceiver(_ store: LibraryStore, _ context: UUID, _ peer: BluefinDevicePeer) -> Bool {
        owns(store, context) && eligibleReceiver(peer)
    }

    private func renewPending(_ initial: BluefinLibraryJournal, index: Int, identity: MeshIdentity,
                              store: LibraryStore, context: UUID) async throws -> BluefinLibraryJournal {
        var saved = initial
        var item = saved.receivers[index]
        guard item.session == nil, item.deviceId == identity.deviceId, ownsReceiver(store, context, item.peer),
              store.session?.meshSessionId == item.ownerSessionId, !store.requiresNativeReconnect, try io.canBegin() else { return saved }
        let request = try await newRequest()
        let revoke = try await newRequest()
        guard ownsReceiver(store, context, item.peer), store.session?.meshSessionId == item.ownerSessionId else { return saved }
        guard request != item.requestId, revoke != item.revokeRequestId, request != revoke else {
            throw BluefinError.message("The library request could not be renewed.")
        }
        item.requestId = request; item.revokeRequestId = revoke; item.registrationId = nil
        item.shortCode = nil; item.expiresAtUnixMs = nil; item.state = "registering"
        saved.receivers[index] = item
        try persist(saved) // Commit both fresh IDs before any replacement registration.
        status = "Connection saved. Renewing library access…"
        return saved
    }

    /// One serialized durable pass. Exposed internally for the real boundary tests.
    func advance(pairing: BluefinLibraryPairingSnapshot, store: LibraryStore, context: UUID) async throws {
        guard !running, owns(store, context) else { return }
        let startingRequest = lastPairingRequest
        running = true
        problem = nil
        defer { running = false }
        if journal == nil { journal = try io.load() }
        let settled = try await withdrawCancelled(journal ?? .init())
        let resumed = try resumeFirstLibrarySelection(settled, store: store)
        // The other end may still be waiting for our device-link receipt. It dials
        // our library listener. Neither a directory lookup nor a reverse dial to a
        // sleeping peer should block the NAS approval that releases that receipt.
        let scopes = try pairing.handoffRequestId.map { try io.handoffs.pendingScopes(requestId: $0) } ?? []
        var saved = resumed
        if scopes.isEmpty {
            saved = try await advanceLookups(saved, store: store, context: context)
            saved = try await advanceManual(saved, store: store, context: context)
        }
        guard saved.receivers.count <= 64, saved.approvals.count <= 256 else {
            throw BluefinError.message("Too many saved library connections.")
        }
        let accounts: [AccountSession]
        if scopes.count == 1, let current = store.session, let selected = BluefinLibraryIssuerScope(current),
           scopes[0].matches(selected) {
            accounts = [current]
        } else {
            accounts = try io.accounts(store)
        }
        guard owns(store, context) else { return }
        for index in saved.receivers.indices {
            if let session = saved.receivers[index].session,
               accounts.contains(where: { $0.meshSessionId == session.sessionId && $0.userId == session.userId }),
               saved.receivers[index].state != "connected" {
                saved.receivers[index].state = "connected"
                saved.receivers[index].session = nil
                try persist(saved)
                status = "Library ready"; shortCode = nil
            }
        }
        var knownLibraries: [(account: AccountSession, route: BluefinLibraryRoute)] = []
        for account in accounts where account.meshSessionId != nil {
            let route: BluefinLibraryRoute = try decoded(await io.call("meshLibraryLinkRoute", [:], account))
            guard owns(store, context) else { return }
            guard route.userId == account.userId,
                  account.meshServerIdentity == nil || account.meshServerIdentity == MeshServerIdentity.digest(route.serverAddress) else {
                throw BluefinError.message("The library route does not match the original account.")
            }
            knownLibraries.append((account, route))
        }
        let offered = knownLibraries.map(\.route)
        var offers: [BluefinLibraryOffer] = []
        let confirmed = pairing.peers.filter(io.isPeerSaved)
        for known in knownLibraries {
            for peer in try io.handoffs.offeredPeers(confirmed, route: known.route, issuer: known.account) {
                if let index = offers.firstIndex(where: { $0.peer == peer }) {
                    offers[index] = .init(peer: peer, routes: offers[index].routes + [known.route])
                } else { offers.append(.init(peer: peer, routes: [known.route])) }
            }
        }

        saved = try await publishOffer(saved, pairing: pairing, offered: offered, store: store, context: context)
        _ = try await io.call("meshLibraryLinkListen", [
            "pairingSeed": pairing.seed, "peers": try object(pairing.libraryPeers), "offers": try object(offers),
            "confirmedPeers": try object(confirmed),
            "routingLibraries": try object(offered),
        ], nil)
        guard owns(store, context) else { return }

        // A notice may use only the original pairing account and its separately proven recipient key.
        let inbox = try await io.call("meshLibraryLinkStatus", ["pairingSeed": pairing.seed], nil)
        guard owns(store, context), startingRequest == lastPairingRequest else { return }
        // Native status contains only mutually authenticated pins. Keep the
        // introducing link so revoking it also retires its pending referrals.
        var contacts = (saved.contacts ?? []).filter { confirmed.contains($0.via)
            && io.isPeerSaved($0.via) && !pairing.libraryPeers.contains($0.peer) }
        var live: [BluefinDevicePeer] = []
        if case .array = inbox["contacts"] {
            let verified: [BluefinNetworkContact] = try decoded(inbox["contacts"])
            for entry in verified.prefix(16) where confirmed.contains(entry.via) && io.isPeerSaved(entry.via)
                && entry.peer.endpointID.count == 32 && entry.peer.certificateSHA256.count == 32
                && !pairing.libraryPeers.contains(where: { $0.id == entry.peer.id }) {
                if !contacts.contains(where: { $0.peer.id == entry.peer.id }), contacts.count < 16 {
                    contacts.append(entry)
                }
                if contacts.contains(where: { $0.peer == entry.peer }) && !live.contains(entry.peer) {
                    live.append(entry.peer)
                }
            }
        }
        if (saved.contacts ?? []) != contacts { saved.contacts = contacts; try persist(saved) }
        if reachablePeers != live { reachablePeers = live }
        if case .array = inbox["available"] {
            let available: [BluefinLibraryAvailableNotice] = try decoded(inbox["available"])
            for notice in available {
                guard confirmed.contains(notice.peer), io.isPeerSaved(notice.peer),
                      let issuer = knownLibraries.first(where: { $0.route.sameLibrary(as: notice.route) })?.account,
                      owns(store, context, peer: notice.peer),
                      try io.handoffs.available(notice, issuer: issuer) else { continue }
                // The intent completion is durable before the runtime forgets this receipt.
                _ = try await io.call("meshLibraryLinkAcknowledgeAvailability", [
                    "pairingSeed": pairing.seed, "notices": try object([notice]),
                ], nil)
            }
        }
        let notices: [BluefinLibraryNotice] = try decoded(inbox["notices"])
        for notice in notices {
            guard confirmed.contains(notice.peer), io.isPeerSaved(notice.peer),
                  offers.contains(where: { $0.peer == notice.peer && $0.routes.contains(where: { $0.sameLibrary(as: notice.route) }) }),
                  let issuer = knownLibraries.first(where: { $0.route.sameLibrary(as: notice.route) })?.account,
                  let issuerId = issuer.meshSessionId, owns(store, context, peer: notice.peer),
                  try io.handoffs.authorize(notice, issuer: issuer) else { continue }
            if !saved.approvals.contains(where: { $0.notice.registrationId == notice.registrationId }) {
                let id = try await newRequest()
                guard owns(store, context, peer: notice.peer) else { return }
                for index in saved.approvals.indices {
                    let previous = saved.approvals[index]
                    if !previous.approved, previous.issuerSessionId == issuerId,
                       previous.notice.peer == notice.peer, previous.notice.route.sameLibrary(as: notice.route),
                       previous.notice.recipientFingerprint == notice.recipientFingerprint {
                        saved.approvals[index].superseded = true
                    }
                }
                // Keep every issued approval until its exact withdrawal receipt is saved.
                saved.approvals.removeAll { $0.superseded == true && $0.withdrawn == true }
                guard saved.approvals.count < 256 else { throw BluefinError.message("Too many saved library approvals.") }
                saved.approvals.append(.init(notice: notice, requestId: id, issuerSessionId: issuerId))
                try persist(saved)
            }
        }
        for index in saved.approvals.indices {
            let item = saved.approvals[index]
            guard item.superseded != true, item.withdrawn != true, item.acknowledged != true,
                  let issuer = knownLibraries.first(where: {
                      $0.account.meshSessionId == item.issuerSessionId && $0.route.sameLibrary(as: item.notice.route)
                  })?.account,
                  owns(store, context) else { continue }
            // A paused mesh can temporarily hide the peer. Keep the original
            // approval ID for a retry, but never submit it without a saved peer.
            guard confirmed.contains(item.notice.peer), io.isPeerSaved(item.notice.peer),
                  owns(store, context, peer: item.notice.peer) else { continue }
            guard try io.handoffs.authorize(item.notice, issuer: issuer) else {
                saved.approvals[index].superseded = true; try persist(saved); continue
            }
            if !item.approved {
                let receipt = try await io.call("meshDeviceAccessApprove", [
                    "registrationId": item.notice.registrationId, "requestId": item.requestId,
                    "recipientFingerprint": item.notice.recipientFingerprint,
                ], issuer)
                try requireReceipt(receipt, state: "approved", registration: item.notice.registrationId,
                    fingerprint: item.notice.recipientFingerprint)
                // Save the receipt even if an account transition happened while the request was in flight.
                saved.approvals[index].approved = true
                try persist(saved)
            }
            guard owns(store, context, peer: item.notice.peer), io.isPeerSaved(item.notice.peer),
                  try io.handoffs.authorize(item.notice, issuer: issuer) else { return }
            try io.handoffs.approved(item.notice, issuer: issuer)
            _ = try await io.call("meshLibraryLinkAcknowledge", [
                "pairingSeed": pairing.seed, "registrationIds": [item.notice.registrationId],
            ], nil)
            saved.approvals[index].acknowledged = true
            try persist(saved)
        }
        guard owns(store, context) else { return }
        if !scopes.isEmpty, let request = pairing.handoffRequestId {
            if try !io.handoffs.pending(requestId: request) {
                status = "Library access approved. The other device can connect directly."
            }
            return
        }

        // The NAS mailbox remains first even if the intermediary is sleeping.
        let identity = try await io.identity()
        for index in saved.receivers.indices {
            var item = saved.receivers[index]
            guard !["connected", "denied"].contains(item.state),
                  item.deviceId == identity.deviceId, owns(store, context),
                  store.session?.meshSessionId == item.ownerSessionId, !store.requiresNativeReconnect else {
                if !["connected", "denied"].contains(item.state) { status = "Connection saved. Select its original library to continue." }
                continue
            }
            guard ownsReceiver(store, context, item.peer) else {
                item.state = "denied"; saved.receivers[index] = item; try persist(saved)
                status = "Library connection cancelled. The linked device was removed."
                continue
            }
            if item.registrationId == nil {
                status = "Preparing library connection…"
                let result = try await io.call("meshDeviceAccessRegister", [
                    "deviceSeed": identity.deviceSeed, "deviceLabel": MeshInstallationIdentity.deviceLabel,
                    "serverAddress": item.route.serverAddress.foundation, "requestId": item.requestId,
                ], nil)
                guard result["requestId"].string == item.requestId,
                      let id = result["registrationId"].string, MeshServerIdentity.valid(id),
                      let code = result["shortCode"].string else {
                    throw BluefinError.message("The library returned a different connection request.")
                }
                item.registrationId = id; item.shortCode = code; item.state = "pending"
                if case .unsigned(let expires) = result["expiresAtUnixMs"] { item.expiresAtUnixMs = expires }
                if case .integer(let expires) = result["expiresAtUnixMs"], expires > 0 { item.expiresAtUnixMs = UInt64(expires) }
                saved.receivers[index] = item
                try persist(saved)
            }
            shortCode = item.shortCode
            status = "Waiting for library approval"
            let resolved = try await io.call("meshDeviceAccessResolve", [
                "deviceSeed": identity.deviceSeed, "serverAddress": item.route.serverAddress.foundation,
                "requestId": item.requestId, "registrationId": item.registrationId!,
            ], nil)
            guard resolved["requestId"].string == item.requestId,
                  resolved["registrationId"].string == item.registrationId else {
                throw BluefinError.message("The library reply does not match this connection.")
            }
            switch resolved["kind"].string {
            case "pending": break
            case "expired":
                // Expired means pending registration only; expired/revoked grants are Denied.
                item.state = "expired"; saved.receivers[index] = item; try persist(saved)
                saved = try await renewPending(saved, index: index, identity: identity, store: store, context: context)
            case "denied":
                item.state = "denied"; saved.receivers[index] = item; try persist(saved)
                status = "Library access was removed."
            case "approved":
                status = "Connecting to your library…"
                let prepared: MeshSavedSession = try decoded(await io.call("meshDeviceAccessSessionPrepare", [
                    "deviceSeed": identity.deviceSeed, "serverAddress": item.route.serverAddress.foundation,
                    "session": resolved["session"].foundation, "userId": item.route.userId,
                    "revokeRequestId": item.revokeRequestId,
                ], nil))
                guard prepared.deviceId == identity.deviceId, prepared.userId == item.route.userId else {
                    throw BluefinError.message("The approved library belongs to a different device or account.")
                }
                item.session = prepared; item.state = "connecting"
                saved.receivers[index] = item; try persist(saved)
                guard ownsReceiver(store, context, item.peer), store.session?.meshSessionId == item.ownerSessionId else { return }
                try await io.accept(store, prepared, item.route)
                saved = try resumeFirstLibrarySelection(saved, store: store)
                item = saved.receivers[index]
                item.state = "connected"; item.session = nil
                saved.receivers[index] = item; try persist(saved)
                status = "Library ready"; shortCode = nil
            default: throw BluefinError.message("The library returned an unknown connection state.")
            }
        }
        guard owns(store, context) else { return }

        // Resolve saved NAS registrations before polling a sleeping phone.
        // Contacts never enter the outgoing offer/approval lists above.
        let pending = saved.receivers.filter { !["connected", "denied"].contains($0.state) }.map(\.peer)
        let targets = pending + live + pairing.libraryPeers + contacts.map(\.peer)
        var visited = Set<String>()
        for peer in targets where visited.insert(peer.id).inserted {
            // A pairing that arrived during an older sweep needs a fresh snapshot.
            guard startingRequest == lastPairingRequest else { return }
            guard ownsReceiver(store, context, peer) else { continue }
            let route = pairing.routes.first { $0.peer == peer }
            let address = BluefinMeshAddress(endpoint_id: peer.endpointID,
                server_certificate_sha256: peer.certificateSHA256, service: "bluefin/library-link/1",
                relay_urls: route?.relay_urls.isEmpty == false ? route!.relay_urls : BluefinMeshRoute.approvedRelays,
                direct_addresses: route?.direct_addresses ?? [])
            let registrations = saved.receivers.filter {
                $0.peer == peer && $0.registrationId != nil && !["connected", "expired", "denied"].contains($0.state)
            }.map { ["routeId": $0.route.routeId, "requestId": $0.requestId, "registrationId": $0.registrationId!] }
            let available = (saved.available ?? []).filter { receipt in
                receipt.peer == peer && receipt.deviceId == identity.deviceId &&
                    knownLibraries.contains(where: { $0.account.meshSessionId == receipt.ownerSessionId && $0.route.sameLibrary(as: receipt.route) })
            }
            let result: MeshJSON
            do {
                let discovery = try await discover([
                    "pairingSeed": pairing.seed, "peer": try object(peer), "peerAddress": try object(address),
                    "deviceSeed": identity.deviceSeed, "registrations": [], "availableRoutes": [],
                ])
                guard startingRequest == lastPairingRequest, ownsReceiver(store, context, peer) else { return }
                let currentRoutes: [BluefinLibraryRoute] = try decoded(discovery["routes"])
                let active = Set(currentRoutes.map(\.routeId))
                let currentRegistrations = registrations.filter { active.contains($0["routeId"]!) }
                let currentAvailable = available.filter { active.contains($0.route.routeId) }.map { $0.route.routeId }
                if currentRegistrations.isEmpty && currentAvailable.isEmpty { result = discovery }
                else {
                    result = try await io.call("meshLibraryLinkExchange", [
                        "pairingSeed": pairing.seed, "peer": try object(peer), "peerAddress": try object(address),
                        "deviceSeed": identity.deviceSeed, "registrations": currentRegistrations,
                        "availableRoutes": currentAvailable,
                    ], nil)
                }
            } catch {
                guard startingRequest == lastPairingRequest else { return }
                if hasPendingWork { problem = "Waiting for a linked device. Saved library connections continue directly." }
                continue
            }
            guard ownsReceiver(store, context, peer) else { return }
            if var receipts = saved.available {
                var changed = false
                for index in receipts.indices where !receipts[index].sent &&
                    available.contains(where: { $0.peer == receipts[index].peer && $0.route.sameLibrary(as: receipts[index].route) }) {
                    receipts[index].sent = true; changed = true
                }
                if changed { saved.available = receipts; try persist(saved) }
            }
            let routes: [BluefinLibraryRoute] = try decoded(result["routes"])
            for remote in routes {
                guard let existing = knownLibraries.first(where: { $0.route.sameLibrary(as: remote) }),
                      let existingId = existing.account.meshSessionId else { continue }
                if (saved.available ?? []).contains(where: { $0.peer == peer && $0.ownerSessionId == existingId && $0.route.sameLibrary(as: remote) }) { continue }
                _ = try await io.call("libraries", [:], existing.account)
                guard ownsReceiver(store, context, peer) else { return }
                var receipts = saved.available ?? []
                guard receipts.count < 256 else { throw BluefinError.message("Too many saved library receipts.") }
                receipts.append(.init(peer: peer, route: remote, deviceId: identity.deviceId, ownerSessionId: existingId))
                saved.available = receipts; try persist(saved)
                status = "Library verified. Finishing the device connection…"
            }

            let before = saved.receivers.count
            if !store.requiresNativeReconnect, try io.canBegin() {
                let receiverOwner = store.session?.meshSessionId
                for route in routes where !saved.receivers.contains(where: { $0.route.sameLibrary(as: route) }) &&
                    !knownLibraries.contains(where: { $0.route.sameLibrary(as: route) }) {
                    let request = try await newRequest()
                    let revoke = try await newRequest()
                    guard ownsReceiver(store, context, peer), store.session?.meshSessionId == receiverOwner else { return }
                    saved.receivers.append(.init(peer: peer, route: route, requestId: request,
                        revokeRequestId: revoke, deviceId: identity.deviceId, ownerSessionId: receiverOwner))
                    try persist(saved)
                }
            }
            if saved.receivers.count > before { return }
        }
    }

}

private enum BluefinLibraryVault {
    private static var query: [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: "mov.bluefin.app.library-links",
         kSecAttrAccount as String: "current", kSecAttrSynchronizable as String: false]
    }
    static func load() throws -> BluefinLibraryJournal {
        var request = query
        request[kSecReturnData as String] = true; request[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(request as CFDictionary, &result)
        if status == errSecItemNotFound { return .init() }
        guard status == errSecSuccess, let data = result as? Data, data.count <= 256 * 1024 + BluefinCredentialProtection.overhead else {
            throw BluefinError.message("Unlock your device to resume the library connection.")
        }
        return try JSONDecoder().decode(BluefinLibraryJournal.self, from:
            BluefinCredentialProtection.open(data, query: query, limit: 256 * 1024))
    }
    static func save(_ journal: BluefinLibraryJournal) throws {
        let clear = try JSONEncoder().encode(journal)
        guard clear.count <= 256 * 1024 else { throw BluefinError.message("The saved library connections are too large.") }
        let data = try BluefinCredentialProtection.protect(clear, query: query)
        var status = SecItemUpdate(query as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        if status == errSecItemNotFound {
            var request = query; request[kSecValueData as String] = data
            request[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            status = SecItemAdd(request as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw BluefinError.message("The library connection could not be saved.") }
    }
}
