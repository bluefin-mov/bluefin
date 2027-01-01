#if BLUEFIN_NATIVE_REMOTE && BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS)
import CryptoKit
import Foundation
import LocalAuthentication
import Security
import SwiftUI
import UniformTypeIdentifiers

// Keep the native hybrid recovery archive intact. Its long, opaque recovery
// credential is sealed to a separate random offline code. Only the owner sees
// that code. Neither the app nor the exported file retains it after setup.
struct PersonalRecovery: Sendable {
    static let maximum = 16_384
    private static let format = Data("Bluefin Personal Recovery 1\n".utf8)
    let target: PersonalAccountHead
    let archive: Data
    let credential: Data

    init(target: PersonalAccountHead, archive: Data, credential: Data) throws {
        guard target.sequence == 1, (1...8192).contains(archive.count),
              (1...4096).contains(credential.count) else { throw PersonalRemoteError.invalidMembership }
        self.target = target
        self.archive = archive
        self.credential = credential
    }

    func seal() throws -> (file: Data, code: String) {
        let key = SymmetricKey(size: .bits256)
        let code = key.withUnsafeBytes { bytes in
            stride(from: 0, to: bytes.count, by: 4).map { start in
                bytes[start..<(start+4)].map { String(format: "%02X", $0) }.joined()
            }.joined(separator: "-")
        }
        var file = Self.format + target.encoded
        withUnsafeBytes(of: UInt16(archive.count).bigEndian) { file.append(contentsOf: $0) }
        file.append(archive)
        guard let box = try AES.GCM.seal(credential, using: key, authenticating: file).combined
        else { throw PersonalRemoteError.invalidMembership }
        file.append(box)
        return (file, code)
    }

    init(file: Data, code: String) throws {
        let header = Self.format.count + 72
        guard file.startIndex == 0, (header+32...Self.maximum).contains(file.count),
              file.starts(with: Self.format), (64...96).contains(code.utf8.count) else {
            throw PersonalRemoteError.invalidMembership
        }
        let chars = code.utf8.filter { $0 != 45 && $0 != 32 }
        guard chars.count == 64, chars.allSatisfy({
            (48...57).contains($0) || (65...70).contains($0) || (97...102).contains($0)
        }) else { throw PersonalRemoteError.invalidMembership }
        var bytes = Data(capacity: 32)
        defer { bytes.resetBytes(in: 0..<bytes.count) }
        for i in stride(from: 0, to: 64, by: 2) {
            guard let byte = UInt8(String(decoding: chars[i...i+1], as: UTF8.self), radix: 16) else {
                throw PersonalRemoteError.invalidMembership
            }
            bytes.append(byte)
        }
        let length = Int(file[header]) * 256 + Int(file[header+1])
        let split = header + 2 + length
        guard (1...8192).contains(length), split + 28 < file.count else { throw PersonalRemoteError.invalidMembership }
        let box = try AES.GCM.SealedBox(combined: file.suffix(from: split))
        let clear = try AES.GCM.open(box, using: SymmetricKey(data: bytes), authenticating: file.prefix(split))
        try self.init(target: PersonalAccountHead(encoded: file[Self.format.count..<header]),
                      archive: file.subdata(in: header+2..<split), credential: clear)
    }

    static func read(_ url: URL) throws -> Data {
        guard url.isFileURL else { throw PersonalRemoteError.invalidMembership }
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        // File pickers can reuse a URL after a file is replaced.
        var current = url
        current.removeAllCachedResourceValues()
        let info = try current.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey])
        guard info.isRegularFile == true, info.isSymbolicLink != true, let size = info.fileSize,
              (1...maximum).contains(size) else { throw PersonalRemoteError.invalidMembership }
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        guard let data = try handle.read(upToCount: maximum + 1), data.count == size else {
            throw PersonalRemoteError.invalidMembership
        }
        return data
    }
}

// Only the first owner uses these slots. Versions 4 and 5 cannot authorize
// Remote. Publication requires the exact independently verified checkpoint
// and a durable ledger. A retry cannot substitute a different signed history.
struct OwnerAnchor {
    private(set) var data: Data
    var key: Data { Data(data.suffix(32)) }
    init(_ value: Data) throws {
        switch (value.first, value.count) {
        case (4, 33), (4, 105), (5, 137): break
        default: throw PersonalRemoteError.changed
        }
        guard value.suffix(32).contains(where: { $0 != 0 }) else { throw PersonalRemoteError.locked }
        data = value
    }
    func bind(_ target: PersonalAccountHead) throws -> Data {
        guard target.sequence == 1, data.first == 4, data.count == 33 else { throw PersonalRemoteError.changed }
        return Data([4]) + target.encoded + key
    }
    func canDiscard(_ target: PersonalAccountHead) -> Bool {
        target.sequence == 1 && data.first == 4 && (data.count == 33 || data[1..<73] == target.encoded)
    }
    func stage(_ target: PersonalAccountHead, _ history: Data) throws -> Data {
        guard target.sequence == 1, data.count >= 105, data[1..<73] == target.encoded,
              (1...8_388_608).contains(history.count) else { throw PersonalRemoteError.changed }
        let pending = Data([5]) + target.encoded + Data(SHA256.hash(data: history)) + key
        guard data.first == 4 || data == pending else { throw PersonalRemoteError.changed }
        return pending
    }
    func publish(_ target: PersonalAccountHead) throws -> Data {
        guard target.sequence == 1, data.first == 5, data[1..<73] == target.encoded else {
            throw PersonalRemoteError.changed
        }
        return Data([1]) + target.encoded + key
    }
}
#endif

#if BLUEFIN_NATIVE_REMOTE && BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS) && targetEnvironment(macCatalyst)
final class OwnerSlot {
    private var anchor: OwnerAnchor
    private let directory: URL
    private let replace: (Data, Data?) throws -> Void
    private var export: (file: Data, code: String)?
    private var published = false

    init(_ anchor: OwnerAnchor, _ directory: URL, _ replace: @escaping (Data, Data?) throws -> Void) {
        self.anchor = anchor
        self.directory = directory
        self.replace = replace
    }

    private static func slot(_ raw: UnsafeMutableRawPointer) -> OwnerSlot {
        Unmanaged<OwnerSlot>.fromOpaque(raw).takeUnretainedValue()
    }

    private func advance(_ bytes: Data) throws {
        let next = try OwnerAnchor(bytes)
        try replace(anchor.data, bytes)
        anchor = next
    }

    enum Action: Sendable {
        case start, verify(Data, String), discard

        var reason: String {
            switch self {
            case .start: return "Prepare a new Bluefin owner on this Mac."
            case .verify: return "Verify the recovery file and activate this Mac as your Bluefin administrator."
            case .discard: return "Discard the unfinished setup on this Mac."
            }
        }
    }

    // Rust callbacks are synchronous and borrow this object only for the call.
    // Protect intentionally declines immediate publication. The owner must
    // export, re-open and decrypt their file in a separate authenticated step.
    func run(_ action: Action, installation: Data) throws -> (file: Data, code: String)? {
        let path = try PersonalFile.owner.path(in: directory)
        let context = Unmanaged.passUnretained(self).toOpaque()
        var key = anchor.key
        defer { key.resetBytes(in: 0..<key.count) }
        guard installation.count == 32, key.count == 32 else { throw PersonalRemoteError.changed }
        return try installation.withUnsafeBytes { seed in try key.withUnsafeBytes { bytes in
            let local = seed.bindMemory(to: UInt8.self).baseAddress
            let wrapping = bytes.bindMemory(to: UInt8.self).baseAddress
            switch action {
            case .start:
                let handle = bf_native_personal_bootstrap_create(local, wrapping, path, path.count, context) {
                    raw, details, archive, length, credential, count in
                    guard let raw, let details, let archive, let credential,
                          (1...8192).contains(length), (1...4096).contains(count) else { return false }
                    let state = OwnerSlot.slot(raw)
                    do {
                        let target = try PersonalAccountHead(copying: details.pointee.current)
                        let kit = try PersonalRecovery(target: target, archive: Data(bytes: archive, count: length),
                                                       credential: Data(bytes: credential, count: count))
                        try state.advance(state.anchor.bind(target))
                        state.export = try kit.seal()
                    } catch { return false }
                    return false
                }
                if let handle {
                    bf_native_personal_bootstrap_free(handle)
                    throw PersonalRemoteError.changed
                }
                guard let export else { throw PersonalRemoteError.invalidMembership }
                return export
            case .discard:
                // Handle a crash between reserving the slot and writing any file.
                if anchor.data.count == 33, try FileManager.default.contentsOfDirectory(atPath: directory.path).isEmpty {
                    try replace(anchor.data, nil)
                } else {
                    guard bf_native_personal_bootstrap_cancel_pending(local, wrapping, path, path.count, context, {
                        raw, details in
                        guard let raw, let details, let target = try? PersonalAccountHead(copying: details.pointee.current)
                        else { return false }
                        let state = OwnerSlot.slot(raw)
                        guard state.anchor.canDiscard(target) else { return false }
                        do { try state.replace(state.anchor.data, nil); return true } catch { return false }
                    }) else { throw PersonalRemoteError.changed }
                }
                // rmdir only removes an empty directory.
                _ = directory.withUnsafeFileSystemRepresentation { path in path.map { rmdir($0) } }
                return nil
            case let .verify(file, code):
                let kit = try PersonalRecovery(file: file, code: code)
                guard anchor.data.count >= 105, anchor.data[1..<73] == kit.target.encoded else {
                    throw PersonalRemoteError.changed
                }
                var head = kit.target.native
                let handle = kit.archive.withUnsafeBytes { archive in kit.credential.withUnsafeBytes { secret in
                    bf_native_personal_bootstrap_load(local, wrapping, path, path.count, &head,
                        archive.bindMemory(to: UInt8.self).baseAddress, archive.count,
                        secret.bindMemory(to: UInt8.self).baseAddress, secret.count)
                } }
                guard let handle else { throw PersonalRemoteError.invalidMembership }
                defer { bf_native_personal_bootstrap_free(handle) }
                let output = try PersonalFile.ledger.path(in: directory)
                var result = BFPersonalCheckpoint()
                let complete = bf_native_personal_bootstrap_commit(handle, wrapping, output, output.count, context, {
                    raw, current, history, count in
                    guard let raw, let current, let history, (1...8_388_608).contains(count) else { return false }
                    let state = OwnerSlot.slot(raw)
                    do {
                        let target = try PersonalAccountHead(copying: current.pointee)
                        try state.advance(state.anchor.stage(target, Data(bytes: history, count: count)))
                        return true
                    } catch { return false }
                }, { raw, current in
                    guard let raw, let current else { return false }
                    let state = OwnerSlot.slot(raw)
                    do {
                        let next = try state.anchor.publish(PersonalAccountHead(copying: current.pointee))
                        try state.replace(state.anchor.data, next)
                        state.published = true
                        return true
                    } catch { return false }
                }, &result)
                guard complete, published, kit.target.matches(result) else { throw PersonalRemoteError.changed }
                return nil
            }
        } }
    }
}
#endif

#if BLUEFIN_NATIVE_REMOTE && BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS) && targetEnvironment(macCatalyst)
private struct RecoveryDocument: FileDocument {
    static let readableContentTypes = [UTType.data]
    let file: Data
    init(_ file: Data) { self.file = file }
    init(configuration: ReadConfiguration) throws { throw CocoaError(.fileReadUnsupportedScheme) }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: file)
    }
}

struct PersonalOwnerSetup: View {
    let finished: () -> Void
    @Environment(\.scenePhase) private var phase
    @Environment(\.dismiss) private var dismiss
    @State private var export: RecoveryDocument?
    @State private var showSave = false
    @State private var showOpen = false
    @State private var showDiscard = false
    @State private var reviewCode = ""
    @State private var typed = ""
    @State private var selected: Data?
    @State private var status = ""
    @State private var working = false
    @State private var resume = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                Text("If you lose all your trusted recovery methods, you may permanently lose access to your account.")
                    .font(.headline)
                if !reviewCode.isEmpty {
                    Text("Keep this code separate").font(.title2.bold())
                    Text("Write down all eight groups and keep them offline. Anyone with the code and the file can unlock your recovery key. This file doesn’t include later account changes.")
                    Text(phase == .active ? reviewCode : "Recovery code hidden")
                        .font(.system(.title3, design: .monospaced)).privacySensitive()
                        .fixedSize(horizontal: false, vertical: true)
                    Button("Save encrypted recovery file…") { showSave = true }.bluefinActionStyle()
                    if resume {
                        Button("I saved both separately") {
                            export = nil
                            reviewCode = ""
                            status = ""
                        }.bluefinActionStyle()
                    }
                } else if resume {
                    Text("Verify your backup").font(.title2.bold())
                    Text("Reopen the file you saved and enter the separate recovery code. This finishes setup only on the Mac that started it.")
                    Button(selected == nil ? "Choose recovery file…" : "Choose a different file…") {
                        selected = nil
                        showOpen = true
                    }.bluefinActionStyle()
                    SecureField("Recovery code", text: $typed)
                        .textFieldStyle(.roundedBorder).autocorrectionDisabled().textInputAutocapitalization(.never)
                        .onChange(of: typed) { _, value in if value.count > 96 { typed = "" } }
                    Button("Verify and activate this Mac") {
                        if let selected { perform(.verify(selected, typed)) }
                    }.bluefinActionStyle().disabled(selected == nil || typed.count < 64)
                } else {
                    Text("Your first computer").font(.title2.bold())
                    Text("Create a new personal Bluefin account on this Mac only if you don’t already have one. Your existing library stays connected. Screen sharing stays off until you approve a device.")
                    Text("You’ll need a safe place for an encrypted file and a separate place for a recovery code.")
                    Button("Create new personal account") { perform(.start) }.bluefinActionStyle()
                        .accessibilityIdentifier("preparePersonalOwner")
                    Button("Continue an unfinished setup") { resume = true }.bluefinActionStyle()
                }
                if working { ProgressView("Checking this Mac…") }
                if !status.isEmpty { Text(status).font(.callout) }
                if resume || export != nil {
                    Button("Discard unfinished setup…", role: .destructive) { showDiscard = true }
                }
            }.frame(maxWidth: 560, alignment: .leading).padding().disabled(working)
        }
        .navigationTitle("Set up this Mac")
        .navigationBarBackButtonHidden(working)
        .confirmationDialog("Discard this unfinished setup?", isPresented: $showDiscard) {
            Button("Discard setup", role: .destructive) { perform(.discard) }
        } message: {
            Text("Any recovery file from this unfinished setup will be obsolete. A verified account cannot be removed here.")
        }
        .fileExporter(isPresented: $showSave, document: export, contentType: .data,
                      defaultFilename: "Bluefin Personal Recovery.bfrecovery") { result in
            if case .success = result {
                resume = true
                status = "File saved. Verify both parts before leaving this page."
            }
        }
        .fileImporter(isPresented: $showOpen, allowedContentTypes: [.data]) { result in
            guard let url = try? result.get() else { return }
            Task { @MainActor in
                working = true
                defer { working = false }
                selected = try? await Task.detached { try PersonalRecovery.read(url) }.value
                status = selected == nil ? "Couldn’t read that file. Choose the saved Bluefin recovery file." : ""
            }
        }
        .onChange(of: phase) { _, next in
            if next == .background { clear() }
        }
        .onDisappear { clear() }
    }

    private func clear() {
        reviewCode = ""
        typed = ""
        export = nil
        selected = nil
    }

    @MainActor private func perform(_ action: OwnerSlot.Action) {
        guard !working, phase == .active else { return }
        working = true
        typed = ""
        status = ""
        Task { @MainActor in
            let context = LAContext()
            defer { context.invalidate(); working = false }
            let service = BluefinKeychainServices.service("identity.personal.v1")
            do {
                guard try await context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: action.reason)
                else { throw PersonalRemoteError.locked }
                let create: Bool
                if case .start = action { create = true } else { create = false }
                let links = BluefinDeviceLinks.shared
                guard phase == .active else { throw PersonalRemoteError.changed }
                let installation = try await links.ownerInstallation(create: create)
                guard phase == .active else { throw PersonalRemoteError.changed }
                let result = try await Task.detached(priority: .userInitiated) {
                    try PersonalRemoteAccount.withOwnerSlot(service: service, context: context, create: create) {
                        try $0.run(action, installation: installation)
                    }
                }.value
                clear()
                switch action {
                case .start:
                    guard let result, phase == .active else { throw PersonalRemoteError.changed }
                    reviewCode = result.code
                    export = RecoveryDocument(result.file)
                case .verify:
                    finished()
                    dismiss()
                case .discard:
                    resume = false
                    status = "Unfinished setup discarded."
                }
            } catch {
                switch action {
                case .start: status = "Couldn’t start a new account. Unlock this Mac or continue a previous setup."
                case .verify: status = "Couldn’t verify this setup. Check the file, recovery code and Mac, then try again."
                case .discard: status = "Nothing was discarded. If verification already began, use the original file and code to finish."
                }
            }
        }
    }
}
#endif
