import Foundation
import Security

struct BluefinLibraryIssuerScope: Codable, Equatable {
    let sessionId: String
    let server: String
    let userId: String
    let deviceId: String

    init?(_ session: AccountSession?) {
        guard let session, let id = session.meshSessionId else { return nil }
        sessionId = id; server = session.server; userId = session.userId; deviceId = session.deviceId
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
    func begin(_ requestId: String, issuer: AccountSession?) throws {
        var values = try read()
        guard !values.contains(where: { $0.requestId == requestId }) else { return }
        values.append(.init(requestId: requestId, issuer: BluefinLibraryIssuerScope(issuer)))
        try save(values)
    }
    func peerSaved(_ peer: BluefinDevicePeer, requestId: String) throws {
        var values = try read()
        // A pre-upgrade request has no implied authority from today's account.
        guard let index = values.firstIndex(where: { $0.requestId == requestId }) else { return }
        if let previous = values[index].peer {
            guard previous == peer else { throw BluefinError.message("The library handoff peer changed.") }
            return
        }
        values[index].peer = peer
        try save(values)
    }
    func pending(requestId: String? = nil) throws -> Bool {
        try read().contains {
            (requestId == nil || $0.requestId == requestId) && (requestId != nil || $0.peer != nil) && !$0.cancelled &&
                $0.issuer != nil && $0.approvedRegistrationId == nil && $0.alreadyAvailable != true
        }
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
    private func matches(_ value: BluefinLibraryHandoffIntent, peer: BluefinDevicePeer,
                         issuer: BluefinLibraryIssuerScope) -> Bool {
        !value.cancelled && value.peer == peer && value.issuer == issuer
    }
    func offeredPeers(_ peers: [BluefinDevicePeer], route: BluefinLibraryRoute,
                      issuer: AccountSession) throws -> [BluefinDevicePeer] {
        guard let scope = BluefinLibraryIssuerScope(issuer), route.userId == scope.userId else { return [] }
        var values = try read()
        var changed = false
        let allowed = peers.filter { peer in
            var found = false
            for index in values.indices where matches(values[index], peer: peer, issuer: scope) {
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
        guard let scope = BluefinLibraryIssuerScope(issuer) else { return false }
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
         kSecAttrService as String: "org.glopyglerky.bluefin.library-handoffs",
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
