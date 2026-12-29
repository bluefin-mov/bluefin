#if BLUEFIN_NATIVE_REMOTE && (os(iOS) || os(macOS))
import Foundation
import AuthenticationServices
import CryptoKit
import SwiftUI

// Construct only from the current, confirmed Connect journal. Neither the
// device seed nor the directory entry can replace the passkey assertion.
struct NativeRemoteLink: Sendable, Equatable {
    let seed: Data
    let route: Data
    let relays: Data

    init?(seed: String, route: Data, relays: Data) {
        let chars = Array(seed.utf8)
        guard chars.count == 64, chars.allSatisfy({ (48...57).contains($0) || (97...102).contains($0) }) else { return nil }
        var bytes = Data(capacity: 32)
        for i in stride(from: 0, to: 64, by: 2) {
            guard let byte = UInt8(String(decoding: chars[i...i+1], as: UTF8.self), radix: 16) else {return nil}
            bytes.append(byte)
        }
        self.seed = bytes
        self.route = route
        self.relays = relays
    }
}

@available(macOS 15, iOS 18, *)
enum NativeRemotePasskey {
    private static let rp = "bluefin.mov"
    private static let origin = "https://bluefin.mov"

    private struct Assertion: Decodable {
        let type: String
        let challenge: String
        let origin: String
        let crossOrigin: Bool?
    }

    // AuthenticationServices supplies the assertion. Bind this exact response
    // to the request before deriving the key used in the peer proof.
    static func matches(_ clientData: Data, challenge: Data) -> Bool {
        guard challenge.count == 32, clientData.count <= 8192,
              let data = try? JSONDecoder().decode(Assertion.self, from: clientData),
              data.type == "webauthn.get", data.origin == origin, data.crossOrigin != true else {return false}
        let expected = challenge.base64EncodedString()
            .replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
        return data.challenge == expected
    }

    // Same PRF salt, credential ID encoding and HKDF scope as vault.js.
    static func key(_ material: SymmetricKey, id: Data, authenticator: Data) throws -> SymmetricKey {
        guard !id.isEmpty, id.count <= 1023, material.bitCount == 256,
              authenticator.count >= 37, authenticator[authenticator.startIndex + 32] & 5 == 5,
              authenticator.prefix(32).elementsEqual(SHA256.hash(data: Data(rp.utf8))) else {
            throw CocoaError(.userCancelled)
        }
        let salt = try JSONSerialization.data(withJSONObject: [origin, id.base64EncodedString(), "bluefin/remote/1"],
                                              options: [.withoutEscapingSlashes])
        return HKDF<SHA256>.deriveKey(inputKeyMaterial: material, salt: salt,
            info: Data("Bluefin Remote session proof v1".utf8), outputByteCount: 32)
    }

    @MainActor static func unlock(_ controller: AuthorizationController) async throws -> SymmetricKey {
        guard Bundle.main.object(forInfoDictionaryKey: "BluefinPasskeyRelyingPartyID") as? String == rp else {
            throw CocoaError(.featureUnsupported)
        }
        let challenge = SymmetricKey(size: .bits256).withUnsafeBytes { Data($0) }
        let request = ASAuthorizationPlatformPublicKeyCredentialProvider(relyingPartyIdentifier: rp)
            .createCredentialAssertionRequest(challenge: challenge)
        request.userVerificationPreference = .required
        request.prf = .inputValues(.init(saltInput1: Data(("bluefin/library-return/1 " + origin).utf8)))
        guard case .passkeyAssertion(let assertion) = try await controller.performRequest(request),
              matches(assertion.rawClientDataJSON, challenge: challenge),
              let material = assertion.prf?.first else {throw CocoaError(.userCancelled)}
        try Task.checkCancellation()
        return try key(material, id: assertion.credentialID, authenticator: assertion.rawAuthenticatorData)
    }
}

extension NativeRemoteVideo {
    // Leave the shared Connect executor free to carry other services.
    func connect(_ link: NativeRemoteLink, key: SymmetricKey, fps: UInt32) async -> Bool {
        await withTaskCancellationHandler {
            await withCheckedContinuation { continuation in
                DispatchQueue.global(qos: .userInteractive).async { [self] in
                    var proof = key.withUnsafeBytes { Data($0) }
                    defer { proof.resetBytes(in: 0..<proof.count) }
                    continuation.resume(returning: run(seed: link.seed, proofKey: proof, route: link.route,
                                                        approvedRelays: link.relays, fps: fps))
                }
            }
        } onCancel: { self.stop() }
    }
}

#if os(macOS) || targetEnvironment(macCatalyst)
@preconcurrency import ScreenCaptureKit

// A native Mac scene owns this session and calls stop on loss of its
// selected Connect peer, logout or closing the scene. No screen is captured
// while waiting for the matching viewer to prove possession of the key.
@available(macOS 15, *)
@MainActor
final class NativeRemoteShare: NSObject, SCContentSharingPickerObserver {
    private var video: NativeRemoteVideo?
    private var source: NativeRemoteCapture?
    private var choice: CheckedContinuation<SCContentFilter, Error>?
    private var used = false
    private var retired = false
    private var pickerOwned = false
    private var connected = false
    private var selected: SCContentFilter?

    func stop() {
        retired = true
        video?.stop()
        let pending = choice
        choice = nil
        pending?.resume(throwing: CancellationError())
        if pickerOwned {
            let picker = SCContentSharingPicker.shared
            picker.remove(self)
            picker.isActive = false
            pickerOwned = false
        }
    }

    func share(controller: AuthorizationController,
               current: @escaping @MainActor () -> NativeRemoteLink?,
               update: @escaping @MainActor @Sendable (String) -> Void) async throws {
        guard !used, !retired, let link = current() else { throw CocoaError(.userCancelled) }
        used = true
        defer { stop(); video = nil; selected = nil; source = nil }
        let key = try await NativeRemotePasskey.unlock(controller)
        try Task.checkCancellation()
        guard current() == link, !retired else { throw CancellationError() }
        try await withTaskCancellationHandler {
            let picker = SCContentSharingPicker.shared
            guard !picker.isActive else { throw CocoaError(.featureUnsupported) }
            pickerOwned = true
            picker.add(self)
            picker.isActive = true
            update("Choose a screen or window to share.")
            selected = try await withCheckedThrowingContinuation { pending in
                choice = pending
                picker.present()
            }
            try Task.checkCancellation()
            guard current() == link, !retired, let selection = selected else { throw CancellationError() }
            let size = selection.contentRect.size
            let scale = CGFloat(selection.pointPixelScale)
            let x = size.width * scale, y = size.height * scale
            guard x.isFinite, y.isFinite, x >= 2, y >= 2, x <= 65536, y <= 65536 else {
                throw CocoaError(.featureUnsupported)
            }
            let factor = min(1, 4096 / max(x,y), sqrt(CGFloat(4096 * 2304) / (x*y)))
            let width = Int(x * factor / 2) * 2, height = Int(y * factor / 2) * 2
            guard width > 0, height > 0 else { throw CocoaError(.featureUnsupported) }
            let fps: UInt32 = width * height > 1920 * 1080 ? 60 : 120
            update("Starting Bluefin Connect…")
            let call = NativeRemoteVideo(bound: { [weak self] _ in
                Task { @MainActor in
                    guard let self, !self.retired, self.source != nil, !self.connected else { return }
                    update("Waiting for the selected device to connect…")
                }
            }, ready: { [weak self] _, _ in
                Task { @MainActor in
                    guard let self, !self.retired, current() == link, let filter = self.selected,
                          let source = self.source else { self?.stop(); return }
                    self.connected = true
                    do {
                        try await source.start(selection: filter, width: width, height: height)
                        if self.retired { await source.stop() }
                        else { update("Sharing with the selected device · View only") }
                    } catch { self.stop() }
                }
            })
            video = call
            let capture = NativeRemoteCapture(call: call, fps: fps)
            source = capture
            let completed = await call.connect(link, key: key, fps: fps)
            stop()
            await capture.stop()
            guard completed else { throw CancellationError() }
        } onCancel: { Task { @MainActor in self.stop() } }
    }

    nonisolated func contentSharingPicker(_ picker: SCContentSharingPicker,
                                         didCancelFor stream: SCStream?) {
        Task { @MainActor in self.stop() }
    }
    nonisolated func contentSharingPickerStartDidFailWithError(_ error: Error) {
        Task { @MainActor in self.stop() }
    }
    nonisolated func contentSharingPicker(_ picker: SCContentSharingPicker, didUpdateWith filter: SCContentFilter,
                                         for stream: SCStream?) {
        // Never broaden an existing grant when the picker changes selection.
        Task { @MainActor in
            guard let pending = self.choice else { self.stop(); return }
            self.choice = nil
            pending.resume(returning: filter)
        }
    }
}
#endif

#if os(iOS)
import AVFoundation
import UIKit

// Receipts cover successful decode and submission, never physical scan-out.
// Skip only on the display side when backpressured. Decode every reference.
private final class NativeRemoteSurface: @unchecked Sendable {
    @MainActor let layer = AVSampleBufferDisplayLayer()
    private let renderer: AVSampleBufferVideoRenderer
    private let lock = NSLock()
    private var stopped = false
    private var hasEnqueued = false

    @MainActor init() {
        layer.videoGravity = .resizeAspect
        renderer = layer.sampleBufferRenderer
    }

    func retire() {
        lock.withLock { stopped = true; renderer.flush(removingDisplayedImage: true) }
    }

    func submit(_ pixel: CVPixelBuffer, _ pts: Int64, firstFrame: () -> Void) -> Bool {
        lock.withLock {
            guard !stopped, renderer.status != .failed else {return false}
            guard renderer.isReadyForMoreMediaData else {return true}
            var format: CMVideoFormatDescription?
            guard CMVideoFormatDescriptionCreateForImageBuffer(allocator: kCFAllocatorDefault, imageBuffer: pixel,
                                                               formatDescriptionOut: &format) == noErr, let format else {return false}
            var timing = CMSampleTimingInfo(duration: .invalid, presentationTimeStamp: CMTime(value: pts, timescale: 1_000_000),
                                            decodeTimeStamp: .invalid)
            var sample: CMSampleBuffer?
            guard CMSampleBufferCreateReadyWithImageBuffer(allocator: kCFAllocatorDefault, imageBuffer: pixel,
                formatDescription: format, sampleTiming: &timing, sampleBufferOut: &sample) == noErr, let sample,
                let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: true) as? [NSMutableDictionary],
                let first = attachments.first else {return false}
            first[kCMSampleAttachmentKey_DisplayImmediately] = true
            renderer.enqueue(sample)
            if !hasEnqueued { hasEnqueued = true; firstFrame() }
            return true
        }
    }
}

private struct NativeRemoteCanvas: UIViewRepresentable {
    let surface: NativeRemoteSurface
    final class Canvas: UIView {
        override func layoutSubviews() {
            super.layoutSubviews()
            layer.sublayers?.first?.frame = bounds
        }
    }
    func makeUIView(context: Context) -> Canvas {
        let view = Canvas()
        view.backgroundColor = .black
        view.layer.addSublayer(surface.layer)
        return view
    }
    func updateUIView(_ view: Canvas, context: Context) { view.setNeedsLayout() }
}

@MainActor
private final class NativeRemotePlayer: ObservableObject {
    let surface = NativeRemoteSurface()
    private var call: NativeRemoteVideo?
    enum State: Equatable {
        case authenticating, connecting, buffering, viewing, ended(String)
        var message: String {
            switch self {
            case .authenticating: "Verifying your passkey…"
            case .connecting: "Connecting to your computer…"
            case .buffering: "Waiting for the first frame…"
            case .viewing: ""
            case .ended(let message): message
            }
        }
    }
    @Published private(set) var state = State.authenticating
    private var retired = false

    func stop() {
        guard !retired else {return}
        retired = true
        call?.stop()
        surface.retire()
    }

    func play(peer: BluefinDevicePeer, links: BluefinDeviceLinks, controller: AuthorizationController) async {
        guard !retired, let original = links.remoteLink(for: peer) else {
            state = .ended("This device is unavailable in Connect.")
            return
        }
        do {
            let key = try await NativeRemotePasskey.unlock(controller)
            guard !retired, !Task.isCancelled, original == links.remoteLink(for: peer) else {
                state = .ended("This device has disconnected.")
                return
            }
            let video = NativeRemoteVideo(ready: { [weak self] _, _ in
                Task { @MainActor in
                    if let self, !self.retired, self.state == .connecting { self.state = .buffering }
                }
            }, present: { [surface, weak self] pixel, pts in
                surface.submit(pixel, pts) {
                    Task { @MainActor [weak self] in
                        if let self, !self.retired { self.state = .viewing }
                    }
                }
            })
            call = video
            links.bindRemote(peer, video: video, surfaceStop: { [weak self] in self?.stop() })
            defer { links.releaseRemote(video); stop(); call = nil }
            state = .connecting
            let completed = await video.connect(original, key: key, fps: 0)
            state = .ended(completed ? "Sharing ended." : "Couldn’t connect. Check that your Mac is sharing with this device.")
        } catch {
            state = .ended("Passkey verification didn’t finish. Use the same personal Bluefin passkey on both devices.")
        }
    }
}

@MainActor
struct NativeRemoteDevices: View {
    @ObservedObject private var links = BluefinDeviceLinks.shared
    @State private var selection: BluefinDevicePeer?
    #if targetEnvironment(macCatalyst)
    @Environment(\.authorizationController) private var controller
    @Environment(\.scenePhase) private var phase
    @State private var host: NativeRemoteShare?
    @State private var notice = ""

    private func share(_ peer: BluefinDevicePeer) {
        guard host == nil else {return}
        let session = NativeRemoteShare()
        host = session
        links.bindShare(peer, host: session)
        notice = "Verifying your passkey…"
        Task { @MainActor in
            defer {
                links.releaseShare(session)
                if host === session {host = nil}
            }
            do {
                try await session.share(controller: controller, current: {links.remoteLink(for: peer)}) { message in
                    if host === session {notice = message}
                }
                notice = "Sharing ended."
            } catch {
                notice = "Screen sharing stopped."
            }
        }
    }
    #endif
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if links.meshPaused {
                Label("Resume Bluefin Connect to use Remote.", systemImage: "pause.circle")
            } else if links.peers.isEmpty {
                Label("Link your computer in Bluefin Connect to see it here.", systemImage: "desktopcomputer")
            } else {
                Text("View a shared screen using your personal passkey. Library access alone can’t start a session.")
                    .font(.subheadline).foregroundStyle(.secondary)
                ForEach(links.peers) { peer in
                        NativeRemoteDeviceRow(peer: peer, available: links.remoteLink(for: peer) != nil, view: {selection = peer}, share: {
                            #if targetEnvironment(macCatalyst)
                            share(peer)
                            #endif
                        })
                        #if targetEnvironment(macCatalyst)
                        .disabled(host != nil)
                        #endif
                }
            }
            #if targetEnvironment(macCatalyst)
            if !notice.isEmpty { Text(notice).foregroundStyle(.secondary) }
            if let host { Button("Stop sharing", role: .destructive) {host.stop()} }
            #endif
        }
        .fullScreenCover(item: $selection) { NativeRemoteViewer(peer: $0, links: links) }
        #if targetEnvironment(macCatalyst)
        .onDisappear {host?.stop()}
        .onChange(of: phase) { _, value in if value == .background {host?.stop()} }
        #endif
    }
}

private struct NativeRemoteDeviceRow: View {
    let peer: BluefinDevicePeer
    let available: Bool
    let view: () -> Void
    let share: () -> Void
    @AppStorage private var alias: String
    @State private var editing = false
    @State private var draft = ""
    init(peer: BluefinDevicePeer, available: Bool, view: @escaping () -> Void, share: @escaping () -> Void) {
        self.peer = peer
        self.available = available
        self.view = view
        self.share = share
        let key = SHA256.hash(data: Data(peer.endpointID + peer.certificateSHA256))
        _alias = AppStorage(wrappedValue: "", "remote.name." + Data(key).base64EncodedString())
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Label(alias.isEmpty ? "Linked device" : alias, systemImage: "desktopcomputer")
                    .font(.headline).lineLimit(1)
                Text(peer.id.prefix(8).uppercased()).font(.caption.monospaced()).foregroundStyle(.secondary)
                Spacer()
                Button {draft = alias;editing = true} label: { Image(systemName: "pencil") }
                    .accessibilityLabel("Name this device")
            }
            if available {
                HStack {
                    Button(action: view) { Label("View screen", systemImage: "rectangle.on.rectangle") }
                        .buttonStyle(.borderedProminent).accessibilityIdentifier("remoteViewScreen")
                    #if targetEnvironment(macCatalyst)
                    Button("Share this Mac", action: share)
                        .buttonStyle(.bordered).accessibilityIdentifier("remoteShareMac")
                    #endif
                }
            } else {
                Label("No current Connect route", systemImage: "network.slash")
                    .foregroundStyle(.secondary).font(.subheadline)
            }
        }
        .padding().background(.thinMaterial, in: RoundedRectangle(cornerRadius: 16))
        .alert("Name this device", isPresented: $editing) {
            TextField("Device name", text: $draft)
            Button("Save") { alias = String(draft.trimmingCharacters(in: .whitespacesAndNewlines).prefix(48)) }
            Button("Cancel", role: .cancel) {}
        }
    }
}

@MainActor
private struct NativeRemoteViewer: View {
    let peer: BluefinDevicePeer
    let links: BluefinDeviceLinks
    @State private var attempt = UUID()
    var body: some View {
        NativeRemoteAttempt(peer: peer, links: links) { attempt = UUID() }
            .id(attempt)
    }
}

@MainActor
private struct NativeRemoteAttempt: View {
    let peer: BluefinDevicePeer
    let links: BluefinDeviceLinks
    let reconnect: () -> Void
    @Environment(\.authorizationController) private var controller
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @StateObject private var player = NativeRemotePlayer()
    var body: some View {
        ZStack {
            NativeRemoteCanvas(surface: player.surface).ignoresSafeArea()
            if player.state != .viewing {
                VStack(spacing: 16) {
                    Text(player.state.message).foregroundStyle(.white).multilineTextAlignment(.center)
                    if case .ended = player.state {
                        Button("Reconnect") { player.stop(); reconnect() }
                            .buttonStyle(.borderedProminent).disabled(phase != .active)
                            .accessibilityIdentifier("remoteReconnect")
                    } else {
                        ProgressView().tint(.white)
                    }
                }.padding()
            }
        }
        .overlay(alignment: .topTrailing) {
            Button("Disconnect") { player.stop(); dismiss() }
                .padding().background(.ultraThinMaterial, in: Capsule()).padding()
        }
        .task { await player.play(peer: peer, links: links, controller: controller) }
        .onChange(of: phase) { _, phase in
            if phase == .background { player.stop(); dismiss() }
        }
        .onDisappear { player.stop() }
    }
}
#endif
#endif
