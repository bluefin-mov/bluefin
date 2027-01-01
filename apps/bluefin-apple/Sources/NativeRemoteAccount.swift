#if BLUEFIN_NATIVE_REMOTE && BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS)
import Foundation
import UIKit
import LocalAuthentication
import Security
import CryptoKit

// The native membership-enrollment transaction supplies a separately verified
// checkpoint. A library token, pairing route, server response or web callback
// cannot be used as a checkpoint. No private material is in the membership file.
struct PersonalAccountHead: Sendable, Equatable {
    let account: Data
    let head: Data
    let sequence: UInt64

    init(account: Data, head: Data, sequence: UInt64) throws {
        guard account.count == 32, head.count == 32, account.contains(where: { $0 != 0 }),
              head.contains(where: { $0 != 0 }), (1...16384).contains(sequence) else {
            throw PersonalRemoteError.invalidMembership
        }
        self.account = account
        self.head = head
        self.sequence = sequence
    }

    var native: BFPersonalCheckpoint {
        var checkpoint = BFPersonalCheckpoint()
        withUnsafeMutableBytes(of: &checkpoint.account) { $0.copyBytes(from: account) }
        withUnsafeMutableBytes(of: &checkpoint.head) { $0.copyBytes(from: head) }
        checkpoint.sequence = sequence
        return checkpoint
    }

    func matches(_ value: BFPersonalCheckpoint) -> Bool {
        sequence == value.sequence && withUnsafeBytes(of: value.account) { $0.elementsEqual(account) }
            && withUnsafeBytes(of: value.head) { $0.elementsEqual(head) }
    }
}

// Foundation can drop the /private prefix on Apple systems even after
// resolvingSymlinksInPath(). Keep the canonical directory as bytes through
// the FFI. Never resolve the leaf, which Rust must check or create exclusively.
enum PersonalFile: String, CaseIterable {
    case ledger = "membership.redb"
    case owner = "pending-bootstrap.sealed"
    case viewer = "pending-personal.sealed"

    func path(in directory: URL) throws -> [UInt8] {
        guard directory.isFileURL, let resolved = realpath(directory.path, nil) else {
            throw PersonalRemoteError.invalidMembership
        }
        defer { free(resolved) }
        let canonical = String(cString: resolved)
        let original = directory.path
        let systemAlias = original.hasPrefix("/var/") || original.hasPrefix("/tmp/")
        guard canonical == original || (systemAlias && canonical == "/private" + original) else {
            throw PersonalRemoteError.invalidMembership
        }
        return Array((canonical + "/" + rawValue).utf8)
    }
}

enum PersonalRemoteError: LocalizedError {
    case notEnrolled, invalidMembership, noShare, changed, locked, viewerOnly, noSound
    var errorDescription: String? {
        switch self {
        case .notEnrolled: return "This device has no personal screen access. A shared library can’t grant access to a desktop."
        case .invalidMembership: return "Bluefin couldn’t verify this device’s current membership."
        case .noShare: return "This computer isn’t sharing with this device. Check Remote on the computer."
        case .viewerOnly: return "This computer allows viewing only. Turn off keyboard and pointer control to connect."
        case .noSound: return "This computer isn’t sharing audio. Turn off shared sound to connect."
        case .changed: return "The device or permissions changed. Choose the computer again."
        case .locked: return "Unlock your personal Bluefin identity to continue."
        }
    }
}

// A live policy and its custody must outlive the blocking video call. The
// native runner consumes the approval once. On disconnect, drop both handles.
final class PersonalRemoteLease: @unchecked Sendable {
    let authority: OpaquePointer
    let policy: OpaquePointer
    let approval: NativePersonalRemoteApproval
    init(authority: OpaquePointer, policy: OpaquePointer, approval: NativePersonalRemoteApproval) {
        self.authority = authority
        self.policy = policy
        self.approval = approval
    }
    // Start the proof service only after ScreenInbox has bound. Its blocking
    // Rust setup needs a separate queue, outside the transport callback.
    private let setup = DispatchQueue(label: "bluefin.remote.policy", qos: .userInitiated)
    private var listener: OpaquePointer?

    func didBind(video: NativeRemoteVideo, relays: Data) {
        setup.async { [self] in
            guard listener == nil else { return }
            listener = relays.withUnsafeBytes { bytes in
                bf_native_personal_policy_listen(authority, policy,
                    bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count)
            }
            if listener == nil { video.stop() }
        }
    }

    func run(_ video: NativeRemoteVideo, link: NativeRemoteLink, fps: UInt32) -> Bool {
        guard video.attachPersonal(self, hostRelays: fps == 0 ? nil : link.relays) else { return false }
        defer {
            video.detachPersonal()
            retire()
            setup.sync {
                if let server = listener {
                    bf_native_personal_policy_server_stop(server)
                    bf_native_personal_policy_server_free(server)
                    listener = nil
                }
            }
            bf_native_personal_policy_revoke(policy)
        }
        return video.runPersonal(approval: approval, route: link.route, approvedRelays: link.relays, fps: fps)
    }

    func retire() { bf_native_personal_retire(authority) }

    deinit {
        bf_native_personal_policy_revoke(policy)
        bf_native_personal_policy_free(policy)
        bf_native_personal_close(authority)
    }
}

enum PersonalRemoteAccount {
    typealias Details = BFPersonalDetails
    private static let duration: UInt64 = 60 * 60 * 1000

    // A fixed-size keychain record. Older item formats fail closed. The
    // account history stays outside the keychain and is never its own anchor.
    private static let version: UInt8 = 1
    private static func query(_ service: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service,
         kSecAttrAccount as String: "personal-membership-v1", kSecAttrSynchronizable as String: false]
    }

    // Presentation hint only. No Keychain bytes are read and the host can
    // never start a session without validating membership and the live grant.
    static func registrationAvailable(service: String) -> Bool {
        let context = LAContext()
        defer { context.invalidate() }
        context.interactionNotAllowed = true
        var attributes = query(service)
        attributes[kSecMatchLimit as String] = kSecMatchLimitOne
        attributes[kSecUseAuthenticationContext as String] = context
        attributes[kSecReturnAttributes as String] = true
        var item: CFTypeRef?
        let status = SecItemCopyMatching(attributes as CFDictionary, &item)
        guard status == errSecSuccess, let values = item as? [String: Any] else { return false }
        // Legacy active records predate the hint. Pending anchors must never
        // be advertised as ready. Authorization always verifies the actual data.
        return (values[kSecAttrGeneric as String] as? Data).map { $0 == Data([version]) } ?? true
    }

    // Each enrollment gets a unique container. A failed import must never
    // overwrite an active account or leave an unusable Keychain anchor.
    private static func folder(for key: Data, create: Bool) throws -> URL {
        let manager = FileManager.default
        let base = try manager.url(for: .applicationSupportDirectory, in: .userDomainMask,
                                   appropriateFor: nil, create: create).resolvingSymlinksInPath()
        let slot = SHA256.hash(data: key).map { String(format: "%02x", $0) }.joined()
        let folder = base.appendingPathComponent("PersonalIdentity-" + slot, isDirectory: true)
        if create {
            try manager.createDirectory(at: folder, withIntermediateDirectories: false,
                attributes: [.posixPermissions: 0o700, .protectionKey: FileProtectionType.complete])
        }
        guard folder.resolvingSymlinksInPath().path == folder.path else { throw PersonalRemoteError.invalidMembership }
        return folder
    }

    // Called by native enrollment after the account owner has approved this
    // installation and confirmed the head independently of the public history.
    // Never replace existing membership on bootstrap or partial failure.
    static func enroll(installation: Data, member: Data, trusted: PersonalAccountHead,
                       history: Data, service: String) throws {
        guard installation.count == 32, member.count == 32, installation != member,
              installation.contains(where: { $0 != 0 }), member.contains(where: { $0 != 0 }),
              (1...8_388_608).contains(history.count) else { throw PersonalRemoteError.invalidMembership }
        var key = [UInt8](repeating: 0, count: 32)
        defer { _ = key.withUnsafeMutableBytes { $0.initializeMemory(as: UInt8.self, repeating: 0) } }
        guard SecRandomCopyBytes(kSecRandomDefault, key.count, &key) == errSecSuccess,
              let acl = SecAccessControlCreateWithFlags(nil, kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly,
                                                        .userPresence, nil) else { throw PersonalRemoteError.locked }
        var anchor = Data([version])
        anchor.append(trusted.account)
        anchor.append(trusted.head)
        var sequence = trusted.sequence.bigEndian
        withUnsafeBytes(of: &sequence) { anchor.append(contentsOf: $0) }
        anchor.append(contentsOf: key)
        defer { anchor.resetBytes(in: 0..<anchor.count) }
        var folder = try folder(for: Data(key), create: true)
        var committed = false
        defer { if !committed { try? FileManager.default.removeItem(at: folder) } }
        var metadata = URLResourceValues()
        metadata.isExcludedFromBackup = true
        try folder.setResourceValues(metadata)
        let file = try PersonalFile.ledger.path(in: folder)
        var tip = trusted.native
        let ok = installation.withUnsafeBytes { local in member.withUnsafeBytes { participant in
            history.withUnsafeBytes { changes in
                bf_native_personal_enroll(local.bindMemory(to: UInt8.self).baseAddress,
                    participant.bindMemory(to: UInt8.self).baseAddress, key, file, file.count, &tip,
                    changes.bindMemory(to: UInt8.self).baseAddress, history.count)
            }
        }}
        guard ok else { throw PersonalRemoteError.invalidMembership }
        let checked = installation.withUnsafeBytes { local in
            bf_native_personal_open(local.bindMemory(to: UInt8.self).baseAddress, key, file, file.count, &tip)
        }
        guard let checked else { throw PersonalRemoteError.invalidMembership }
        bf_native_personal_close(checked)
        var item = query(service)
        item[kSecAttrAccessControl as String] = acl
        item[kSecValueData as String] = anchor
        guard SecItemAdd(item as CFDictionary, nil) == errSecSuccess else { throw PersonalRemoteError.locked }
        committed = true
    }

    private static func unlock(_ service: String, context: LAContext) throws -> (PersonalAccountHead, Data) {
        var data = try storedAnchor(service: service, context: context)
        defer { data.resetBytes(in: 0..<data.count) }
        guard data.count == 105, data.first == version else { throw PersonalRemoteError.invalidMembership }
        let head = try PersonalAccountHead(account: data.subdata(in: 1..<33), head: data.subdata(in: 33..<65),
                                           sequence: data[65..<73].reduce(0) { $0 << 8 | UInt64($1) })
        return (head, data.subdata(in: 73..<105))
    }

    static func pin(_ peer: BluefinDevicePeer) throws -> BFPersonalPeer {
        guard peer.endpointID.count == 32, peer.certificateSHA256.count == 32,
              peer.endpointID.contains(where: { $0 != 0 }), peer.certificateSHA256.contains(where: { $0 != 0 })
        else { throw PersonalRemoteError.changed }
        var native = BFPersonalPeer()
        withUnsafeMutableBytes(of: &native.endpoint_id) { $0.copyBytes(from: peer.endpointID) }
        withUnsafeMutableBytes(of: &native.certificate_sha256) { $0.copyBytes(from: peer.certificateSHA256) }
        return native
    }

    static func matches(_ details: BFPersonalDetails, trusted: PersonalAccountHead, peer: BluefinDevicePeer,
                        hosting: Bool, rights: NativeRemoteRights) -> Bool {
        trusted.matches(details.checkpoint) && details.role == (hosting ? 1 : 0)
            && withUnsafeBytes(of: details.reserved) { $0.allSatisfy { $0 == 0 } }
            && details.rights == rights.rawValue && rights.isSubset(of: [.sound, .control])
            && withUnsafeBytes(of: details.peer.endpoint_id) { $0.elementsEqual(peer.endpointID) }
            && withUnsafeBytes(of: details.peer.certificate_sha256) { $0.elementsEqual(peer.certificateSHA256) }
    }

    @MainActor static func authorize(link: NativeRemoteLink, hosting: Bool, rights: NativeRemoteRights,
                                     current: @MainActor () -> Bool) async throws -> PersonalRemoteLease {
        let route = try JSONDecoder().decode(BluefinMeshRoute.self, from: link.route)
        let peer = route.peer
        let context = LAContext()
        defer { context.invalidate() }
        let service = BluefinKeychainServices.service("identity.personal.v1")
        let role = hosting ? "Share this display with" : "View the display of"
        let controls = rights.contains(.control) ? "keyboard and pointer control" : "view only"
        let audio = rights.contains(.sound) ? "sound on" : "sound off"
        let limit = hosting ? " for up to one hour" : ""
        let reason = "\(role) linked device \(peer.id.prefix(12).uppercased())\(limit) (\(controls), \(audio))."
        guard UIApplication.shared.applicationState == .active, current() else { throw PersonalRemoteError.changed }
        guard try await context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason) else {
            throw PersonalRemoteError.locked
        }
        try Task.checkCancellation()
        guard UIApplication.shared.applicationState == .active, current() else { throw PersonalRemoteError.changed }
        // Neither Keychain nor the pinned network round trip runs on the UI actor.
        let lease = try await Task.detached(priority: .userInitiated) {
            try begin(link: link, service: service, context: context, peer: peer, hosting: hosting, rights: rights)
        }.value
        try Task.checkCancellation()
        guard UIApplication.shared.applicationState == .active, current() else { throw PersonalRemoteError.changed }
        return lease
    }

    private static func begin(link: NativeRemoteLink, service: String, context: LAContext,
                              peer: BluefinDevicePeer, hosting: Bool, rights: NativeRemoteRights) throws -> PersonalRemoteLease {
        var (trusted, key) = try unlock(service, context: context)
        defer { key.resetBytes(in: 0..<key.count) }
        guard link.seed.count == 32, key.count == 32 else { throw PersonalRemoteError.invalidMembership }
        var nativePeer = try pin(peer)
        var tip = trusted.native
        let slot = try folder(for: key, create: false)
        let file = try PersonalFile.ledger.path(in: slot)
        let session = link.seed.withUnsafeBytes { installation in key.withUnsafeBytes { keyBytes in
            bf_native_personal_open(installation.bindMemory(to: UInt8.self).baseAddress,
                                    keyBytes.bindMemory(to: UInt8.self).baseAddress, file, file.count, &tip)
        }}
        guard let session else { throw PersonalRemoteError.invalidMembership }
        var transfer = false
        defer { if !transfer { bf_native_personal_close(session) } }
        let policy: OpaquePointer?
        if hosting {
            policy = bf_native_personal_share_policy(session, &nativePeer, rights.rawValue, duration)
        } else {
            policy = link.route.withUnsafeBytes { route in link.relays.withUnsafeBytes { relays in
                bf_native_personal_fetch_policy(session, &nativePeer,
                    route.bindMemory(to: UInt8.self).baseAddress, route.count,
                    relays.bindMemory(to: UInt8.self).baseAddress, relays.count, 5000)
            }}
        }
        guard let policy else { throw PersonalRemoteError.noShare }
        defer { if !transfer { bf_native_personal_policy_free(policy) } }
        var offer = BFPersonalDetails()
        guard bf_native_personal_policy_details(policy, &offer) else { throw PersonalRemoteError.changed }
        let granted = NativeRemoteRights(rawValue: offer.rights)
        guard matches(offer, trusted: trusted, peer: peer, hosting: hosting, rights: granted),
              !hosting || granted == rights else { throw PersonalRemoteError.changed }
        if rights.contains(.control) && !granted.contains(.control) { throw PersonalRemoteError.viewerOnly }
        if rights.contains(.sound) && !granted.contains(.sound) { throw PersonalRemoteError.noSound }
        guard let review = bf_native_personal_prepare(session, policy, &nativePeer,
                                                      hosting ? 1 : 0, rights.rawValue) else {
            throw PersonalRemoteError.changed
        }
        defer { bf_native_personal_review_free(review) }
        var details = BFPersonalDetails()
        guard bf_native_personal_review_details(review, &details),
              matches(details, trusted: trusted, peer: peer, hosting: hosting, rights: rights),
              let handle = bf_native_personal_review_confirm(review, &details) else {
            throw PersonalRemoteError.changed
        }
        transfer = true
        return PersonalRemoteLease(authority: session, policy: policy, approval: .init(adopting: handle))
    }
}
#endif

#if BLUEFIN_NATIVE_REMOTE && BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS)
import Foundation
import LocalAuthentication
import Security

// The Personal service belongs only to the main native application. All
// transitions serialize here. A new slot is insertion-only, and the only
// other writer, initial owner enrollment, also uses SecItemAdd.
extension PersonalRemoteAccount {
    private static let mutation = NSLock()

    private static func storedAnchor(service: String, context: LAContext) throws -> Data {
        var request = query(service)
        request[kSecReturnData as String] = true
        request[kSecMatchLimit as String] = kSecMatchLimitOne
        request[kSecUseAuthenticationContext as String] = context
        var result: CFTypeRef?
        let status = SecItemCopyMatching(request as CFDictionary, &result)
        if status == errSecItemNotFound { throw PersonalRemoteError.notEnrolled }
        guard status == errSecSuccess, let data = result as? Data else { throw PersonalRemoteError.locked }
        return data
    }

    // Must be called after local owner authentication and independent native
    // verification of the prior checkpoint. No advertised route, offer or
    // server-provided identity is an input to this operation.
    static func reserveViewer(service: String, context: LAContext, trusted: PersonalAccountHead,
                              administrator: BluefinDevicePeer) throws {
        _ = try pin(administrator)
        mutation.lock()
        defer { mutation.unlock() }
        do {
            _ = try storedAnchor(service: service, context: context)
            throw PersonalRemoteError.changed
        } catch PersonalRemoteError.notEnrolled { /* insertion only */ }
        var key = Data(count: 32)
        defer { key.resetBytes(in: 0..<key.count) }
        let status = key.withUnsafeMutableBytes { raw -> OSStatus in
            guard let base = raw.baseAddress else { return errSecParam }
            return SecRandomCopyBytes(kSecRandomDefault, raw.count, base)
        }
        guard status == errSecSuccess, key.contains(where: { $0 != 0 }),
              let acl = SecAccessControlCreateWithFlags(nil, kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly,
                                                        .userPresence, nil) else { throw PersonalRemoteError.locked }
        var file = try folder(for: key, create: true)
        var inserted = false
        defer { if !inserted { try? FileManager.default.removeItem(at: file) } }
        var flags = URLResourceValues()
        flags.isExcludedFromBackup = true
        try file.setResourceValues(flags)
        var bytes = PersonalJoinJournal.prepared(prior: trusted, peer: administrator, key: key)
        defer { bytes.resetBytes(in: 0..<bytes.count) }
        var item = query(service)
        item[kSecUseAuthenticationContext as String] = context
        item[kSecAttrAccessControl as String] = acl
        item[kSecAttrGeneric as String] = Data([3])
        item[kSecValueData as String] = bytes
        guard SecItemAdd(item as CFDictionary, nil) == errSecSuccess else { throw PersonalRemoteError.locked }
        inserted = true
    }

    static func openJournal(service: String, context: LAContext, peer: BluefinDevicePeer,
                            role: PersonalJoinIntent.Role) throws -> PersonalJoinJournal {
        mutation.lock()
        defer { mutation.unlock() }
        var record = try storedAnchor(service: service, context: context)
        defer { record.resetBytes(in: 0..<record.count) }
        let prior: PersonalAccountHead
        switch (record.first, record.count) {
        case (1,105) where role == .administrator || role == .browser, (3,169) where role == .viewer:
            prior = try PersonalAccountHead(encoded: record[1..<73])
        case (2,274):
            prior = try PersonalJoinIntent(record: record).prior
        default: throw PersonalRemoteError.invalidMembership
        }
        var key = Data(record.suffix(32))
        defer { key.resetBytes(in: 0..<key.count) }
        return try PersonalJoinJournal(role: role, peer: peer, prior: prior, key: key,
                                       original: record, directory: folder(for: key, create: false)) { expected, next in
            mutation.lock()
            defer { mutation.unlock() }
            guard try storedAnchor(service: service, context: context) == expected else {
                throw PersonalRemoteError.changed
            }
            // Receipt redelivery verifies the protected anchor without a write.
            if next == expected { return }
            var request = query(service)
            request[kSecUseAuthenticationContext as String] = context
            let changes = [kSecValueData as String: next, kSecAttrGeneric as String: Data(next.prefix(1))]
            guard SecItemUpdate(request as CFDictionary, changes as CFDictionary) == errSecSuccess,
                  try storedAnchor(service: service, context: context) == next else {
                throw PersonalRemoteError.locked
            }
        }
    }
}
#endif

#if BLUEFIN_NATIVE_REMOTE && BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS) && targetEnvironment(macCatalyst)
extension PersonalRemoteAccount {
    // Caller holds mutation throughout a synchronous bootstrap transaction.
    // Never fall through to "create" after a failed read or an interrupted join.
    static func withOwnerSlot<T>(service: String, context: LAContext, create: Bool,
                                  body: (OwnerSlot) throws -> T) throws -> T {
        mutation.lock()
        defer { mutation.unlock() }
        var record: Data
        if create {
            do {
                _ = try storedAnchor(service: service, context: context)
                throw PersonalRemoteError.changed
            } catch PersonalRemoteError.notEnrolled { }
            var key = Data(count: 32)
            defer { key.resetBytes(in: 0..<key.count) }
            let status = key.withUnsafeMutableBytes { buffer -> OSStatus in
                guard let bytes = buffer.baseAddress else { return errSecParam }
                return SecRandomCopyBytes(kSecRandomDefault, buffer.count, bytes)
            }
            guard status == errSecSuccess, key.contains(where: { $0 != 0 }),
                  let acl = SecAccessControlCreateWithFlags(nil, kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly,
                                                            .userPresence, nil) else { throw PersonalRemoteError.locked }
            record = Data([4]) + key
            var directory = try folder(for: key, create: true)
            var keep = false
            defer { if !keep { try? FileManager.default.removeItem(at: directory) } }
            var flags = URLResourceValues()
            flags.isExcludedFromBackup = true
            try directory.setResourceValues(flags)
            var item = query(service)
            item[kSecAttrAccessControl as String] = acl
            item[kSecUseAuthenticationContext as String] = context
            item[kSecAttrGeneric as String] = Data([4])
            item[kSecValueData as String] = record
            guard SecItemAdd(item as CFDictionary, nil) == errSecSuccess else { throw PersonalRemoteError.locked }
            keep = true
        } else {
            record = try storedAnchor(service: service, context: context)
        }
        defer { record.resetBytes(in: 0..<record.count) }
        let anchor = try OwnerAnchor(record)
        let directory = try folder(for: anchor.key, create: false)
        let slot = OwnerSlot(anchor, directory) { expected, next in
            guard try storedAnchor(service: service, context: context) == expected else {
                throw PersonalRemoteError.changed
            }
            var request = query(service)
            request[kSecUseAuthenticationContext as String] = context
            if let next {
                let changes = [kSecValueData as String: next, kSecAttrGeneric as String: Data(next.prefix(1))]
                guard SecItemUpdate(request as CFDictionary, changes as CFDictionary) == errSecSuccess,
                      try storedAnchor(service: service, context: context) == next else { throw PersonalRemoteError.locked }
            } else {
                guard expected.first == 4, SecItemDelete(request as CFDictionary) == errSecSuccess else {
                    throw PersonalRemoteError.locked
                }
            }
        }
        return try body(slot)
    }
}
#endif
