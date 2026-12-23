import Foundation
import CryptoKit
import Security

struct BluefinLibraryIssuerScope: Codable, Equatable, Hashable {
    let sessionId: String
    let server: String
    let userId: String
    let deviceId: String
    // Older protected journals bind their route separately.
    let serverIdentity: String?

    init?(_ session: AccountSession?) {
        guard let session, let id = session.meshSessionId, !id.isEmpty,
              session.token.isEmpty, !session.allowHttp,
              !session.deviceId.isEmpty, !session.userId.isEmpty else { return nil }
        sessionId = id; server = session.server; userId = session.userId; deviceId = session.deviceId
        serverIdentity = session.meshServerIdentity
    }

    /// A new Connect action covers only the library selected on this screen.
    /// Never infer authority from other saved accounts or the worker's last bound store.
    @MainActor static func selected(in store: LibraryStore) throws -> [Self] {
        guard !store.preview, !store.signingOut else { throw CancellationError() }
        guard let selected = store.session else { return [] }
        guard let scope = Self(selected), scope.serverIdentity.map(MeshServerIdentity.valid) == true else {
            throw BluefinError.message("Reconnect this library with Bluefin Connect before sharing access.")
        }
        return [scope]
    }

    func matches(_ current: Self) -> Bool {
        sessionId == current.sessionId && server == current.server &&
            userId == current.userId && deviceId == current.deviceId &&
            (serverIdentity == nil || serverIdentity == current.serverIdentity)
    }
}

struct BluefinLibraryHandoffIntent: Codable {
    let requestId: String
    let issuer: BluefinLibraryIssuerScope?
    var peer: BluefinDevicePeer?
    var route: BluefinLibraryRoute?
    var recipientFingerprint: String?
    var approvedRegistrationId: String?
    var alreadyAvailable: Bool?
    var cancelled = false
    var withdrawalSettled: Bool?
}

/// Kept separate from the network worker so a pairing receipt never waits on its network lock.
@MainActor final class BluefinLibraryHandoffs {
    static let shared = BluefinLibraryHandoffs()
    private let read: () throws -> [BluefinLibraryHandoffIntent]
    private let write: ([BluefinLibraryHandoffIntent]) throws -> Void
    private let savedWork: () -> Void

    init(read: @escaping () throws -> [BluefinLibraryHandoffIntent] = { try BluefinLibraryHandoffVault.load() },
         write: @escaping ([BluefinLibraryHandoffIntent]) throws -> Void = { try BluefinLibraryHandoffVault.save($0) },
         savedWork: (() -> Void)? = nil) {
        self.read = read; self.write = write
        self.savedWork = savedWork ?? { BluefinConnectBackground.schedule() }
    }
    private func save(_ values: [BluefinLibraryHandoffIntent]) throws {
        guard values.count <= 256 else { throw BluefinError.message("Too many saved library handoffs.") }
        try write(values); savedWork()
    }
    // A preference belongs to one enrolled library, never to the device
    // globally. Only its digest is used as a settings key. Actual grants
    // live in the protected handoff journal and keep all withdrawal rules.
    private func preference(_ scope: BluefinLibraryIssuerScope) -> String {
        let data = Data([scope.sessionId, scope.serverIdentity ?? "", scope.userId, scope.deviceId]
            .joined(separator: "|").utf8)
        return "Bluefin.autoShare." + Data(SHA256.hash(data: data)).base64EncodedString()
    }

    func automatic(_ scope: BluefinLibraryIssuerScope) -> Bool {
        UserDefaults.standard.bool(forKey: preference(scope))
    }

    func setAutomatic(_ enabled: Bool, scope: BluefinLibraryIssuerScope, peers: [BluefinDevicePeer]) throws {
        if enabled { try share(scope, with: peers, automatic: true) }
        UserDefaults.standard.set(enabled, forKey: preference(scope))
    }

    func hasGrant(_ scope: BluefinLibraryIssuerScope, peer: BluefinDevicePeer) throws -> Bool {
        try read().contains { matches($0, peer: peer, issuer: scope) }
    }

    func share(_ scope: BluefinLibraryIssuerScope, with peers: [BluefinDevicePeer], automatic: Bool) throws {
        var values = try read()
        let initialCount = values.count
        for peer in peers {
            guard !values.contains(where: {
                $0.peer == peer && $0.issuer?.matches(scope) == true && (automatic || !$0.cancelled)
            }) else { continue }
            values.append(.init(requestId: UUID().uuidString, issuer: scope, peer: peer))
        }
        if initialCount != values.count { try save(values) }
    }

    func begin(_ requestId: String, issuer: AccountSession?) throws {
        try begin(requestId, scopes: BluefinLibraryIssuerScope(issuer).map { [$0] } ?? [])
    }
    func begin(_ requestId: String, scopes: [BluefinLibraryIssuerScope]) throws {
        var values = try read()
        guard !values.contains(where: { $0.requestId == requestId }) else { return }
        let original = Array(Set(scopes))
        guard original.count <= 32 else { throw BluefinError.message("Too many libraries in this connection.") }
        if original.isEmpty { values.append(.init(requestId: requestId, issuer: nil)) }
        else { values += original.map { .init(requestId: requestId, issuer: $0) } }
        try save(values)
    }
    func peerSaved(_ peer: BluefinDevicePeer, requestId: String) throws {
        var values = try read(); var changed = false
        // A pre-upgrade request has no implied authority from today's account.
        for index in values.indices where values[index].requestId == requestId {
            if let previous = values[index].peer {
                guard previous == peer else { throw BluefinError.message("The library handoff peer changed.") }
            } else { values[index].peer = peer; changed = true }
        }
        if changed { try save(values) }
    }
    func pending(requestId: String? = nil) throws -> Bool {
        try read().contains {
            (requestId == nil || $0.requestId == requestId) && (requestId != nil || $0.peer != nil) && !$0.cancelled &&
                $0.issuer != nil && $0.approvedRegistrationId == nil && $0.alreadyAvailable != true
        }
    }
    func pendingScopes(requestId: String) throws -> [BluefinLibraryIssuerScope] {
        try read().filter {
            $0.requestId == requestId && $0.peer != nil && !$0.cancelled &&
                $0.approvedRegistrationId == nil && $0.alreadyAvailable != true
        }.compactMap(\.issuer)
    }
    func cancel(requestId: String) throws { try cancel { $0.requestId == requestId } }
    func cancel(peer: BluefinDevicePeer) throws { try cancel { $0.peer == peer } }
    private func cancel(_ matches: (BluefinLibraryHandoffIntent) -> Bool) throws {
        var values = try read()
        var changed = false
        for index in values.indices where matches(values[index]) && !values[index].cancelled {
            values[index].cancelled = true; changed = true
        }
        if changed { try save(values) }
    }
    func cancelPending(issuer: String) throws {
        try cancel { $0.issuer?.sessionId == issuer && $0.approvedRegistrationId == nil && $0.alreadyAvailable != true }
    }
    func withdrawalScopes() throws -> [BluefinLibraryIssuerScope] {
        Array(Set(try read().filter { $0.cancelled && $0.withdrawalSettled != true && $0.peer != nil }
            .compactMap(\.issuer)))
    }
    func shouldWithdraw(_ notice: BluefinLibraryNotice, scope: BluefinLibraryIssuerScope) throws -> Bool {
        try read().contains {
            $0.cancelled && $0.issuer == scope && $0.peer == notice.peer &&
                $0.route?.sameLibrary(as: notice.route) == true &&
                ($0.recipientFingerprint == nil || $0.recipientFingerprint == notice.recipientFingerprint)
        }
    }
    func settledWithdrawal(_ scope: BluefinLibraryIssuerScope) throws {
        var values = try read(); var changed = false
        for index in values.indices where values[index].cancelled && values[index].issuer == scope && values[index].withdrawalSettled != true {
            values[index].withdrawalSettled = true; changed = true
        }
        if changed { try save(values) }
    }

    private func matches(_ value: BluefinLibraryHandoffIntent, peer: BluefinDevicePeer,
                         issuer: BluefinLibraryIssuerScope) -> Bool {
        !value.cancelled && value.peer == peer && value.issuer?.matches(issuer) == true
    }
    func offeredPeers(_ peers: [BluefinDevicePeer], route: BluefinLibraryRoute,
                      issuer: AccountSession) throws -> [BluefinDevicePeer] {
        guard let scope = BluefinLibraryIssuerScope(issuer), route.userId == scope.userId,
              scope.serverIdentity == nil || scope.serverIdentity == MeshServerIdentity.digest(route.serverAddress) else { return [] }
        var values = try read()
        var changed = false
        let allowed = peers.filter { peer in
            var found = false
            for index in values.indices where matches(values[index], peer: peer, issuer: scope) {
                guard values[index].approvedRegistrationId == nil, values[index].alreadyAvailable != true else { continue }
                if let saved = values[index].route, !saved.sameLibrary(as: route) { continue }
                if values[index].route == nil { values[index].route = route; changed = true }
                found = true
            }
            return found
        }
        if changed { try save(values) }
        return allowed
    }
    /// Bind the independently verified enrollment key before sending account approval.
    /// A consumed intent cannot silently create a replacement session after revocation.
    func authorize(_ notice: BluefinLibraryNotice, issuer: AccountSession) throws -> Bool {
        guard let scope = BluefinLibraryIssuerScope(issuer),
              [notice.registrationId, notice.requestId, notice.recipientFingerprint].allSatisfy({
                  MeshServerIdentity.valid($0) && $0.contains(where: { $0 != "0" })
              }) else { return false }
        var values = try read()
        var changed = false
        var allowed = false
        for index in values.indices where matches(values[index], peer: notice.peer, issuer: scope) {
            guard values[index].alreadyAvailable != true, values[index].route?.sameLibrary(as: notice.route) == true,
                  values[index].recipientFingerprint == nil || values[index].recipientFingerprint == notice.recipientFingerprint,
                  values[index].approvedRegistrationId == nil || values[index].approvedRegistrationId == notice.registrationId else { continue }
            if values[index].recipientFingerprint == nil {
                values[index].recipientFingerprint = notice.recipientFingerprint; changed = true
            }
            allowed = true
        }
        if changed { try save(values) }
        return allowed
    }
    /// This signed receipt grants no access. It only completes this original route's intent.
    func available(_ notice: BluefinLibraryAvailableNotice, issuer: AccountSession) throws -> Bool {
        guard let scope = BluefinLibraryIssuerScope(issuer), MeshServerIdentity.valid(notice.recipientFingerprint) else { return false }
        var values = try read()
        var matched = false
        var changed = false
        for index in values.indices where matches(values[index], peer: notice.peer, issuer: scope) {
            guard values[index].route?.sameLibrary(as: notice.route) == true,
                  values[index].recipientFingerprint == nil || values[index].recipientFingerprint == notice.recipientFingerprint else { continue }
            matched = true
            if values[index].alreadyAvailable != true {
                values[index].recipientFingerprint = notice.recipientFingerprint
                values[index].alreadyAvailable = true; changed = true
            }
        }
        if changed { try save(values) }
        return matched
    }

    func approved(_ notice: BluefinLibraryNotice, issuer: AccountSession) throws {
        guard let scope = BluefinLibraryIssuerScope(issuer) else { return }
        var values = try read()
        var changed = false
        for index in values.indices where matches(values[index], peer: notice.peer, issuer: scope) {
            guard values[index].route?.sameLibrary(as: notice.route) == true,
                  values[index].recipientFingerprint == notice.recipientFingerprint,
                  values[index].approvedRegistrationId == nil else { continue }
            values[index].approvedRegistrationId = notice.registrationId; changed = true
        }
        if changed { try save(values) }
    }
}

private enum BluefinLibraryHandoffVault {
    private static var query: [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: BluefinKeychainServices.service("library-handoffs"),
         kSecAttrAccount as String: "current", kSecAttrSynchronizable as String: false]
    }
    static func load() throws -> [BluefinLibraryHandoffIntent] {
        var request = query
        request[kSecReturnData as String] = true; request[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(request as CFDictionary, &result)
        if status == errSecItemNotFound { return [] }
        guard status == errSecSuccess, let data = result as? Data, data.count <= 256 * 1024 else {
            throw BluefinError.message("Unlock your device to continue its saved library handoff.")
        }
        let values = try JSONDecoder().decode([BluefinLibraryHandoffIntent].self, from: data)
        guard values.count <= 256 else { throw BluefinError.message("The saved library handoffs are invalid.") }
        return values
    }
    static func save(_ values: [BluefinLibraryHandoffIntent]) throws {
        let data = try JSONEncoder().encode(values)
        guard data.count <= 256 * 1024 else { throw BluefinError.message("Too many saved library handoffs.") }
        var status = SecItemUpdate(query as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        if status == errSecItemNotFound {
            var request = query; request[kSecValueData as String] = data
            request[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            status = SecItemAdd(request as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw BluefinError.message("The library handoff could not be saved.") }
    }
}
