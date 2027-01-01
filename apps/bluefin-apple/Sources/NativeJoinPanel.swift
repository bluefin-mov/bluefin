#if BLUEFIN_NATIVE_REMOTE && BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS)
import CryptoKit
import SwiftUI

// Only displayed by the native listener after it has opened the approved
// administrator Ledger. There is no URL handler, paste path or web import.
// This is an untrusted preview, never a grant or a protected account.
private struct JoinDisplay {
    static let prefix = "BF-LOCAL-1."
    let prior: PersonalAccountHead
    let route: Data

    var code: String {
        Self.prefix + (prior.encoded + route).base64EncodedString()
    }

    var comparison: String {
        let digest = Array(SHA256.hash(data: prior.encoded + route).prefix(16))
        return stride(from: 0, to: 16, by: 2).map {
            String(format: "%02X%02X", digest[$0], digest[$0+1])
        }.joined(separator: " ")
    }

    init(route: Data, prior: PersonalAccountHead) throws {
        guard (1...2048).contains(route.count) else { throw PersonalRemoteError.changed }
        self.prior = prior
        self.route = route
    }

    init(scanned value: String, expected: BluefinDevicePeer) throws {
        guard value.utf8.count <= 3072, value.hasPrefix(Self.prefix),
              let data = Data(base64Encoded: String(value.dropFirst(Self.prefix.count))),
              data.count > 72 else { throw PersonalRemoteError.changed }
        try self.init(route: Data(data.dropFirst(72)), prior: PersonalAccountHead(encoded: data.prefix(72)))
        let address = try JSONDecoder().decode(BluefinMeshRoute.self, from: route)
        guard code == value, address.peer == expected,
              !address.relay_urls.isEmpty || !address.direct_addresses.isEmpty,
              address.relay_urls.count <= 2, address.direct_addresses.count <= 4,
              address.relay_urls.allSatisfy(BluefinMeshRoute.approvedRelays.contains)
        else { throw PersonalRemoteError.changed }
    }
}

// Created only after the person compares both physical displays. The worker
// additionally requires fresh local authentication and then pins the prior
// checkpoint before requesting any network offer.
struct InPersonCheckpoint: Sendable {
    let prior: PersonalAccountHead
    let peer: BluefinDevicePeer
    let route: Data
    let shortCode: String
    fileprivate init(matched display: JoinDisplay, peer: BluefinDevicePeer) {
        prior = display.prior
        self.peer = peer
        route = display.route
        shortCode = display.comparison
    }
}

struct PersonalJoinScreen: View {
    let peer: BluefinDevicePeer
    let finished: () -> Void
    @ObservedObject private var links = BluefinDeviceLinks.shared
    @Environment(\.scenePhase) private var phase
    @Environment(\.dismiss) private var dismiss
    @State private var scan = false
    @State private var preview: JoinDisplay?
    @State private var symbol: CGImage?
    @State private var review: NativeJoinReview?
    @State private var answer: CheckedContinuation<Bool, Never>?
    @State private var expiry: Task<Void, Never>?
    @State private var work: Task<Void, Never>?
    @State private var token: UUID?
    @State private var notice = ""
    @State private var completed = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                RemoteLinkedDeviceSummary(peer: peer)
                if completed {
                    Label("Membership verified", systemImage: "checkmark.circle")
                    Text("Choose this device in Remote to start sharing. Screen access needs a separate approval on the computer.")
                    Button("Done") { dismiss() }.bluefinActionStyle()
                } else if let review {
                    Text(review.role == .administrator ? "Approve this device?" : "Join this personal account?")
                        .font(.title2.bold())
                    Text("Personal membership only. This does not share a desktop or your library.")
                    Text("Device " + review.member.prefix(12).map { String(format: "%02X", $0) }.joined())
                        .font(.caption.monospaced())
                    Button(review.role == .administrator ? "Approve device" : "Request approval") {
                        finishReview(true)
                    }.bluefinActionStyle()
                } else if let preview {
                    if let symbol {
                        Image(decorative: symbol, scale: 1).resizable().interpolation(.none)
                            .aspectRatio(contentMode: .fit).frame(maxWidth: 380)
                    }
                    Text("Compare every group on this phone and your own computer. Never use a code someone sent you.")
                    Text(preview.comparison).font(.headline.monospaced()).textSelection(.disabled)
                    #if !targetEnvironment(macCatalyst)
                    if work == nil {
                        Button("I verified both screens") {
                            run(.viewer, approved: InPersonCheckpoint(matched: preview, peer: peer))
                        }.bluefinActionStyle()
                    }
                    #endif
                } else if work == nil {
                    #if targetEnvironment(macCatalyst)
                    Text("Use a personal administrator account to approve your linked phone. Keep both devices nearby.")
                    Button("Show approval code") { run(.administrator) }.bluefinActionStyle()
                    #else
                    Text("On your own computer, open Bluefin → Remote → Personal devices. Choose this phone and show its approval code.")
                    Button("Scan my computer") { scan = true }.bluefinActionStyle()
                    Button("Resume interrupted approval") { run(.viewer) }.bluefinActionStyle()
                    #endif
                }
                if work != nil && review == nil { ProgressView("Waiting for your other device…") }
                if !notice.isEmpty { Text(notice).font(.callout) }
                if !completed {
                    Button("Cancel") { end(); dismiss() }.bluefinActionStyle()
                }
            }.padding()
        }
        .navigationTitle("Personal devices")
        #if !targetEnvironment(macCatalyst)
        .sheet(isPresented: $scan) {
            MeshCameraScanner { value in
                scan = false
                do {
                    preview = try JoinDisplay(scanned: value, expected: peer)
                    notice = ""
                } catch { notice = "Scan the code on the linked computer you selected." }
            } failure: { message in scan = false; notice = message }
        }
        #endif
        .onChange(of: phase) { if phase == .background { end() } }
        .onChange(of: links.remoteLink(for: peer)) { end() }
        .onDisappear { if !scan { end() } }
        .privacySensitive()
    }

    private func finishReview(_ accepted: Bool) {
        expiry?.cancel()
        expiry = nil
        let reply = answer
        answer = nil
        review = nil
        reply?.resume(returning: accepted)
    }

    private func end() {
        token = nil
        work?.cancel()
        work = nil
        finishReview(false)
        preview = nil
        symbol = nil
    }

    private func run(_ role: PersonalJoinIntent.Role, approved: InPersonCheckpoint? = nil) {
        guard work == nil, phase == .active, let link = links.remoteLink(for: peer) else {
            notice = "Reconnect this device in Bluefin Connect first."
            return
        }
        let id = UUID()
        token = id
        notice = ""
        preview = nil
        work = Task { @MainActor in
            defer { if token == id { end() } }
            do {
                try await NativeJoinSession.run(peer: peer, role: role, approved: approved) { route, anchor in
                    guard token == id else { return }
                    guard let display = try? JoinDisplay(route: route, prior: anchor) else {
                        notice = "This computer couldn’t prepare an approval code."
                        end()
                        return
                    }
                    preview = display
                    Task { @MainActor in
                        do {
                            let rendered = try await RustBridge.qrPresentation(for: display.code, appearance: .light)
                            guard token == id, review == nil else { return }
                            symbol = try rendered.vector.scanImage()
                        } catch {
                            guard token == id else { return }
                            notice = "Couldn’t show the approval code. Try again."
                            end()
                        }
                    }
                } confirm: { details in
                    guard token == id, !Task.isCancelled, phase == .active,
                          links.remoteLink(for: peer) == link else { return false }
                    preview = nil
                    symbol = nil
                    return await withCheckedContinuation { reply in
                        answer = reply
                        review = details
                        expiry = Task { @MainActor in
                            do { try await Task.sleep(for: .seconds(75)) } catch { return }
                            guard token == id, !Task.isCancelled else { return }
                            end()
                            notice = "Approval expired. Start again on both devices."
                        }
                    }
                }
                guard token == id else { return }
                completed = true
                finished()
            } catch {
                guard token == id else { return }
                notice = (error as? PersonalRemoteError)?.localizedDescription ?? "Approval did not finish. Retry with this device."
            }
        }
    }
}
#endif
