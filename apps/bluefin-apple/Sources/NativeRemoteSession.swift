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
        guard let bytes = Self.installation(seed) else { return nil }
        self.seed = bytes
        self.route = route
        self.relays = relays
    }

    static func installation(_ seed: String) -> Data? {
        let chars = Array(seed.utf8)
        guard chars.count == 64, chars.allSatisfy({ (48...57).contains($0) || (97...102).contains($0) }) else { return nil }
        var bytes = Data(capacity: 32)
        for i in stride(from: 0, to: 64, by: 2) {
            guard let byte = UInt8(String(decoding: chars[i...i+1], as: UTF8.self), radix: 16) else {return nil}
            bytes.append(byte)
        }
        return bytes.contains(where: { $0 != 0 }) ? bytes : nil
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

    static func saved(_ proof: SymmetricKey, link: NativeRemoteLink, hosting: Bool) throws -> SymmetricKey {
        var root = proof.withUnsafeBytes { Data($0) }
        defer { root.resetBytes(in: 0..<root.count) }
        guard var data = NativeRemoteVideo.savedKey(seed: link.seed, root: root, route: link.route, hosting: hosting)
        else { throw CocoaError(.userCancelled) }
        defer { data.resetBytes(in: 0..<data.count) }
        return SymmetricKey(data: data)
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

#if BLUEFIN_BROWSER_REMOTE && os(iOS)
import UIKit
import LocalAuthentication

// Decode only the fixed BFR1 request created by the live Rust call. The
// return URL never supplies the peer, direction, rights or local decision.
struct BrowserRemoteReview {
    let title: String
    let message: String

    init?(_ request: Data, peer: BluefinDevicePeer, pin: Data,
          hosting: Bool, rights: NativeRemoteRights) {
        let bytes = Array(request)
        let offset = hosting ? 38 : 102
        guard bytes.count == 230, bytes.prefix(4).elementsEqual("BFR1".utf8),
              bytes[4] == (hosting ? 1 : 0), bytes[5] == rights.rawValue, bytes[5] <= 3,
              bytes[6..<38].elementsEqual(pin), pin.contains(where: { $0 != 0 }),
              bytes[offset..<(offset + 32)].elementsEqual(peer.endpointID),
              bytes[(offset + 32)..<(offset + 64)].elementsEqual(peer.certificateSHA256),
              bytes[166..<198].contains(where: { $0 != 0 }),
              bytes[198..<230].contains(where: { $0 != 0 }) else { return nil }
        title = hosting ? "Share this screen?" : "View the linked screen?"
        let control = rights.contains(.control) ? "Keyboard and pointer control allowed." : "View only."
        let audio = rights.contains(.sound) ? "System audio included." : "No system audio."
        let code = SHA256.hash(data: request).prefix(6).map { String(format: "%02X", $0) }.joined()
        message = "Linked device \(peer.id.prefix(12).uppercased()). \(control) \(audio) Approve this connection once. Review \(code)."
    }
}

// Only the OS authentication session handles this private return scheme.
// It is deliberately absent from the app's URL handlers and deep links.
@MainActor
private final class BrowserApproval: NSObject, ASWebAuthenticationPresentationContextProviding {
    let anchor: UIWindow
    var session: ASWebAuthenticationSession?
    private var decision: Bool?
    init(_ anchor: UIWindow) { self.anchor = anchor }
    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor { anchor }

    static func configuration() -> (String, Data)? {
        guard let domain = Bundle.main.object(forInfoDictionaryKey:"BluefinRemoteBrowserDomain") as? String,
              let pin = Bundle.main.object(forInfoDictionaryKey:"BluefinRemoteOwnerKey") as? String,
              domain.utf8.count <= 253, domain.contains("."),
              domain.split(separator: ".", omittingEmptySubsequences: false).allSatisfy({
                  (1...63).contains($0.utf8.count) && $0.first != "-" && $0.last != "-" &&
                  $0.utf8.allSatisfy { (97...122).contains($0) || (48...57).contains($0) || $0 == 45 }
              }), pin.utf8.count == 64,
              pin.utf8.allSatisfy({(97...102).contains($0) || (48...57).contains($0)}) else {return nil}
        let chars = Array(pin.utf8)
        var bytes = Data()
        for i in stride(from: 0, to: 64, by: 2) {
            guard let n = UInt8(String(decoding: chars[i...i+1], as: UTF8.self), radix: 16) else {return nil}
            bytes.append(n)
        }
        return bytes.contains(where: {$0 != 0}) ? (domain, bytes) : nil
    }

    static func encode(_ data: Data) -> String {
        data.base64EncodedString().replacingOccurrences(of: "+", with: "-")
            .replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "")
    }

    static func response(_ url: URL?) -> Data? {
        let prefix = "mov.bluefin.remote:/approve#"
        guard let value = url?.absoluteString, value.hasPrefix(prefix),
              value.utf8.count == prefix.count + 214 else {return nil}
        let token = String(value.dropFirst(prefix.count))
        let base = token.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        guard let result = Data(base64Encoded: base + "=="), result.count == 160,
              encode(result) == token else {return nil}
        return result
    }

    private func confirm(_ review: BrowserRemoteReview) async -> Bool {
        guard let root = anchor.rootViewController else { return false }
        var presenter = root
        while let top = presenter.presentedViewController { presenter = top }
        guard !presenter.isBeingDismissed, presenter.viewIfLoaded?.window === anchor else { return false }
        let alert = UIAlertController(title: review.title, message: review.message, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "Cancel", style: .cancel) { [weak self] _ in self?.decision = false })
        alert.addAction(UIAlertAction(title: "Approve once", style: .default) { [weak self] _ in self?.decision = true })
        presenter.present(alert, animated: true)
        while decision == nil || alert.presentingViewController != nil {
            guard !Task.isCancelled, anchor.isKeyWindow, anchor.windowScene?.activationState == .foregroundActive,
                  alert.presentingViewController != nil else {
                alert.dismiss(animated: false)
                return false
            }
            do { try await Task.sleep(for: .milliseconds(80)) }
            catch { alert.dismiss(animated: false); return false }
        }
        guard decision == true, !Task.isCancelled else { return false }
        let owner = LAContext()
        defer { owner.invalidate() }
        return (try? await owner.evaluatePolicy(.deviceOwnerAuthentication,
            localizedReason: review.title + " " + review.message)) == true
    }

    static func approve(_ video: NativeRemoteVideo, domain: String, pin: Data,
                        link: NativeRemoteLink, hosting: Bool) async {
        var request = Data(count:230)
        while !Task.isCancelled {
            if request.withUnsafeMutableBytes({ bf_native_browser_request(video.handle,
                $0.bindMemory(to: UInt8.self).baseAddress) }) { break }
            do { try await Task.sleep(for:.milliseconds(80)) } catch { return }
        }
        guard !Task.isCancelled else {return}
        // An ambiguous presentation window is never selected by enumeration order.
        let windows = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
            .filter { $0.activationState == .foregroundActive }.compactMap { $0.keyWindow }
        guard windows.count == 1, let window = windows.first,
              let route = try? JSONDecoder().decode(BluefinMeshRoute.self, from: link.route),
              BluefinDeviceLinks.shared.remoteLink(for: route.peer) == link,
              let review = BrowserRemoteReview(request, peer: route.peer, pin: pin,
                                               hosting: hosting, rights: video.offered),
              let url = URL(string:"https://\(domain)/remote-approval/#" + encode(request)) else {
            video.stop()
            return
        }
        let provider = BrowserApproval(window)
        guard await provider.confirm(review), !Task.isCancelled,
              window.isKeyWindow, window.windowScene?.activationState == .foregroundActive,
              BluefinDeviceLinks.shared.remoteLink(for: route.peer) == link,
              request.withUnsafeBytes({ bf_native_browser_confirm(video.handle,
                  $0.bindMemory(to: UInt8.self).baseAddress) }) else {
            video.stop()
            return
        }
        let browser = ASWebAuthenticationSession(url:url, callbackURLScheme:"mov.bluefin.remote") { [weak provider] reply, error in
            Task { @MainActor in
                guard let provider, provider.session != nil else {return}
                provider.session = nil
                guard error == nil, provider.anchor.windowScene?.activationState == .foregroundActive,
                      BluefinDeviceLinks.shared.remoteLink(for: route.peer) == link,
                      var bytes = response(reply) else {video.stop(); return}
                defer {bytes.resetBytes(in:0..<bytes.count)}
                if !bytes.withUnsafeBytes({bf_native_browser_answer(video.handle,
                    $0.bindMemory(to: UInt8.self).baseAddress)}) {video.stop()}
            }
        }
        browser.presentationContextProvider = provider
        browser.prefersEphemeralWebBrowserSession = true
        provider.session = browser
        guard browser.start() else { provider.session = nil; video.stop(); return }
        while provider.session != nil && !Task.isCancelled {
            do { try await Task.sleep(for:.milliseconds(100)) } catch { break }
        }
        if provider.session != nil {
            provider.session = nil
            browser.cancel()
        }
    }
}
#endif

private enum RemoteAuthorization: Sendable {
    case native(SymmetricKey)
    #if BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS)
    case personal(PersonalRemoteLease)
    #endif
    #if BLUEFIN_BROWSER_REMOTE && os(iOS)
    case browser(String, Data)
    #endif

    @available(macOS 15, iOS 18, *)
    @MainActor static func authorize(_ controller: AuthorizationController, link: NativeRemoteLink,
                                     saved: Bool, hosting: Bool) async throws -> Self {
        #if BLUEFIN_BROWSER_REMOTE && os(iOS)
        guard !saved, let (domain, pin) = BrowserApproval.configuration() else {throw CocoaError(.featureUnsupported)}
        return .browser(domain, pin)
        #else
        let root = try await NativeRemotePasskey.unlock(controller)
        return .native(try saved ? NativeRemotePasskey.saved(root, link: link, hosting: hosting) : root)
        #endif
    }
}

extension NativeRemoteVideo {
    // Leave the shared Connect executor free to carry other services.
    @MainActor fileprivate func connect(_ link: NativeRemoteLink, key: RemoteAuthorization, fps: UInt32) async -> Bool {
        var approval: Task<Void, Never>?
        #if BLUEFIN_BROWSER_REMOTE && os(iOS)
        if case let .browser(domain, pin) = key {
            approval = Task {
                await BrowserApproval.approve(self, domain: domain, pin: pin, link: link, hosting: fps != 0)
            }
        }
        #endif
        defer {approval?.cancel()}
        return await withTaskCancellationHandler {
            await withCheckedContinuation { continuation in
                DispatchQueue.global(qos: .userInteractive).async { [self] in
                    var proof: Data
                    let browser: Bool
                    switch key {
                    #if BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS)
                    case let .personal(lease):
                        continuation.resume(returning: lease.run(self, link: link, fps: fps))
                        return
                    #endif
                    case let .native(secret):
                        proof = secret.withUnsafeBytes {Data($0)}
                        browser = false
                    #if BLUEFIN_BROWSER_REMOTE && os(iOS)
                    case let .browser(_, pin):
                        proof = pin
                        browser = true
                    #endif
                    }
                    defer { proof.resetBytes(in: 0..<proof.count) }
                    continuation.resume(returning: run(seed: link.seed, proofKey: proof, route: link.route,
                                                        approvedRelays: link.relays, fps: fps, browser: browser))
                }
            }
        } onCancel: { self.stop() }
    }
}

#if os(macOS) || targetEnvironment(macCatalyst)
@preconcurrency import ScreenCaptureKit

// The saved display identity excludes transient coordinates as a sole identifier.
// A display with no serial can be used for an attended share only.
struct RemoteDisplayPin: Codable, Equatable, Sendable {
    let vendor, model, serial: UInt32
    let frame: CGRect

    var valid: Bool {
        vendor != 0 && model != 0 && serial != 0 && serial != UInt32.max &&
            frame.width > 0 && frame.height > 0 && [frame.minX, frame.minY, frame.maxX, frame.maxY].allSatisfy(\.isFinite)
    }

    @MainActor static func pin(_ display: SCDisplay) -> Self? {
        let id = display.displayID
        let value = Self(vendor: CGDisplayVendorNumber(id), model: CGDisplayModelNumber(id),
                         serial: CGDisplaySerialNumber(id), frame: display.frame)
        guard value.valid, CGDisplayIsInMirrorSet(id) == 0, CGDisplayBounds(id) == display.frame else { return nil }
        return value
    }

    @MainActor static func pin(_ filter: SCContentFilter) -> Self? {
        guard #available(macOS 15.2, macCatalyst 18.2, *),
              filter.style == .display, filter.includeMenuBar,
              filter.includedApplications.isEmpty, filter.includedWindows.isEmpty,
              filter.includedDisplays.count == 1, let screen = filter.includedDisplays.first,
              screen.frame.size == filter.contentRect.size else { return nil }
        return pin(screen)
    }

    @MainActor func selection() async throws -> SCContentFilter {
        guard valid, CGPreflightScreenCaptureAccess() else {throw CocoaError(.featureUnsupported)}
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        let candidates = content.displays.filter {
            CGDisplayVendorNumber($0.displayID) == vendor && CGDisplayModelNumber($0.displayID) == model &&
            CGDisplaySerialNumber($0.displayID) == serial
        }
        guard candidates.count == 1, let screen = candidates.first, Self.pin(screen) == self else {
            throw CocoaError(.featureUnsupported)
        }
        let filter = SCContentFilter(display: screen, excludingWindows: [])
        guard Self.pin(filter) == self else {throw CocoaError(.featureUnsupported)}
        return filter
    }
}

// A native Mac scene owns this session and calls stop on loss of its
// selected Connect peer, logout or closing the scene. No screen is captured
// while waiting for the matching viewer to prove possession of the key.
@available(macOS 15, *)
@MainActor
final class NativeRemoteShare: NSObject, SCContentSharingPickerObserver {
    private var input: NativeRemoteHostInput?
    private var video: NativeRemoteVideo?
    private var source: NativeRemoteCapture?
    private var choice: CheckedContinuation<SCContentFilter, Error>?
    private var used = false
    private var retired = false
    private var pickerOwned = false
    private var connected = false
    private var generation = UUID()
    private var streaming = false
    private var savedRights: NativeRemoteRights?
    private var selected: SCContentFilter?

    func stop() {
        retired = true
        input?.stop()
        input = nil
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

    func share(controller: AuthorizationController?, rights: NativeRemoteRights, stayAvailable: Bool,
               restored: (RemoteDisplayPin, SymmetricKey)? = nil,
               save: (@MainActor (RemoteDisplayPin, SymmetricKey, NativeRemoteRights) throws -> Void)? = nil,
               current: @escaping @MainActor () -> NativeRemoteLink?,
               update: @escaping @MainActor @Sendable (String) -> Void) async throws {
        guard !used, !retired, let link = current() else { throw CocoaError(.userCancelled) }
        used = true
        defer { stop(); video = nil; selected = nil; source = nil }
        #if BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS)
        guard restored == nil, save == nil, !stayAvailable else { throw CocoaError(.featureUnsupported) }
        #else
        let key: RemoteAuthorization
        #if BLUEFIN_BROWSER_REMOTE && os(iOS)
        guard restored == nil, save == nil else {throw CocoaError(.featureUnsupported)}
        #endif
        if let restored {
            guard controller == nil, save == nil else {throw CocoaError(.userCancelled)}
            key = .native(restored.1)
        } else {
            guard let controller else {throw CocoaError(.userCancelled)}
            key = try await .authorize(controller, link: link, saved: save != nil, hosting: true)
        }
        #endif
        try Task.checkCancellation()
        guard current() == link, !retired else { throw CancellationError() }
        try await withTaskCancellationHandler {
            if let restored {
                selected = try await restored.0.selection()
            } else {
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
            }
            try Task.checkCancellation()
            guard current() == link, !retired, let selection = selected else { throw CancellationError() }
            let pin = RemoteDisplayPin.pin(selection)
            if save != nil || restored != nil {
                guard let pin, CGPreflightScreenCaptureAccess(), restored == nil || pin == restored?.0 else {
                    update("Saved sharing requires screen recording permission and a full, unmirrored display with a hardware serial number.")
                    throw CocoaError(.featureUnsupported)
                }
                // Use exactly the same complete-display filter for enrolment and restoration.
                self.selected = try await pin.selection()
                guard current() == link, !retired else { throw CancellationError() }
            }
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
            // Only a device-scoped verifier is eligible for protected storage.
            // Recheck the live pin before every new capture and signed grant.
            repeat {
                try Task.checkCancellation()
                guard !retired, current() == link else { throw CancellationError() }
                if save != nil || restored != nil {
                    guard CGPreflightScreenCaptureAccess(), let approved = self.selected,
                          RemoteDisplayPin.pin(approved) == pin else {throw CancellationError()}
                }
                let token = UUID()
                generation = token
                connected = false
                streaming = false
                update("Starting Bluefin Connect…")
                let offered = savedRights ?? rights
                if offered.contains(.control) {
                    guard #available(macCatalyst 18.2, macOS 15.2, *),
                          let device = NativeRemoteHostInput(selection: selection) else {
                        update("Control requires a full, unmirrored display. Allow Bluefin in System Settings → Privacy & Security → Accessibility.")
                        throw CocoaError(.featureUnsupported)
                    }
                    input = device
                }
                #if BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS)
                // Selection and system input permission precede any screen grant.
                let lease = try await PersonalRemoteAccount.authorize(link: link, hosting: true, rights: offered) {
                    !self.retired && current() == link && self.generation == token
                }
                let key = RemoteAuthorization.personal(lease)
                #endif
                let call = NativeRemoteVideo(offered: offered, receive: { [input] _, bytes in
                    input?.receive(bytes) ?? false
                }, bound: { [weak self] _ in
                    Task { @MainActor in
                        guard let self, self.generation == token, !self.retired, self.source != nil, !self.connected else { return }
                        update("Waiting for the selected device to connect…")
                    }
                }, ready: { [weak self] _, _ in
                    Task { @MainActor in
                        guard let self, self.generation == token, !self.retired else {return}
                        guard current() == link, let filter = self.selected,
                              let source = self.source else { self.stop(); return }
                        self.connected = true
                        do {
                            if save != nil || restored != nil {
                                guard let pin, RemoteDisplayPin.pin(filter) == pin, CGPreflightScreenCaptureAccess()
                                else {self.stop(); return}
                            }
                            try await source.start(selection: filter, width: width, height: height)
                            if self.retired || self.generation != token || current() != link {
                                await source.stop()
                            }
                            else {
                                guard let granted = self.video?.permissions, granted.isSubset(of: offered) else {
                                    self.stop()
                                    return
                                }
                                if let save, let pin, self.savedRights == nil {
                                    guard case let .native(scoped) = key else { self.stop();return }
                                    try save(pin, scoped, granted)
                                    self.savedRights = granted
                                }
                                self.streaming = true
                                let mode = granted.contains(.control) ? "Control enabled" : "View only"
                                update("Sharing · " + mode + (granted.contains(.sound) ? " · Sound on" : ""))
                            }
                        } catch { if self.generation == token { self.stop() } }
                    }
                })
                video = call
                let capture = NativeRemoteCapture(call: call, fps: fps)
                source = capture
                let completed = await call.connect(link, key: key, fps: fps)
                // Retire this attempt before reopening a listener. A delayed callback
                // from its capture or picker must never authorize the new call.
                generation = UUID()
                input?.stop()
                input = nil
                video = nil
                source = nil
                let active = streaming
                await capture.stop()
                guard completed else { throw CancellationError() }
                let delay = bf_native_retry_ms(0, active, current() == link, completed, retired || Task.isCancelled)
                guard stayAvailable, delay > 0 else { return }
                update("Disconnected · Ready for this device to reconnect")
                try await Task.sleep(for: .milliseconds(Int(delay)))
            } while !retired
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

private struct NativeControlSurface: UIViewRepresentable {
    let video: NativeRemoteVideo
    let size: CGSize

    func makeUIView(context: Context) -> NativeRemoteControls {
        let view = NativeRemoteControls(frame: .zero)
        view.videoSize = size
        view.send = { [weak video] action in
            guard let video else { return false }
            if video.input(action) {return true}
            video.stop()
            return false
        }
        return view
    }
    func updateUIView(_ view: NativeRemoteControls, context: Context) { view.videoSize = size }
    static func dismantleUIView(_ view: NativeRemoteControls, coordinator: ()) {view.retire()}
}

@MainActor
private final class NativeRemotePlayer: ObservableObject {
    @Published private(set) var surface = NativeRemoteSurface()
    private var generation = UUID()
    private(set) var call: NativeRemoteVideo?
    private var audio = NativeRemoteAudio()
    private(set) var size = CGSize.zero
    enum State: Equatable {
        case authenticating, connecting, buffering, viewing, ended(String)
        var message: String {
            switch self {
            #if BLUEFIN_NATIVE_PERSONAL_REMOTE
            case .authenticating: "Verifying this device…"
            #else
            case .authenticating: "Verifying your passkey…"
            #endif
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
        audio.stop()
    }

    func play(peer: BluefinDevicePeer, links: BluefinDeviceLinks, controller: AuthorizationController, sound: Bool, saved: Bool, requestInput: Bool) async {
        guard !retired, let original = links.remoteLink(for: peer) else {
            state = .ended("This device is unavailable in Connect.")
            return
        }
        do {
            #if BLUEFIN_NATIVE_PERSONAL_REMOTE
            guard !saved else { throw PersonalRemoteError.changed }
            var requested: NativeRemoteRights = requestInput ? [.control] : []
            if sound { requested.insert(.sound) }
            let lease = try await PersonalRemoteAccount.authorize(link: original, hosting: false, rights: requested) {
                !self.retired && original == links.remoteLink(for: peer) && !links.hasRemoteCall
            }
            let key = RemoteAuthorization.personal(lease)
            #else
            let key = try await RemoteAuthorization.authorize(controller, link: original, saved: saved, hosting: false)
            #endif
            var retries: UInt8 = 0
            while !retired && !Task.isCancelled {
                guard original == links.remoteLink(for: peer), !links.hasRemoteCall else {
                    state = .ended("This device has disconnected or is already in use.")
                    return
                }
                let token = UUID()
                generation = token
                var requested: NativeRemoteRights = requestInput ? [.control] : []
                if sound {
                    do {try audio.start(); requested.insert(.sound)}
                    catch {state = .ended("Sound output is unavailable. Try connecting with sound off.");return}
                }
                let video = NativeRemoteVideo(offered: requested, receive: { [audio] pts, pcm in
                    audio.play(pts, pcm)
                }, ready: { [weak self] _, _ in
                    Task { @MainActor in
                        if let self, self.generation == token, !self.retired, self.state == .connecting { self.state = .buffering }
                    }
                }, present: { [surface, audio, weak self] pixel, pts in
                    audio.video(pts)
                    let size = CGSize(width: CVPixelBufferGetWidth(pixel), height: CVPixelBufferGetHeight(pixel))
                    return surface.submit(pixel, pts) {
                        Task { @MainActor [weak self] in
                            if let self, self.generation == token, !self.retired { self.size = size; self.state = .viewing }
                        }
                    }
                })
                call = video
                links.bindRemote(peer, video: video, surfaceStop: { [weak self] in
                    if let self, self.generation == token {self.stop()}
                })
                state = .connecting
                let completed = await video.connect(original, key: key, fps: 0)
                // Invalidate pending decode callbacks before releasing this call.
                let viewed = state == .viewing
                generation = UUID()
                links.releaseRemote(video)
                audio.stop()
                surface.retire()
                call = nil
                let wait = bf_native_retry_ms(retries, viewed, original == links.remoteLink(for: peer),
                                              completed, retired || Task.isCancelled)
                guard saved, wait > 0 else {
                    state = .ended(completed ? "Sharing ended." : "Couldn’t connect. Check that your Mac is sharing with this device.")
                    return
                }
                retries += 1
                state = .connecting
                do { try await Task.sleep(for: .milliseconds(Int(wait))) } catch {return}
                guard !retired, !Task.isCancelled else { return }
                surface = NativeRemoteSurface()
                audio = NativeRemoteAudio()
                size = .zero
            }
        } catch {
            #if BLUEFIN_NATIVE_PERSONAL_REMOTE
            state = .ended((error as? PersonalRemoteError)?.localizedDescription ?? "Remote approval was cancelled.")
            #else
            state = .ended("Passkey verification didn’t finish. Use the same personal Bluefin passkey on both devices.")
            #endif
        }
    }
}

#if targetEnvironment(macCatalyst)
import Security

/// One owner-approved display and viewer. This item is never synchronized or
/// read by the library, discovery, browser or backup paths.
@MainActor final class SavedMacShare: ObservableObject {
    static let shared = SavedMacShare()
    private struct Record: Codable {
        let viewer: BluefinDevicePeer
        let installation: Data
        let display: RemoteDisplayPin
        let rights: UInt8
        let verifier: Data
    }
    private let item: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: "mov.bluefin.remote.saved-host.v1",
        kSecAttrAccount as String: "approved-viewer",
        kSecAttrSynchronizable as String: false,
        kSecUseDataProtectionKeychain as String: true
    ]
    private var current: NativeRemoteShare?
    private var viewer: BluefinDevicePeer?
    private var enrolled = false
    private var suspended = false
    private let disarmed = "BluefinSavedRemoteRemovalPending"

    func suspend() {
        guard let host = current else {return}
        host.stop()
        BluefinDeviceLinks.shared.releaseShare(host)
        current = nil
        viewer = nil
        enrolled = false
        status = nil
    }

    func dismiss() {
        guard !occupied else {return}
        status = nil
    }

    @Published private(set) var status: String?
    var occupied: Bool { current != nil || enrolled }
    private func persist(_ record: Record) throws {
        var clear = try JSONEncoder().encode(record)
        defer { clear.resetBytes(in: 0..<clear.count) }
        let blob = try BluefinCredentialProtection.protect(clear, query: item)
        guard BluefinCredentialProtection.sealed(blob) else {throw CocoaError(.featureUnsupported)}
        var add = item
        add[kSecValueData as String] = blob
        add[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        guard SecItemAdd(add as CFDictionary, nil) == errSecSuccess else {throw CocoaError(.fileWriteNoPermission)}
        enrolled = true
    }

    private func read() throws -> Record? {
        var request = item
        request[kSecReturnData as String] = true
        request[kSecMatchLimit as String] = kSecMatchLimitOne
        var value: CFTypeRef?
        let result = SecItemCopyMatching(request as CFDictionary, &value)
        if result == errSecItemNotFound { return nil }
        guard result == errSecSuccess, let data = value as? Data,
              BluefinCredentialProtection.sealed(data) else { throw CocoaError(.fileReadNoPermission) }
        var clear = try BluefinCredentialProtection.open(data, query: item, limit: 4096)
        defer { clear.resetBytes(in: 0..<clear.count) }
        let record = try JSONDecoder().decode(Record.self, from: clear)
        guard record.verifier.count == 32, record.installation.count == 32,
              record.display.valid, record.rights <= 3 else {throw CocoaError(.coderReadCorrupt)}
        return record
    }

    // Revoke the local listener before touching storage. Keep a visible
    // retry action if a locked or inaccessible Keychain prevents deletion.
    @discardableResult func revoke() -> Bool {
        UserDefaults.standard.set(true, forKey: disarmed)
        suspended = true
        current?.stop()
        current = nil
        viewer = nil
        let result = SecItemDelete(item as CFDictionary)
        guard result == errSecSuccess || result == errSecItemNotFound else {
            enrolled = true
            status = "Stopped here. Unlock the Mac and retry removal before reopening Bluefin."
            return false
        }
        UserDefaults.standard.removeObject(forKey: disarmed)
        enrolled = false
        status = nil
        return true
    }

    func forget(_ peer: BluefinDevicePeer) throws {
        if try viewer == peer || read()?.viewer == peer {
            guard revoke() else {throw CocoaError(.fileWriteNoPermission)}
        }
    }

    func restore(_ links: BluefinDeviceLinks) {
        guard Bundle.main.object(forInfoDictionaryKey: "BluefinPasskeyRelyingPartyID") as? String == "bluefin.mov" else {return}
        if UserDefaults.standard.bool(forKey: disarmed) {revoke(); return}
        guard !suspended, !occupied, !links.meshPaused, !links.hasRemoteCall else { return }
        do {
            guard let saved = try read() else {return}
            enrolled = true
            viewer = saved.viewer
            guard let link = links.remoteLink(for: saved.viewer),
                  Data(SHA256.hash(data: link.seed)) == saved.installation else {
                status = "Saved sharing is paused. The approved Connect device is unavailable."
                return
            }
            start(peer: saved.viewer, links: links, rights: .init(rawValue: saved.rights),
                  controller: nil, restored: (saved.display, SymmetricKey(data: saved.verifier)))
        } catch {
            status = "Saved sharing is locked or unreadable. No desktop is being shared."
        }
    }

    func enroll(peer: BluefinDevicePeer, links: BluefinDeviceLinks,
                rights: NativeRemoteRights, controller: AuthorizationController) {
        guard !occupied, !links.hasRemoteCall, !UserDefaults.standard.bool(forKey: disarmed) else {return}
        do {
            guard try read() == nil else {
                enrolled = true
                status = "Remove the saved share before granting a new one."
                return
            }
        } catch {
            status = "Unlock the Mac to manage saved sharing."
            return
        }
        suspended = false
        start(peer: peer, links: links, rights: rights, controller: controller, restored: nil)
    }

    private func start(peer: BluefinDevicePeer, links: BluefinDeviceLinks, rights: NativeRemoteRights,
                       controller: AuthorizationController?, restored: (RemoteDisplayPin, SymmetricKey)?) {
        guard let link = links.remoteLink(for: peer) else {return}
        let host = NativeRemoteShare()
        current = host
        viewer = peer
        links.bindShare(peer, host: host)
        status = restored == nil ? "Verifying your passkey…" : "Checking the saved display…"
        Task { @MainActor in
            defer {
                links.releaseShare(host)
                if current === host {
                    current = nil
                    if enrolled {
                        status = "Saved sharing stopped. Remove the saved share or retry after checking permissions."
                    } else if status?.hasPrefix("Saved sharing requires") != true {
                        status = "Sharing ended without saving access."
                    }
                }
            }
            do {
                let save: @MainActor (RemoteDisplayPin, SymmetricKey, NativeRemoteRights) throws -> Void = {
                    pin, key, agreed in
                    guard self.current === host, !self.suspended,
                          links.remoteLink(for: peer) == link else {throw CancellationError()}
                    if !self.enrolled {
                        try self.persist(Record(viewer: peer, installation: Data(SHA256.hash(data: link.seed)),
                                                display: pin, rights: agreed.rawValue,
                                                verifier: key.withUnsafeBytes { Data($0) }))
                    }
                }
                try await host.share(controller: controller, rights: rights, stayAvailable: true,
                    restored: restored, save: restored == nil ? save : nil,
                    current: { links.remoteLink(for: peer) }) { message in
                        if self.current === host {self.status = message}
                    }
            } catch { host.stop() }
        }
    }

    func retry() {
        guard current == nil && enrolled && !suspended else {return}
        enrolled = false
        restore(.shared)
    }
    var canRetry: Bool { current == nil && enrolled && !suspended }
}

struct SavedShareStatus: View {
    @ObservedObject private var share = SavedMacShare.shared
    var body: some View {
        if let status = share.status {
            HStack {
                Label(status, systemImage: "display.2").font(.callout)
                if share.canRetry { Button("Retry") {share.retry()} }
                if share.occupied {
                    Button("Stop and remove", role: .destructive) {share.revoke()}
                } else {
                    Button("Dismiss") {share.dismiss()}
                }
            }.padding(10).background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
        }
    }
}
#endif


@MainActor
struct NativeRemoteDevices: View {
    @ObservedObject private var links = BluefinDeviceLinks.shared
    @State private var selection: BluefinDevicePeer?
    @State private var listen = false
    @State private var requestInput = false
    @State private var savedViewer = false
    #if targetEnvironment(macCatalyst)
    @Environment(\.authorizationController) private var controller
    @Environment(\.scenePhase) private var phase
    @State private var host: NativeRemoteShare?
    @State private var notice = ""
    @State private var allowInput = false
    @State private var shareSound = false
    @State private var stayAvailable = false
    @State private var saveAfterLogin = false
    @ObservedObject private var savedShare = SavedMacShare.shared

    private func share(_ peer: BluefinDevicePeer) {
        guard host == nil else {return}
        var rights: NativeRemoteRights = []
        if allowInput { rights.insert(.control) }
        if shareSound { rights.insert(.sound) }
        let resume = stayAvailable
        stayAvailable = false
        allowInput = false
        shareSound = false
        if saveAfterLogin {
            saveAfterLogin = false
            notice = ""
            savedShare.enroll(peer: peer, links: links, rights: rights, controller: controller)
            return
        }
        let session = NativeRemoteShare()
        host = session
        links.bindShare(peer, host: session)
        #if BLUEFIN_NATIVE_PERSONAL_REMOTE
        notice = "Preparing screen sharing…"
        #else
        notice = "Verifying your passkey…"
        #endif
        Task { @MainActor in
            defer {
                links.releaseShare(session)
                if host === session {host = nil}
            }
            do {
                try await session.share(controller: controller, rights: rights, stayAvailable: resume, current: {links.remoteLink(for: peer)}) { message in
                    if host === session {notice = message}
                }
                notice = "Sharing ended."
            } catch {
                #if BLUEFIN_NATIVE_PERSONAL_REMOTE
                if let problem = error as? PersonalRemoteError { notice = problem.localizedDescription; return }
                #endif
                if !notice.hasPrefix("Control requires") {notice = "Screen sharing stopped."}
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
                #if BLUEFIN_NATIVE_PERSONAL_REMOTE
                Text("Choose a computer sharing its screen with you. Bluefin verifies the connection on this device.")
                    .font(.subheadline).foregroundStyle(.secondary)
                #else
                Text("View a shared screen using your personal passkey. Library access alone can’t start a session.")
                    .font(.subheadline).foregroundStyle(.secondary)
                #endif
                Toggle("Play shared sound", isOn: $listen)
                Toggle("Request keyboard and pointer control", isOn: $requestInput)
                    .accessibilityIdentifier("remoteRequestControl")
                #if BLUEFIN_BROWSER_REMOTE
                Text("Choose the same sound and control settings on both devices. Approve this connection in your system browser on each device.")
                    .font(.footnote).foregroundStyle(.secondary)
                #elseif !BLUEFIN_NATIVE_PERSONAL_REMOTE
                Toggle("Connect to a saved Mac share", isOn: $savedViewer)
                #endif
                #if targetEnvironment(macCatalyst)
                if host == nil && !savedShare.occupied {
                    GroupBox("When sharing this Mac") {
                        VStack(alignment: .leading, spacing: 8) {
                            Toggle("Share system sound", isOn: $shareSound)
                            if shareSound {
                                Text("Other apps may be audible even when you share just one window. Your microphone stays off.")
                                    .font(.footnote).foregroundStyle(.secondary)
                            }
                            #if !BLUEFIN_BROWSER_REMOTE && !BLUEFIN_NATIVE_PERSONAL_REMOTE
                            Toggle("Restore sharing when Bluefin opens", isOn: $saveAfterLogin)
                            if saveAfterLogin {
                                Text("After you sign in to this Mac and open Bluefin, this entire display can be shared again with the same device. Choose a full display and turn on ‘Connect to a saved Mac share’ on the viewer. Use Stop and remove to revoke access.")
                                    .font(.footnote).foregroundStyle(.secondary)
                            } else {
                                Toggle("Allow this device to reconnect", isOn: $stayAvailable)
                            }
                            if stayAvailable && !saveAfterLogin {
                                Text("Keep this share open between connections. Stop sharing or leave Remote to end access.")
                                    .font(.footnote).foregroundStyle(.secondary)
                            }
                            #elseif BLUEFIN_NATIVE_PERSONAL_REMOTE
                            Text("This share lasts up to one hour. Stop sharing to disconnect immediately.")
                                .font(.footnote).foregroundStyle(.secondary)
                            #endif
                            Toggle("Allow keyboard and pointer control", isOn: $allowInput)
                            if allowInput {
                                Text("Choose a full display. The viewer can control this Mac, including the focused app. Stop sharing to revoke access.")
                                    .font(.footnote).foregroundStyle(.secondary)
                            }
                        }
                    }
                }
                #endif
                ForEach(links.peers) { peer in
                        NativeRemoteDeviceRow(peer: peer, available: links.remoteLink(for: peer) != nil, view: {selection = peer}, share: {
                            #if targetEnvironment(macCatalyst)
                            share(peer)
                            #endif
                        })
                        #if targetEnvironment(macCatalyst)
                        .disabled(host != nil || savedShare.occupied)
                        #endif
                }
            }
            #if targetEnvironment(macCatalyst)
            if !notice.isEmpty { Text(notice).foregroundStyle(.secondary) }
            if let host { Button("Stop sharing", role: .destructive) {host.stop()} }
            #endif
        }
        .fullScreenCover(item: $selection) { NativeRemoteViewer(peer: $0, links: links, sound: listen, saved: savedViewer, requestInput: requestInput) }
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
                Text(peer.id.prefix(12).uppercased()).font(.caption.monospaced()).foregroundStyle(.secondary)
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
    let sound: Bool
    let saved: Bool
    let requestInput: Bool
    @State private var attempt = UUID()
    var body: some View {
        NativeRemoteAttempt(peer: peer, links: links, sound: sound, saved: saved, requestInput: requestInput) { attempt = UUID() }
            .id(attempt)
    }
}

@MainActor
private struct NativeRemoteAttempt: View {
    let peer: BluefinDevicePeer
    let links: BluefinDeviceLinks
    let sound: Bool
    let saved: Bool
    let requestInput: Bool
    let reconnect: () -> Void
    @State private var control = false
    @Environment(\.authorizationController) private var controller
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @StateObject private var player = NativeRemotePlayer()
    var body: some View {
        ZStack {
            NativeRemoteCanvas(surface: player.surface).id(ObjectIdentifier(player.surface)).ignoresSafeArea()
            if control, player.state == .viewing, let video = player.call, video.permissions.contains(.control) {
                NativeControlSurface(video: video, size: player.size).ignoresSafeArea()
            }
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
            HStack {
                if player.state == .viewing, let video = player.call {
                    if video.permissions.contains(.sound) {
                        Image(systemName: "speaker.wave.2").accessibilityLabel("Sound on")
                    }
                    if video.permissions.contains(.control) {
                        Button(control ? "View only" : "Control") {control.toggle()}
                            .accessibilityIdentifier("remoteToggleControl")
                    }
                }
                Button("Disconnect", role: .destructive) { player.stop(); dismiss() }
            }.padding().background(.ultraThinMaterial, in: Capsule()).padding()
        }
        .task { await player.play(peer: peer, links: links, controller: controller, sound: sound, saved: saved, requestInput: requestInput) }
        .onChange(of: player.state) { _, state in
            #if BLUEFIN_NATIVE_PERSONAL_REMOTE
            control = state == .viewing && requestInput && player.call?.permissions.contains(.control) == true
            #else
            if state != .viewing { control = false }
            #endif
        }
        .onChange(of: phase) { _, phase in
            if phase == .background { player.stop(); dismiss() }
        }
        .onDisappear { player.stop() }
    }
}
#endif
#endif
