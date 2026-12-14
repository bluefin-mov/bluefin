import Foundation
import Security
import Combine

struct BluefinLibraryRoute: Codable, Sendable, Equatable {
    let routeId: String
    let serverAddress: MeshJSON
    let userId: String
    let label: String
}
struct BluefinLibraryNotice: Codable, Sendable, Equatable {
    let peer: BluefinDevicePeer
    let route: BluefinLibraryRoute
    let requestId: String
    let registrationId: String
    let recipientFingerprint: String
}
struct BluefinLibraryReceiver: Codable {
    let peer: BluefinDevicePeer
    let route: BluefinLibraryRoute
    let requestId: String
    let revokeRequestId: String
    let deviceId: String
    var registrationId: String?
    var shortCode: String?
    var expiresAtUnixMs: UInt64?
    var state = "registering"
    var session: MeshSavedSession?
}
struct BluefinLibraryApproval: Codable {
    let notice: BluefinLibraryNotice
    let requestId: String
    let issuerSessionId: String
    var approved = false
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
    static func normalized(_ input: String) -> String? {
        guard input.utf8.count <= 32, input.unicodeScalars.allSatisfy({ $0.isASCII }) else { return nil }
        let value = input.uppercased().filter { !$0.isWhitespace && $0 != "-" }
            .map { $0 == "O" ? Character("0") : ($0 == "I" || $0 == "L" ? Character("1") : $0) }
        guard value.count == 8, value.allSatisfy({ "0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains($0) }) else { return nil }
        return String(value)
    }
}

struct BluefinConnectLookup: Codable {
    let shortCode: String
    let requestId: String
    let deviceId: String
    let serverAddress: MeshJSON
    let issuerSessionId: String?
    var state = "pending"
    var code: String?
    var peer: BluefinDevicePeer?
}
struct BluefinConnectOffer: Codable {
    let requestId: String
    let handle: String
    let code: String
    let issuerSessionId: String
    var shortCode: String?
    var offerId: String?
}

struct BluefinLibraryJournal: Codable {
    var lookups: [BluefinConnectLookup]? = nil
    var offers: [BluefinConnectOffer]? = nil
    var manual: [BluefinLibraryManualApproval]? = nil
    var receivers: [BluefinLibraryReceiver] = []
    var approvals: [BluefinLibraryApproval] = []
}
struct BluefinLibraryPairingSnapshot {
    let seed: String
    let peers: [BluefinDevicePeer]
    let routes: [BluefinMeshRoute]
    var invitation: MeshIssuedInvite? = nil
}

@MainActor struct BluefinLibraryLinkIO {
    var load: () throws -> BluefinLibraryJournal = { try BluefinLibraryVault.load() }
    var save: (BluefinLibraryJournal) throws -> Void = { try BluefinLibraryVault.save($0) }
    var identity: () async throws -> MeshIdentity = { try await MeshInstallationIdentity.get() }
    var isPeerSaved: (BluefinDevicePeer) -> Bool = {
        BluefinDeviceLinks.shared.libraryLinkSnapshot()?.peers.contains($0) == true
    }
    var canBegin: () throws -> Bool = { try MeshPendingVault.load() == nil }
    var directory: () throws -> MeshJSON? = {
        guard let raw = Bundle.main.object(forInfoDictionaryKey: "BluefinConnectDirectory") as? String,
              !raw.isEmpty else { return nil }
        guard raw.utf8.count <= 8192, let data = raw.data(using: .utf8),
              let value = try JSONSerialization.jsonObject(with: data) as? [String: Any],
              Set(value.keys) == Set(["version", "serverAddress"]), value["version"] as? Int == 1,
              let address = value["serverAddress"] else {
            throw BluefinError.message("The configured Connect directory is invalid.")
        }
        let server = try MeshJSON.from(address)
        guard MeshServerIdentity.digest(server) != nil else {
            throw BluefinError.message("The Connect directory needs a valid pinned server identity.")
        }
        return server
    }
    var receivePeer: (String, BluefinDevicePeer) async throws -> Bool = { code, peer in
        if BluefinDeviceLinks.shared.libraryLinkSnapshot()?.peers.contains(peer) == true { return true }
        try await BluefinDeviceLinks.shared.receive(code)
        return BluefinDeviceLinks.shared.libraryLinkSnapshot()?.peers.contains(peer) == true
    }
    var savedWork: () -> Void = { BluefinConnectBackground.schedule() }
    var call: (String, [String: Any], AccountSession?) async throws -> MeshJSON = {
        try await RustBridge.call($0, session: $2, fields: $1)
    }
    var accept: (LibraryStore, MeshSavedSession) async throws -> Void = {
        try await $0.acceptMeshSession($1, username: "Your account")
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
    private let io: BluefinLibraryLinkIO
    private let automaticallyRecover: Bool
    private let recovery = BluefinConnectRecovery(wait: {
        try await Task.sleep(nanoseconds: max($0, 5) * 1_000_000_000)
    })
    private weak var store: LibraryStore?
    private var journal: BluefinLibraryJournal?
    private var running = false

    var hasPendingWork: Bool {
        guard let saved = journal ?? (try? io.load()) else { return false }
        return saved.receivers.contains { !["connected", "expired", "denied"].contains($0.state) } ||
            saved.approvals.contains { !$0.approved } || (saved.manual ?? []).contains { !$0.approved } ||
            (saved.lookups ?? []).contains { !["connected", "not_found"].contains($0.state) }
    }

    func performBackgroundPass(store: LibraryStore) async throws {
        recovery.cancel()
        while running { try await Task.sleep(nanoseconds: 100_000_000) }
        if let pairing = BluefinDeviceLinks.shared.libraryLinkSnapshot(),
           !pairing.peers.isEmpty || pairing.invitation != nil {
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
               !current.peers.isEmpty || current.invitation != nil {
                try await self.advance(pairing: current, store: store, context: context)
                return true
            }
            try await self.advanceManualOnly(store: store, context: context)
            return self.hasPendingWork
        }, failed: { [weak self] _ in
            self?.problem = "Connection saved. Bluefin will retry when the devices or library are reachable."
        })
    }

    func approveShortCode(_ raw: String, store: LibraryStore) async throws {
        guard let code = BluefinShortCode.normalized(raw), !store.preview, !store.signingOut else {
            throw BluefinError.message("Enter the eight-character connection code.")
        }
        while running { try await Task.sleep(nanoseconds: 100_000_000) }
        running = true
        defer { running = false; bind(store) }
        var saved = try journal ?? io.load()
        if let directory = try io.directory() {
            let issuerId = store.session?.meshSessionId
            if !(saved.lookups ?? []).contains(where: { $0.shortCode == code && $0.state != "not_found" }) {
                let request = try await newRequest()
                let identity = try await io.identity()
                guard store.session?.meshSessionId == issuerId, !store.signingOut else { throw CancellationError() }
                var lookups = saved.lookups ?? []
                guard lookups.count < 64 else { throw BluefinError.message("Too many saved connection requests.") }
                lookups.append(.init(shortCode: code, requestId: request, deviceId: identity.deviceId,
                    serverAddress: directory, issuerSessionId: issuerId))
                saved.lookups = lookups; try persist(saved)
            }
            status = "Finding your device…"
            return
        }
        guard let issuer = store.session, let issuerId = issuer.meshSessionId else {
            throw BluefinError.message("Scan the QR code or open the invitation link to connect this device.")
        }
        if !(saved.manual ?? []).contains(where: { $0.shortCode == code && $0.issuerSessionId == issuerId }) {
            let request = try await newRequest()
            guard store.session == issuer, !store.signingOut else { throw CancellationError() }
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
        let saved = try await advanceLookups(journal ?? io.load(), store: store, context: context)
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
                    if let issuer = store.session?.meshSessionId, issuer == lookups[index].issuerSessionId {
                        var manual = saved.manual ?? []
                        manual.append(.init(shortCode: lookups[index].shortCode,
                            requestId: lookups[index].requestId, issuerSessionId: issuer))
                        saved.manual = manual
                    } else { status = "This code is unavailable. Ask for a new code or scan its QR." }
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
            else { connected = try await io.receivePeer(code, peer) }
            if connected {
                lookups[index].state = "connected"; saved.lookups = lookups; try persist(saved)
                status = "Devices linked. Connecting shared libraries…"
            }
        }
        return saved
    }

    private func publishOffer(_ initial: BluefinLibraryJournal, pairing: BluefinLibraryPairingSnapshot,
                              offered: [BluefinLibraryRoute], store: LibraryStore, context: UUID) async throws -> BluefinLibraryJournal {
        guard let invite = pairing.invitation else { pairingCode = nil; pairingCodeHandle = nil; return initial }
        guard let directory = try io.directory(), let issuer = store.session, let issuerId = issuer.meshSessionId,
              let route = offered.first, MeshServerIdentity.digest(directory) == MeshServerIdentity.digest(route.serverAddress),
              MeshServerIdentity.digest(directory) != nil else { return initial }
        var saved = initial
        var offers = saved.offers ?? []
        if !offers.contains(where: { $0.handle == invite.handle && $0.issuerSessionId == issuerId }) {
            let request = try await newRequest()
            guard owns(store, context), store.session == issuer else { return saved }
            // Only the current protected invitation remains eligible for publication.
            offers = [.init(requestId: request, handle: invite.handle, code: invite.code, issuerSessionId: issuerId)]
            saved.offers = offers; try persist(saved)
        }
        guard let index = offers.firstIndex(where: { $0.handle == invite.handle && $0.issuerSessionId == issuerId }) else { return saved }
        if offers[index].shortCode == nil {
            let result = try await io.call("meshConnectOfferPublish", [
                "requestId": offers[index].requestId, "invitation": offers[index].code,
            ], issuer)
            guard result["requestId"].string == offers[index].requestId,
                  let raw = result["shortCode"].string, let code = BluefinShortCode.normalized(raw),
                  let offerId = result["offerId"].string else { throw BluefinError.message("The short connection code is invalid.") }
            offers[index].shortCode = String(code.prefix(4)) + "-" + String(code.suffix(4))
            offers[index].offerId = offerId; saved.offers = offers; try persist(saved)
        }
        if owns(store, context), store.session == issuer {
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
            _ = try await io.call("meshDeviceAccessApprove", [
                "requestId": manual[index].requestId, "registrationId": manual[index].registrationId!,
                "recipientFingerprint": manual[index].recipientFingerprint!,
            ], issuer)
            manual[index].approved = true; saved.manual = manual; try persist(saved)
            status = "Library access approved. The other device will connect automatically."
        }
        return saved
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

    private func owns(_ store: LibraryStore, _ context: UUID, peer: BluefinDevicePeer? = nil) -> Bool {
        guard store.accountContext == context, !store.signingOut, !store.preview else { return false }
        guard let peer else { return true }
        return io.isPeerSaved(peer)
    }

    /// One serialized durable pass. Exposed internally for the real boundary tests.
    func advance(pairing: BluefinLibraryPairingSnapshot, store: LibraryStore, context: UUID) async throws {
        guard !running, owns(store, context) else { return }
        running = true
        problem = nil
        defer { running = false }
        if journal == nil { journal = try io.load() }
        var saved = try await advanceLookups(journal ?? .init(), store: store, context: context)
        saved = try await advanceManual(saved, store: store, context: context)
        guard saved.receivers.count <= 64, saved.approvals.count <= 256 else {
            throw BluefinError.message("Too many saved library connections.")
        }
        let identity = try await io.identity()
        guard owns(store, context) else { return }
        for index in saved.receivers.indices {
            if let session = saved.receivers[index].session,
               store.session?.meshSessionId == session.sessionId,
               store.session?.userId == session.userId,
               saved.receivers[index].state != "connected" {
                saved.receivers[index].state = "connected"
                saved.receivers[index].session = nil
                try persist(saved)
                status = "Connected to your library"; shortCode = nil
            }
        }
        var offered: [BluefinLibraryRoute] = []
        let issuer = store.session
        if let issuer, issuer.meshSessionId != nil {
            let route: BluefinLibraryRoute = try decoded(await io.call("meshLibraryLinkRoute", [:], issuer))
            guard owns(store, context), store.session == issuer else { return }
            offered = [route]
        }

        saved = try await publishOffer(saved, pairing: pairing, offered: offered, store: store, context: context)
        _ = try await io.call("meshLibraryLinkListen", [
            "pairingSeed": pairing.seed, "peers": try object(pairing.peers),
            "routes": try object(offered), "notices": [],
        ], nil)
        guard owns(store, context) else { return }

        // Receive saved peer requests and commit the exact issuer before approving at the NAS.
        let inbox = try await io.call("meshLibraryLinkStatus", ["pairingSeed": pairing.seed], nil)
        let notices: [BluefinLibraryNotice] = try decoded(inbox["notices"])
        for notice in notices {
            guard pairing.peers.contains(notice.peer), offered.contains(notice.route),
                  let issuer, let issuerId = issuer.meshSessionId,
                  owns(store, context, peer: notice.peer), store.session == issuer else { continue }
            if !saved.approvals.contains(where: { $0.notice.registrationId == notice.registrationId }) {
                let id = try await newRequest()
                guard owns(store, context, peer: notice.peer), store.session == issuer else { return }
                saved.approvals.append(.init(notice: notice, requestId: id, issuerSessionId: issuerId))
                try persist(saved)
            }
        }
        for index in saved.approvals.indices {
            let item = saved.approvals[index]
            guard let issuer, issuer.meshSessionId == item.issuerSessionId,
                  offered.contains(item.notice.route), pairing.peers.contains(item.notice.peer),
                  owns(store, context, peer: item.notice.peer), store.session == issuer else { continue }
            if !item.approved {
                _ = try await io.call("meshDeviceAccessApprove", [
                    "registrationId": item.notice.registrationId,
                    "requestId": item.requestId,
                    "recipientFingerprint": item.notice.recipientFingerprint,
                ], issuer)
                // An account switch cannot discard the receipt for an already sent approval.
                saved.approvals[index].approved = true
                try persist(saved)
            }
            _ = try await io.call("meshLibraryLinkAcknowledge", [
                "pairingSeed": pairing.seed, "registrationIds": [item.notice.registrationId],
            ], nil)
        }
        guard owns(store, context) else { return }

        // Register, poll and enroll independently of the phone and the presentation.
        for index in saved.receivers.indices {
            var item = saved.receivers[index]
            guard !["connected", "expired", "denied"].contains(item.state),
                  item.deviceId == identity.deviceId, owns(store, context),
                  store.session == nil, !store.requiresNativeReconnect else { continue }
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
            case "expired", "denied":
                item.state = resolved["kind"].string!
                saved.receivers[index] = item; try persist(saved)
                status = item.state == "expired" ? "Library connection expired" : "Library connection declined"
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
                guard owns(store, context), store.session == nil else { return }
                try await io.accept(store, prepared)
                item.state = "connected"; item.session = nil
                saved.receivers[index] = item; try persist(saved)
                status = "Connected to your library"; shortCode = nil
            default: throw BluefinError.message("The library returned an unknown connection state.")
            }
        }
        guard owns(store, context) else { return }

        for peer in pairing.peers {
            guard owns(store, context, peer: peer) else { continue }
            let route = pairing.routes.first { $0.peer == peer }
            let address = BluefinMeshAddress(endpoint_id: peer.endpointID,
                server_certificate_sha256: peer.certificateSHA256, service: "bluefin/library-link/1",
                relay_urls: route?.relay_urls.isEmpty == false ? route!.relay_urls : BluefinMeshRoute.approvedRelays,
                direct_addresses: route?.direct_addresses ?? [])
            let registrations = saved.receivers.filter {
                $0.peer == peer && $0.registrationId != nil && !["connected", "expired", "denied"].contains($0.state)
            }.map { ["routeId": $0.route.routeId, "requestId": $0.requestId, "registrationId": $0.registrationId!] }
            let result: MeshJSON
            do {
                result = try await io.call("meshLibraryLinkExchange", [
                    "pairingSeed": pairing.seed, "peer": try object(peer), "peerAddress": try object(address),
                    "deviceSeed": identity.deviceSeed, "registrations": registrations,
                ], nil)
            } catch {
                // A sleeping phone cannot block polling a request already stored on the NAS.
                if hasPendingWork { problem = "Waiting for a linked device. Saved library connections continue directly." }
                continue
            }
            guard owns(store, context, peer: peer) else { return }
            let routes: [BluefinLibraryRoute] = try decoded(result["routes"])
            if store.session == nil, !store.requiresNativeReconnect, try io.canBegin() {
                for route in routes where !saved.receivers.contains(where: { $0.route.routeId == route.routeId }) {
                    let request = try await newRequest()
                    let revoke = try await newRequest()
                    guard owns(store, context, peer: peer), store.session == nil else { return }
                    saved.receivers.append(.init(peer: peer, route: route, requestId: request,
                        revokeRequestId: revoke, deviceId: identity.deviceId))
                    try persist(saved)
                }
            }
        }

    }
}

private enum BluefinLibraryVault {
    private static var query: [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: "org.glopyglerky.bluefin.library-links",
         kSecAttrAccount as String: "current", kSecAttrSynchronizable as String: false]
    }
    static func load() throws -> BluefinLibraryJournal {
        var request = query
        request[kSecReturnData as String] = true; request[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(request as CFDictionary, &result)
        if status == errSecItemNotFound { return .init() }
        guard status == errSecSuccess, let data = result as? Data, data.count <= 256 * 1024 else {
            throw BluefinError.message("Unlock your device to resume the library connection.")
        }
        return try JSONDecoder().decode(BluefinLibraryJournal.self, from: data)
    }
    static func save(_ journal: BluefinLibraryJournal) throws {
        let data = try JSONEncoder().encode(journal)
        guard data.count <= 256 * 1024 else { throw BluefinError.message("The saved library connections are too large.") }
        var status = SecItemUpdate(query as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        if status == errSecItemNotFound {
            var request = query; request[kSecValueData as String] = data
            request[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            status = SecItemAdd(request as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw BluefinError.message("The library connection could not be saved.") }
    }
}
