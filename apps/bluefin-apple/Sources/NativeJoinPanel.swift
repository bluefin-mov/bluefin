#if BLUEFIN_NATIVE_REMOTE && BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS)
import CryptoKit
import SwiftUI

extension BluefinDevicePeer {
    // Match Connect's browser_pairing_label for comparison only. Native
    // admission uses both complete pins and the live signed request.
    var browserApprovalLabel: String {
        let certificate = certificateSHA256.prefix(6).map { String(format: "%02x", $0) }.joined()
        return "Bluefin \(id.prefix(8)) · \(certificate)"
    }
}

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
    @State private var completed: NativeJoinSession.Outcome?
    @State private var waitingForBrowser = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                RemoteLinkedDeviceSummary(peer: peer)
                #if targetEnvironment(macCatalyst)
                Text(verbatim: peer.browserApprovalLabel).font(.headline.monospaced())
                #endif
                if let completed {
                    switch completed {
                    case .personal:
                        Label("Membership verified", systemImage: "checkmark.circle")
                        Text("Choose this device in Remote to start sharing. Screen access needs a separate approval on the computer.")
                    case .browserReceipt:
                        Label("Browser approval sent", systemImage: "checkmark.circle")
                        Text("Check the browser for its receipt. If it didn’t arrive, request approval again from the same browser. Library access requires a separate grant.")
                    case .browserReconciled:
                        Label("Saved approval recovered", systemImage: "checkmark.circle")
                        Text("Choose Review browser again and repeat the request in the same browser to receive its receipt.")
                    }
                    Button("Done") { dismiss() }.bluefinActionStyle()
                } else if let review {
                    if let server = review.server {
                        Text("Approve this browser?").font(.title2.bold())
                        Text("Compare both groups above with the browser where you just requested approval. Browser membership grants no library, Remote or administrator access.")
                        Text("Library server " + server).font(.caption.monospaced())
                        Text("Account " + review.account.account.prefix(12).map { String(format: "%02X", $0) }.joined())
                            .font(.caption.monospaced())
                        Text("Installation " + review.installation.prefix(12).map { String(format: "%02X", $0) }.joined())
                            .font(.caption.monospaced())
                        Text("Review " + review.decision.prefix(6).map { String(format: "%02X", $0) }.joined())
                            .font(.caption.monospaced())
                    } else {
                        Text(review.role == .administrator ? "Approve this device?" : "Join this personal account?")
                            .font(.title2.bold())
                        Text("Personal membership only. This does not share a desktop or your library.")
                    }
                    Text("Device " + review.member.prefix(12).map { String(format: "%02X", $0) }.joined())
                        .font(.caption.monospaced())
                    if review.role == .browser {
                        Button("Approve browser") { finishReview(true) }
                            .bluefinActionStyle().accessibilityIdentifier("confirmBrowserMembership")
                    } else {
                        Button(review.role == .administrator ? "Approve device" : "Request approval") {
                            finishReview(true)
                        }.bluefinActionStyle()
                    }
                } else if waitingForBrowser {
                    Text("On the paired browser, open Connect and choose Request browser approval for this Mac. Keep both screens open.")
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
                    Divider()
                    Text("For a remembered browser, open the intended library on this Mac first. Review the paired browser separately.")
                    Button("Review browser") { run(.browser) }
                        .bluefinActionStyle().accessibilityIdentifier("reviewBrowserMembership")
                    #else
                    Text("On your own computer, open Bluefin → Remote → Personal devices. Choose this phone and show its approval code.")
                    Button("Scan my computer") { scan = true }.bluefinActionStyle()
                    Button("Resume interrupted approval") { run(.viewer) }.bluefinActionStyle()
                    #endif
                }
                if work != nil && review == nil { ProgressView("Waiting for your other device…") }
                if !notice.isEmpty { Text(notice).font(.callout) }
                if completed == nil {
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
        .onChange(of: links.enrollmentLink(for: peer, role: .browser)) { if waitingForBrowser { end() } }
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
        waitingForBrowser = false
        finishReview(false)
        preview = nil
        symbol = nil
    }

    private func run(_ role: PersonalJoinIntent.Role, approved: InPersonCheckpoint? = nil) {
        guard work == nil, phase == .active, let link = links.enrollmentLink(for: peer, role: role) else {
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
                let outcome = try await NativeJoinSession.run(peer: peer, role: role, approved: approved) { route, anchor in
                    guard token == id else { return }
                    if role == .browser {
                        waitingForBrowser = true
                        return
                    }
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
                          links.enrollmentLink(for: peer, role: role) == link else { return false }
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
                completed = outcome
                finished()
            } catch {
                guard token == id else { return }
                if role == .browser {
                    notice = "Browser approval is unconfirmed. Check the current library and your administrator account, then retry with the same browser."
                } else {
                    notice = (error as? PersonalRemoteError)?.localizedDescription ?? "Approval did not finish. Retry with this device."
                }
            }
        }
    }
}
#endif
