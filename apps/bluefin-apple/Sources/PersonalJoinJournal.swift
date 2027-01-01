#if BLUEFIN_NATIVE_REMOTE && BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS)
import CryptoKit
import Foundation
import LocalAuthentication
import Security

extension PersonalAccountHead {
    init(copying value: BFPersonalCheckpoint) throws {
        try self.init(account: withUnsafeBytes(of: value.account) { Data($0) },
                      head: withUnsafeBytes(of: value.head) { Data($0) }, sequence: value.sequence)
    }
    var encoded: Data {
        var data = account + head
        withUnsafeBytes(of: sequence.bigEndian) { data.append(contentsOf: $0) }
        return data
    }
    init(encoded data: Data) throws {
        guard data.count == 72 else { throw PersonalRemoteError.invalidMembership }
        try self.init(account: Data(data.prefix(32)), head: Data(data.dropFirst(32).prefix(32)),
                      sequence: data.suffix(8).reduce(UInt64(0)) { ($0 << 8) | UInt64($1) })
    }
}

// Only a member with a previously trusted account checkpoint can begin.
// The wrapping key never goes in the public journal file. Version 2 is
// deliberately unreadable by the live Remote session until publication.
struct PersonalJoinIntent: Equatable {
    enum Role: UInt8, Sendable { case administrator = 1, viewer = 2, browser = 3 }
    let role: Role
    let prior: PersonalAccountHead
    let target: PersonalAccountHead
    let peer: BluefinDevicePeer
    let digest: Data

    init(role: Role, prior: PersonalAccountHead, target: PersonalAccountHead,
         peer: BluefinDevicePeer, digest: Data) throws {
        guard prior.account == target.account, prior.sequence < target.sequence,
              role == .viewer || target.sequence == prior.sequence + 1,
              prior.head != target.head, digest.count == 32 else { throw PersonalRemoteError.changed }
        _ = try PersonalRemoteAccount.pin(peer)
        self.role = role
        self.prior = prior
        self.target = target
        self.peer = peer
        self.digest = digest
    }

    func encode(key: Data) throws -> Data {
        guard key.count == 32 else { throw PersonalRemoteError.locked }
        var data = Data([2, role.rawValue])
        data.append(prior.encoded)
        data.append(target.encoded)
        data.append(contentsOf: peer.endpointID)
        data.append(contentsOf: peer.certificateSHA256)
        data.append(digest)
        data.append(key)
        return data
    }

    init(record data: Data) throws {
        guard data.startIndex == 0, data.count == 274, data[0] == 2,
              let role = Role(rawValue: data[1]) else { throw PersonalRemoteError.invalidMembership }
        try self.init(role: role, prior: PersonalAccountHead(encoded: data[2..<74]),
                      target: PersonalAccountHead(encoded: data[74..<146]),
                      peer: BluefinDevicePeer(endpointID: Array(data[146..<178]),
                                             certificateSHA256: Array(data[178..<210])),
                      digest: data.subdata(in: 210..<242))
    }

    static func active(_ head: PersonalAccountHead, key: Data) -> Data {
        Data([1]) + head.encoded + key
    }
}

// Called only from the blocking transport worker. One synchronous native
// operation borrows this object through withCallbacks. The only publishable
// checkpoint is the one staged for the exact reviewed account and peer.
final class PersonalJoinJournal {
    typealias Role = PersonalJoinIntent.Role
    typealias Replace = (Data, Data) throws -> Void
    static let limit = 8 * 1024 * 1024
    let role: Role
    let peer: BluefinDevicePeer
    let prior: PersonalAccountHead
    let directory: URL
    private let replace: Replace
    private var key: Data
    private var original: Data
    private(set) var pending: PersonalJoinIntent?
    private(set) var published = false

    // original comes from authenticated custody, never from the connection.
    init(role: Role, peer: BluefinDevicePeer, prior: PersonalAccountHead, key: Data,
         original: Data, directory: URL, replace: @escaping Replace) throws {
        guard key.count == 32, key.contains(where: { $0 != 0 }),
              directory.isFileURL, directory.resolvingSymlinksInPath().path == directory.path
        else { throw PersonalRemoteError.invalidMembership }
        _ = try PersonalRemoteAccount.pin(peer)
        if original.first == 2 {
            let staged = try PersonalJoinIntent(record: original)
            guard staged.role == role, staged.prior == prior, staged.peer == peer,
                  original.suffix(32) == key else { throw PersonalRemoteError.changed }
            pending = staged
        } else if role == .administrator || role == .browser {
            guard original == PersonalJoinIntent.active(prior, key: key) else { throw PersonalRemoteError.changed }
        } else {
            guard original == Self.prepared(prior: prior, peer: peer, key: key) else { throw PersonalRemoteError.changed }
        }
        self.role = role
        self.prior = prior
        self.peer = peer
        self.directory = directory
        self.key = key
        self.original = original
        self.replace = replace
    }

    deinit {
        key.resetBytes(in: 0..<key.count)
        original.resetBytes(in: 0..<original.count)
    }

    static func prepared(prior: PersonalAccountHead, peer: BluefinDevicePeer, key: Data) -> Data {
        var bytes = Data([3])
        bytes.append(prior.encoded)
        bytes.append(contentsOf: peer.endpointID)
        bytes.append(contentsOf: peer.certificateSHA256)
        bytes.append(key)
        return bytes
    }

    private func url(_ digest: Data) -> URL {
        directory.appendingPathComponent("join-" + digest.map { String(format: "%02x", $0) }.joined())
    }

    // Do not follow links or load a replacement file without a size bound.
    private func read(_ intent: PersonalJoinIntent) throws -> Data {
        let file = url(intent.digest)
        let fd = open(file.path, O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK)
        guard fd >= 0 else { throw PersonalRemoteError.invalidMembership }
        let input = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        defer { try? input.close() }
        var info = stat()
        guard fstat(fd, &info) == 0, info.st_mode & S_IFMT == S_IFREG, info.st_nlink == 1,
              info.st_size > 0, info.st_size <= Self.limit,
              let bytes = try input.read(upToCount: Self.limit + 1), bytes.count == info.st_size,
              Data(SHA256.hash(data: bytes)) == intent.digest else { throw PersonalRemoteError.invalidMembership }
        return bytes
    }

    func recovery() throws -> (PersonalAccountHead, Data) {
        guard let intent = pending, !published else { throw PersonalRemoteError.changed }
        return (intent.target, try read(intent))
    }

    func stage(_ old: PersonalAccountHead, _ next: PersonalAccountHead, _ evidence: Data) throws {
        guard !published, pending == nil, prior == old, (1...Self.limit).contains(evidence.count)
        else { throw PersonalRemoteError.changed }
        let intent = try PersonalJoinIntent(role: role, prior: old, target: next, peer: peer,
                                             digest: Data(SHA256.hash(data: evidence)))
        let file = url(intent.digest)
        // A retry may find identical public data from a crash before staging.
        if !FileManager.default.fileExists(atPath: file.path) {
            try evidence.write(to: file, options: [.withoutOverwriting, .completeFileProtection])
        }
        guard try read(intent) == evidence else { throw PersonalRemoteError.invalidMembership }
        let output = open(file.path, O_WRONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK)
        guard output >= 0 else { throw PersonalRemoteError.locked }
        defer { close(output) }
        guard fsync(output) == 0 else { throw PersonalRemoteError.locked }
        let folder = open(directory.path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)
        guard folder >= 0 else { throw PersonalRemoteError.locked }
        defer { close(folder) }
        guard fsync(folder) == 0 else { throw PersonalRemoteError.locked }
        let record = try intent.encode(key: key)
        try replace(original, record)
        original = record
        pending = intent
    }

    func publish(_ next: PersonalAccountHead) throws {
        // A lost receipt may be sent again for the same verified keys. Require
        // a fresh comparison with the protected active anchor even on retry.
        if role == .browser, !published, pending == nil, prior == next {
            try replace(original, original)
            published = true
            return
        }
        guard !published, let intent = pending, next == intent.target else { throw PersonalRemoteError.changed }
        _ = try read(intent)
        try replace(original, PersonalJoinIntent.active(next, key: key))
        published = true
        pending = nil
        try? FileManager.default.removeItem(at: url(intent.digest))
    }

    func withCallbacks<T>(_ body: (UnsafeMutableRawPointer, BFPersonalJoinStage, BFPersonalJoinPublish) throws -> T) rethrows -> T {
        let stage: BFPersonalJoinStage = { opaque, old, new, pointer, count in
            guard let opaque, let old, let new, let pointer, (1...PersonalJoinJournal.limit).contains(count)
            else { return false }
            let journal = Unmanaged<PersonalJoinJournal>.fromOpaque(opaque).takeUnretainedValue()
            do {
                try journal.stage(PersonalAccountHead(copying: old.pointee),
                                  PersonalAccountHead(copying: new.pointee), Data(bytes: pointer, count: count))
                return true
            } catch { return false }
        }
        let publish: BFPersonalJoinPublish = { opaque, next in
            guard let opaque, let next else { return false }
            let journal = Unmanaged<PersonalJoinJournal>.fromOpaque(opaque).takeUnretainedValue()
            do { try journal.publish(PersonalAccountHead(copying: next.pointee)); return true }
            catch { return false }
        }
        return try withExtendedLifetime(self) { try body(Unmanaged.passUnretained(self).toOpaque(), stage, publish) }
    }
}
#endif

#if BLUEFIN_NATIVE_REMOTE && BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS)
import Foundation
import UIKit
import LocalAuthentication

// A local, admitted library selects the route only. No web message, text
// field or display name can select the account head or the browser target.
private struct BrowserTarget: Equatable, Sendable {
    let server: String
    let reference: String

    static func current() throws -> Self {
        guard let session = try SessionVault.loadNativeChecked(),
              let reference = session.meshSessionId, !reference.isEmpty,
              let server = session.meshServerIdentity, MeshServerIdentity.valid(server),
              server.contains(where: { $0 != "0" })
        else { throw PersonalRemoteError.changed }
        return Self(server: server, reference: reference)
    }
}

struct NativeJoinReview: Sendable {
    let role: PersonalJoinIntent.Role
    let peer: BluefinDevicePeer
    let account: PersonalAccountHead
    let member: Data
    let installation: Data
    let decision: Data
    let server: String?

    init(details: BFPersonalJoinDetails, journal: PersonalJoinJournal, server: String? = nil) throws {
        role = journal.role
        self.server = server
        peer = journal.peer
        account = try PersonalAccountHead(copying: details.current)
        member = withUnsafeBytes(of: details.member) { Data($0) }
        installation = withUnsafeBytes(of: details.installation) { Data($0) }
        decision = withUnsafeBytes(of: details.decision) { Data($0) }
        guard (role == .browser) == (server != nil),
              account.account == journal.prior.account, account.sequence >= journal.prior.sequence,
              account.sequence != journal.prior.sequence || account == journal.prior,
              role == .viewer || account == journal.prior,
              withUnsafeBytes(of: details.paired.endpoint_id, { $0.elementsEqual(peer.endpointID) }),
              withUnsafeBytes(of: details.paired.certificate_sha256, { $0.elementsEqual(peer.certificateSHA256) }),
              [member, installation, decision].allSatisfy({ $0.contains(where: { $0 != 0 }) })
        else { throw PersonalRemoteError.changed }
    }
}

// A handle belongs to the serial worker. Only cancellation crosses threads.
// Cancellation borrows under the lock, never frees a running handle.
private final class JoinCancellation: @unchecked Sendable {
    enum Handle {
        case pending(OpaquePointer), offer(OpaquePointer), enrollment(OpaquePointer)
        case listener(OpaquePointer), review(OpaquePointer)
        func cancel() {
            switch self {
            case .pending(let p): bf_native_personal_join_cancel(p)
            case .offer(let p): bf_native_personal_join_offer_cancel(p)
            case .enrollment(let p): bf_native_personal_join_enrollment_cancel(p)
            case .listener(let p): bf_native_personal_join_host_cancel(p)
            case .review(let p): bf_native_personal_join_host_review_cancel(p)
            }
        }
    }
    private let lock = NSLock()
    private var handle: Handle?
    private var stopped = false
    func stop() {
        lock.lock()
        defer { lock.unlock() }
        stopped = true
        handle?.cancel()
    }
    func use(_ handle: Handle) throws {
        lock.lock()
        defer { lock.unlock() }
        guard !stopped else { throw CancellationError() }
        self.handle = handle
    }
    func detach() {
        lock.lock()
        handle = nil
        lock.unlock()
    }
}

private extension PersonalJoinJournal {
    // Hold C input buffers only for the duration of synchronous borrowed calls.
    func withSecrets<T>(_ link: NativeRemoteLink, _ body: (UnsafePointer<UInt8>, UnsafePointer<UInt8>) throws -> T) throws -> T {
        guard link.seed.count == 32, key.count == 32 else { throw PersonalRemoteError.changed }
        return try link.seed.withUnsafeBytes { seed in
            try key.withUnsafeBytes { raw in
                guard let a = seed.bindMemory(to: UInt8.self).baseAddress,
                      let b = raw.bindMemory(to: UInt8.self).baseAddress else { throw PersonalRemoteError.changed }
                return try body(a,b)
            }
        }
    }

    var ledgerPath: [UInt8] { get throws { try PersonalFile.ledger.path(in: directory) } }

    func viewerHandle(_ link: NativeRemoteLink) throws -> OpaquePointer {
        let file = directory.appendingPathComponent("pending-personal.sealed")
        let path = try PersonalFile.viewer.path(in: directory)
        var anchor = prior.native
        var pin = try PersonalRemoteAccount.pin(peer)
        let handle = try withSecrets(link) { installation, wrapping in
            if pending != nil || FileManager.default.fileExists(atPath: file.path) {
                return bf_native_personal_join_load(installation, wrapping, path, path.count, &anchor, &pin)
            }
            return bf_native_personal_join_prepare(installation, wrapping, path, path.count, &anchor, &pin)
        }
        guard let handle else { throw PersonalRemoteError.invalidMembership }
        return handle
    }

    func reconcile(_ link: NativeRemoteLink) throws {
        let (target, data) = try recovery()
        var old = prior.native
        var next = target.native
        var output = BFPersonalCheckpoint()
        let file = try ledgerPath
        let ok = try withSecrets(link) { installation, wrapping in
            try withCallbacks { context, _, publish in
                try data.withUnsafeBytes { evidence in
                    let bytes = evidence.bindMemory(to: UInt8.self).baseAddress
                    if role == .administrator {
                        return bf_native_personal_join_reconcile_host(installation, wrapping, file, file.count,
                            &old, &next, bytes, data.count, context, publish, &output)
                    }
                    if role == .browser {
                        return bf_native_browser_join_reconcile_host(installation, wrapping, file, file.count,
                            &old, &next, bytes, data.count, context, publish, &output)
                    }
                    let viewer = try viewerHandle(link)
                    defer { bf_native_personal_join_free(viewer) }
                    return bf_native_personal_join_recover_viewer(viewer, wrapping, file, file.count,
                        &next, bytes, data.count, context, publish, &output)
                }
            }
        }
        guard ok, published, target.matches(output) else { throw PersonalRemoteError.invalidMembership }
    }
}

// The user authorizes the exact offer after transport verification. A
// direction, peer, installation or account change invalidates that review.
enum NativeJoinSession {
    enum Outcome: Sendable { case personal, browserReceipt, browserReconciled }
    typealias Confirm = @MainActor @Sendable (NativeJoinReview) async -> Bool
    typealias Present = @MainActor @Sendable (Data, PersonalAccountHead) -> Void

    @MainActor
    static func run(peer: BluefinDevicePeer, role: PersonalJoinIntent.Role,
                    approved: InPersonCheckpoint? = nil, present: @escaping Present,
                    confirm: @escaping Confirm) async throws -> Outcome {
        let links = BluefinDeviceLinks.shared
        guard let link = links.enrollmentLink(for: peer, role: role), UIApplication.shared.applicationState == .active
        else { throw PersonalRemoteError.changed }
        let service = BluefinKeychainServices.service("identity.personal.v1")
        let context = LAContext()
        defer { context.invalidate() }
        guard try await context.evaluatePolicy(.deviceOwnerAuthentication,
            localizedReason: approved.map { "Trust the account you just compared on your computer (\($0.shortCode))." } ?? "Unlock your personal Bluefin account to review the linked device.") else {
            throw PersonalRemoteError.locked
        }
        try Task.checkCancellation()
        guard links.enrollmentLink(for: peer, role: role) == link, UIApplication.shared.applicationState == .active
        else { throw PersonalRemoteError.changed }
        links.stopPersonalRemote()
        let cancellation = JoinCancellation()
        let worker = Task.detached(priority: .userInitiated) { () async throws -> Outcome in
            let journal: PersonalJoinJournal
            try Task.checkCancellation()
            do {
                journal = try PersonalRemoteAccount.openJournal(service: service, context: context, peer: peer, role: role)
            } catch PersonalRemoteError.notEnrolled {
                guard role == .viewer, let approved, approved.peer == peer else { throw PersonalRemoteError.notEnrolled }
                try PersonalRemoteAccount.reserveViewer(service: service, context: context,
                                                         trusted: approved.prior, administrator: peer)
                journal = try PersonalRemoteAccount.openJournal(service: service, context: context, peer: peer, role: role)
            }
            if let approved {
                guard role == .viewer, approved.peer == peer, journal.prior.account == approved.prior.account,
                      approved.prior.sequence >= journal.prior.sequence,
                      approved.prior.sequence != journal.prior.sequence || approved.prior == journal.prior
                else { throw PersonalRemoteError.changed }
            }
            try Task.checkCancellation()
            if journal.pending != nil {
                try journal.reconcile(link)
                return role == .browser ? .browserReconciled : .personal
            }
            let review: Confirm = { details in
                guard !Task.isCancelled, links.enrollmentLink(for: peer, role: role) == link,
                      UIApplication.shared.applicationState == .active, await confirm(details) else { return false }
                let owner = LAContext()
                defer { owner.invalidate() }
                let action: String
                switch role {
                case .viewer: action = "Join this personal account through"
                case .administrator: action = "Approve personal membership for"
                case .browser: action = "Approve browser membership only for"
                }
                let device = peer.id.prefix(12).uppercased()
                let decision = details.decision.prefix(6).map { String(format: "%02X", $0) }.joined()
                let reason = "\(action) device \(device), review \(decision). This does not share your screen."
                guard (try? await owner.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason)) == true else {
                    return false
                }
                return !Task.isCancelled && UIApplication.shared.applicationState == .active &&
                    links.enrollmentLink(for: peer, role: role) == link && !links.hasRemoteCall
            }
            switch role {
            case .administrator, .browser:
                let target = role == .browser ? try BrowserTarget.current() : nil
                try await host(journal, link, cancellation, present, review, target)
            case .viewer:
                try await viewer(journal, link, approved?.route ?? link.route, cancellation, review)
            }
            return role == .browser ? .browserReceipt : .personal
        }
        return try await withTaskCancellationHandler(operation: { try await worker.value }, onCancel: {
            worker.cancel()
            cancellation.stop()
        })
    }

    private static func viewer(_ journal: PersonalJoinJournal, _ link: NativeRemoteLink,
                               _ route: Data, _ stop: JoinCancellation, _ confirm: Confirm) async throws {
        guard (1...8192).contains(route.count) else { throw PersonalRemoteError.changed }
        let address = try JSONDecoder().decode(BluefinMeshRoute.self, from: route)
        let allowed = try JSONDecoder().decode([String].self, from: link.relays)
        guard address.peer == journal.peer, address.relay_urls.allSatisfy(allowed.contains),
              address.relay_urls.count <= 2, address.direct_addresses.count <= 4,
              !address.relay_urls.isEmpty || !address.direct_addresses.isEmpty else { throw PersonalRemoteError.changed }
        let viewer = try journal.viewerHandle(link)
        defer { stop.detach(); bf_native_personal_join_free(viewer) }
        try stop.use(.pending(viewer))
        let bytes = Array(route), relays = Array(link.relays)
        guard let offer = bf_native_personal_join_begin(viewer, bytes, bytes.count, relays, relays.count, 15_000)
        else { throw PersonalRemoteError.noShare }
        defer { stop.detach(); bf_native_personal_join_offer_free(offer) }
        try stop.use(.offer(offer))
        var details = BFPersonalJoinDetails()
        guard bf_native_personal_join_offer_details(offer, &details),
              try await confirm(NativeJoinReview(details: details, journal: journal))
        else { throw PersonalRemoteError.locked }
        try Task.checkCancellation()
        guard let enrollment = bf_native_personal_join_submit(offer, &details, 90_000) else {
            throw PersonalRemoteError.changed
        }
        defer { stop.detach(); bf_native_personal_join_enrollment_free(enrollment) }
        try stop.use(.enrollment(enrollment))
        var output = BFPersonalCheckpoint()
        let path = try journal.ledgerPath
        let ok = try journal.withSecrets(link) { _, key in
            journal.withCallbacks { context, stage, publish in
                bf_native_personal_join_commit(enrollment, key, path, path.count, context, stage, publish, &output)
            }
        }
        guard ok, journal.published else { throw PersonalRemoteError.invalidMembership }
    }

    private static func host(_ journal: PersonalJoinJournal, _ link: NativeRemoteLink,
                             _ stop: JoinCancellation, _ present: Present, _ confirm: Confirm,
                             _ target: BrowserTarget?) async throws {
        guard (journal.role == .browser) == (target != nil) else { throw PersonalRemoteError.changed }
        let server = target.map { Array($0.server.utf8) }
        var tip = journal.prior.native
        var pin = try PersonalRemoteAccount.pin(journal.peer)
        let path = try journal.ledgerPath, relays = Array(link.relays)
        let listener = try journal.withSecrets(link) { seed, key in
            if let server {
                return bf_native_browser_join_host_listen(seed, key, path, path.count, &tip, &pin,
                                                          relays, relays.count, server, server.count)
            }
            return bf_native_personal_join_host_listen(seed, key, path, path.count, &tip, &pin, relays, relays.count)
        }
        guard let listener else { throw PersonalRemoteError.invalidMembership }
        defer { stop.detach(); bf_native_personal_join_host_free(listener) }
        try stop.use(.listener(listener))
        let count = bf_native_personal_join_host_route(listener, nil, 0)
        guard (1...8192).contains(count) else { throw PersonalRemoteError.changed }
        var route = [UInt8](repeating: 0, count: count)
        guard bf_native_personal_join_host_route(listener, &route, count) == count else { throw PersonalRemoteError.changed }
        await present(Data(route), journal.prior)
        try Task.checkCancellation()
        guard let review = bf_native_personal_join_host_receive(listener, 90_000) else { throw PersonalRemoteError.noShare }
        defer { stop.detach(); bf_native_personal_join_host_review_free(review) }
        try stop.use(.review(review))
        var details = BFPersonalJoinDetails()
        let verified: Bool
        if let server, let target {
            guard try BrowserTarget.current() == target else { throw PersonalRemoteError.changed }
            verified = bf_native_browser_join_host_details(review, server, server.count, &details)
        } else {
            verified = bf_native_personal_join_host_details(review, &details)
        }
        guard verified,
              try await confirm(NativeJoinReview(details: details, journal: journal, server: target?.server)) else {
            throw PersonalRemoteError.locked
        }
        if let target {
            guard try BrowserTarget.current() == target else { throw PersonalRemoteError.changed }
        }
        try Task.checkCancellation()
        var output = BFPersonalCheckpoint()
        let ok = journal.withCallbacks { context, stage, publish in
            if let server {
                return bf_native_browser_join_host_confirm(review, &details, server, server.count,
                                                           context, stage, publish, 15_000, &output)
            }
            return bf_native_personal_join_host_confirm(review, &details, context, stage, publish, 15_000, &output)
        }
        guard ok, journal.published || (target == nil && journal.prior.matches(output)) else {
            throw PersonalRemoteError.changed
        }
    }
}
#endif
