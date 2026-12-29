import SwiftUI
import Foundation
#if !os(tvOS)
import WebKit
#endif
#if os(iOS) && !targetEnvironment(macCatalyst)
import SafariServices
#endif

/// Public navigation only. The browser owns the passkey and linked devices.
enum PersonalRemote {
    static let url = URL(string: "https://bluefin.mov/#remote")!
}

struct RemoteDestination: Identifiable {
    let url: URL
    let hostID: UInt32?
    let appID: UInt32?
    // A reconnect to the same URL still requires a new confirmation.
    let id = UUID()
    func mayOpen(address: String, review: UUID?, active: Bool) -> Bool {
        active && review == id && RemoteDestination(address)?.url == url
    }
    var authority: String { (url.host ?? "") + (url.port.map { ":\($0)" } ?? "") }

    init?(_ address: String) {
        guard address.utf8.count <= 512,
              address.range(of: #"^https://[a-zA-Z0-9.-]+(?::[1-9][0-9]{0,4})?/(stream\.html\?hostId=(0|[1-9][0-9]{0,9})&appId=(0|[1-9][0-9]{0,9}))\z"#, options: .regularExpression) != nil,
              var parts = URLComponents(string: address), let host = parts.host?.lowercased(),
              host != PersonalRemote.url.host, host.utf8.count <= 253, (parts.port ?? 443) <= 65535,
              parts.url?.absoluteString == address else { return nil }
        let labels = host.split(separator: ".", omittingEmptySubsequences: false)
        guard let last = labels.last, labels.allSatisfy({
            (1...63).contains($0.utf8.count) && !$0.hasPrefix("-") && !$0.hasSuffix("-")
        }) else { return nil }
        // Reject numeric shorthand before a browser can reinterpret the
        // address. The reviewed authority is also the one used for login.
        if last.allSatisfy(\.isNumber) || (last.hasPrefix("0x") && last.dropFirst(2).allSatisfy(\.isHexDigit)) {
            guard labels.count == 4, labels.allSatisfy({ UInt8($0).map(String.init) == String($0) }) else { return nil }
        }
        parts.host = host
        if parts.port == 443 { parts.port = nil }
        guard let url = parts.url else { return nil }
        self.url = url
        if let fields = parts.queryItems {
            guard fields.count == 2, let host = UInt32(fields[0].value ?? ""),
                  let app = UInt32(fields[1].value ?? "") else { return nil }
            hostID = host
            appID = app
        } else {
            return nil
        }
    }
}

/// Local callback ownership. A completed or cancelled operation cannot affect
/// a new connection, even when the platform delivers its callback late.
struct RemoteSessionOwnership {
    final class Ticket { fileprivate init() {} }
    private(set) var current: Ticket?
    mutating func begin() -> Ticket { let ticket = Ticket(); current = ticket; return ticket }
    mutating func stop() { current = nil }
    func owns(_ ticket: Ticket) -> Bool { current === ticket }
}

// Only the six actions exposed on the remote surface can reach the gateway.
enum RemoteKey: UInt8, CaseIterable {
    case select = 13, space = 32, left = 37, up = 38, right = 39, down = 40
    enum Action: UInt8 { case press = 3, release = 4 }

    @MainActor func sendIfAuthorized(_ allowed: () -> Bool, send: (Data) async throws -> Void) async throws {
        guard !Task.isCancelled, allowed() else { return }
        try await send(packet(.press))
        // Release on the same transport even if focus or freshness changed.
        try await send(packet(.release))
    }

    func packet(_ action: Action) -> Data {
        Data([0,6,2,14,0,0,0,0,10,action.rawValue,0,0,0,0,rawValue,0,0,0,0])
    }
}

// JSONSerialization bridges true to NSNumber(1). A codec must be a number.
struct RemoteGatewayEvent: Decodable {
    private enum Field: String, CodingKey { case response = "Response", error = "HostError" }
    private struct Setup: Decodable {
        let video_codec, audio_sample_rate, audio_channel_count, audio_samples_per_frame: Int
    }
    let audioFrames: Int?

    init(from decoder: Decoder) throws {
        let fields = try decoder.container(keyedBy: Field.self)
        guard !fields.contains(.error) else { throw URLError(.badServerResponse) }
        guard fields.contains(.response) else { audioFrames = nil; return }
        let setup = try fields.decode(Setup.self, forKey: .response)
        guard setup.video_codec == 1, setup.audio_sample_rate == 48000,
              setup.audio_channel_count == 2, Self.validFrames(setup.audio_samples_per_frame)
        else { throw URLError(.cannotDecodeContentData) }
        audioFrames = setup.audio_samples_per_frame
    }

    static func validFrames(_ frames: Int) -> Bool {
        [120,240,480,960,1920,2880].contains(frames)
    }
}

enum RemoteInputFreshness {
    static func allows(lastFrame: TimeInterval?, now: TimeInterval) -> Bool {
        guard let lastFrame else { return false }
        let age = now - lastFrame
        return age >= 0 && age < 1
    }
}

/// Convert one Moonlight Annex B access unit to length-prefixed H.264.
/// Parameter sets and metadata alone cannot start or sustain a session.
struct RemoteVideoPacket {
    private(set) var frame = Data()
    private(set) var sps = Data()
    private(set) var pps = Data()

    init?(_ packet: Data, waitingForKeyframe: Bool) throws {
        let invalid = URLError(.cannotDecodeContentData)
        guard packet.startIndex == 0, (11...4_194_310).contains(packet.count),
              packet.first == 1, packet[1] <= 1 else { throw invalid }
        if waitingForKeyframe && packet[1] != 1 { return nil }
        let prefix = Data([0,0,1])
        var next = packet.range(of:prefix, in:6..<packet.endIndex)
        var hasSlice = false, hasIDR = false
        frame.reserveCapacity(packet.count)
        var count = 0
        while let marker = next {
            count += 1
            guard count <= 1024 else { throw invalid }
            let start = marker.upperBound
            next = packet.range(of:prefix, in:start..<packet.endIndex)
            var end = next?.lowerBound ?? packet.endIndex
            while end > start && packet[end-1] == 0 { end -= 1 }
            guard end > start else { throw invalid }
            let kind = packet[start] & 31
            if kind == 1 || kind == 5 {
                guard end - start > 1 else { throw invalid }
                hasSlice = true
                if kind == 5 { hasIDR = true }
            }
            switch kind {
            case 7, 8:
                guard end - start <= 65535 else { throw invalid }
                if kind == 7 { sps = packet.subdata(in:start..<end) }
                else { pps = packet.subdata(in:start..<end) }
            default:
                var length = UInt32(end-start).bigEndian
                withUnsafeBytes(of:&length) { frame.append(contentsOf:$0) }
                frame.append(packet[start..<end])
            }
        }
        guard count > 0 else { throw invalid }
        guard hasSlice, !waitingForKeyframe || hasIDR else { return nil }
    }
}

struct RemoteView: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    #if !os(tvOS)
    @Environment(\.openURL) private var openURL
    @State private var notice = ""
    #endif
    #if os(iOS) && !targetEnvironment(macCatalyst)
    @State private var safari = RemoteSafariAnchor.Presenter()
    #endif

    var body: some View {
        ScrollView {
            #if os(tvOS)
            HStack(alignment: .top, spacing: 56) {
                BluefinQrCode(text: PersonalRemote.url.absoluteString, maximumArtworkWidth: 320)
                    .frame(width: 360)
                    .accessibilityIdentifier("personalRemoteQR")
                    .focusSection()
                choices.focusSection()
            }
            .frame(maxWidth: 1360).padding(40)
            .onExitCommand { dismiss() }
            #else
            choices.frame(maxWidth: 600).padding(24)
            #endif
        }
    }

    private var choices: some View {
        VStack(alignment: .leading, spacing: 18) {
            Text("Remote").font(.largeTitle.bold())
            Label("Your devices", systemImage: "key.fill")
                .font(.title2.bold()).accessibilityAddTraits(.isHeader)
            #if os(tvOS)
            Text("Scan with your phone’s camera or open this link on a computer. Personal Remote runs on that device. Apple TV has no web browser.")
            Text(verbatim: PersonalRemote.url.absoluteString).font(.headline)
            #endif
            #if BLUEFIN_NATIVE_REMOTE && os(iOS)
            #if BLUEFIN_BROWSER_REMOTE
            NativeRemoteDevices()
            #else
            if Bundle.main.object(forInfoDictionaryKey: "BluefinPasskeyRelyingPartyID") as? String == "bluefin.mov" {
                NativeRemoteDevices()
            }
            #endif
            #endif
            #if BLUEFIN_NATIVE_REMOTE && os(iOS)
            DisclosureGroup("Browser and gateway options") {
                otherConnections
            }
            #else
            otherConnections
            #endif
            Button("Done") { dismiss() }.bluefinActionStyle()
        }
    }

    private var otherConnections: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Unlock bluefin.mov on both devices with the same personal passkey. Choose your device in Remote. If it’s missing, link it in Connect.")
            #if !os(tvOS)
            browserActions
            #endif
            Divider()
            Text("Optional gateway").font(.headline).accessibilityAddTraits(.isHeader)
            #if os(tvOS)
            Text("To view a desktop on this TV, use your own paired Moonlight Web gateway and its separate account.")
            #else
            Text("Already have a paired Moonlight Web gateway? It uses a separate account.")
                .foregroundStyle(.secondary)
            #endif
            NavigationLink {
                RemoteGatewayView()
            } label: {
                Label("Use Moonlight Web", systemImage: "desktopcomputer")
            }
            .bluefinActionStyle()
            .accessibilityIdentifier("openRemoteGateway")
        }
    }

    #if !os(tvOS)
    @ViewBuilder private var browserActions: some View {
        #if os(iOS) && !targetEnvironment(macCatalyst)
        Button {
            guard phase == .active else { return }
            notice = safari.open() ? "" : "Couldn’t open Remote here. Try your default browser."
        } label: {
            Label("Open personal Remote", systemImage: "safari")
        }
        .bluefinActionStyle(primary: true)
        .background(RemoteSafariAnchor(presenter: safari))
        .accessibilityIdentifier("openPersonalRemote")
        #endif
        Button {
            guard phase == .active else { return }
            notice = ""
            openURL(PersonalRemote.url) { accepted in
                if !accepted { notice = "Couldn’t open the browser. Paste the link into Safari." }
            }
        } label: {
            Label("Open in default browser", systemImage: "arrow.up.right.square")
        }
        #if os(iOS) && !targetEnvironment(macCatalyst)
        .bluefinActionStyle()
        #else
        .bluefinActionStyle(primary: true)
        #endif
        .accessibilityIdentifier("openRemoteInBrowser")
        Text("Already linked in Safari? Paste this link into the Safari profile you used to link your devices.")
            .font(.subheadline).foregroundStyle(.secondary)
        Text(verbatim: PersonalRemote.url.absoluteString).textSelection(.enabled)
        #if os(iOS) || os(visionOS)
        Button {
            guard phase == .active else { return }
            UIPasteboard.general.setItems([["public.utf8-plain-text": PersonalRemote.url.absoluteString]],
                                          options: [.localOnly: true])
            notice = "Link copied for Safari."
        } label: {
            Label("Copy link for Safari", systemImage: "doc.on.doc")
        }
        .accessibilityIdentifier("copyPersonalRemote")
        #endif
        if !notice.isEmpty { Text(notice).font(.callout) }
    }
    #endif
}

#if os(iOS) && !targetEnvironment(macCatalyst)
// Only the anchor is a child of SwiftUI. Present Safari itself modally in
// this window, with its standard origin display and dismissal controls.
private struct RemoteSafariAnchor: UIViewControllerRepresentable {
    @MainActor final class Presenter {
        weak var anchor: UIViewController?

        func open() -> Bool {
            guard let anchor, anchor.viewIfLoaded?.window?.windowScene?.activationState == .foregroundActive,
                  anchor.presentedViewController == nil else { return false }
            let browser = SFSafariViewController(url: PersonalRemote.url)
            anchor.present(browser, animated: true)
            return browser.presentingViewController != nil
        }
    }

    let presenter: Presenter
    func makeUIViewController(context: Context) -> UIViewController {
        let anchor = UIViewController()
        anchor.view.backgroundColor = .clear
        presenter.anchor = anchor
        return anchor
    }
    func updateUIViewController(_ controller: UIViewController, context: Context) {}
}
#endif

private struct RemoteGatewayView: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @State private var address = ""
    @State private var destination: RemoteDestination?
    @State private var issue = ""
    @State private var review: RemoteDestination?
    @State private var pendingReview: UUID?
    #if os(tvOS)
    @State private var username = ""
    @State private var password = ""
    #endif

    var body: some View {
        VStack {
            if let target = destination {
                HStack {
                    Text(verbatim: target.authority).lineLimit(1)
                    Spacer()
                    Button("Disconnect") { destination = nil }
                        .accessibilityIdentifier("disconnectRemote")
                }.padding(.horizontal)
                #if os(tvOS)
                TVDesktop(target: target, username: username, password: $password).id(target.id)
                #else
                RemoteSurface(target: target) { message in
                    guard destination?.id == target.id else { return }
                    issue = message
                    destination = nil
                }.id(target.id)
                #endif
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: 18) {
                        Text("Moonlight Web gateway").font(.largeTitle.bold())
                        Text("Use a dedicated gateway account for your own computer. Respect service terms and capture restrictions.")
                        #if os(tvOS)
                        Text("Paste your paired Moonlight Web Desktop link. Enable WebSocket transport and stereo audio on your private gateway.")
                        #else
                        Text("Enter your paired Moonlight Web Desktop HTTPS link with /stream.html?hostId=1&appId=2.")
                        #endif
                        TextField("Desktop link", text: $address)
                            .disableAutocorrection(true)
                            .onChange(of: address) { _ in
                                issue = ""
                                #if os(tvOS)
                                password = ""
                                #endif
                            }
                            #if os(iOS) || os(visionOS)
                            .textInputAutocapitalization(.never).keyboardType(.URL)
                            #endif
                        #if os(tvOS)
                        TextField("Gateway username", text: $username)
                        SecureField("Gateway password", text: $password)
                        #endif
                        if !issue.isEmpty { Text(issue).foregroundStyle(.secondary) }
                        Button("Review connection") {
                            guard let target = RemoteDestination(address) else {
                                issue = "Use a valid HTTPS desktop link without credentials or extra parameters."
                                return
                            }
                            #if os(tvOS)
                            guard !username.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, !password.isEmpty else {
                                issue = "Enter your gateway username and password."
                                return
                            }
                            #endif
                            pendingReview = target.id
                            review = target
                        }.accessibilityIdentifier("reviewRemote")
                        Button("Back to Remote") { dismiss() }
                    }.padding().frame(maxWidth: 860)
                }
            }
        }
        .alert(item: $review) { target in
            let mapping: String
            if let host = target.hostID, let app = target.appID {
                mapping = "Desktop host ID \(host), app ID \(app)"
            } else {
                mapping = "Desktop"
            }
            return Alert(title: Text("Connect to this computer?"),
                         message: Text(verbatim: "\(target.authority)\n\(mapping)\n\nVerify the address and mapping. Use a dedicated gateway account. The site receives your input and disconnecting leaves the host signed in."),
                         primaryButton: .default(Text("Connect")) {
                guard target.mayOpen(address: address, review: pendingReview, active: phase == .active) else { return }
                pendingReview = nil
                issue = ""
                destination = target
            }, secondaryButton: .cancel {
                if pendingReview == target.id { pendingReview = nil }
            })
        }
        .onChange(of: phase) { value in
            if value != .active {
                destination = nil
                pendingReview = nil
                review = nil
                #if os(tvOS)
                password = ""
                #endif
            }
        }
        #if os(tvOS)
        .onExitCommand {
            if destination != nil { destination = nil }
            else { dismiss() }
        }
        #endif
        .onDisappear {
            destination = nil
            pendingReview = nil
            review = nil
            #if os(tvOS)
            password = ""
            #endif
        }
    }
}

#if !os(tvOS)
// A disposable WebKit surface, independent of GPUI and all native library bridges.
#if os(macOS)
private typealias RemoteRepresentable = NSViewRepresentable
#else
private typealias RemoteRepresentable = UIViewRepresentable
#endif
private struct RemoteSurface: RemoteRepresentable {
    let target: RemoteDestination
    let failed: (String) -> Void
    func makeCoordinator() -> Delegate { Delegate(target.url, failed) }
    @MainActor final class Delegate: NSObject, WKNavigationDelegate, WKUIDelegate {
        let url: URL
        let fail: (String) -> Void
        init(_ url: URL, _ fail: @escaping (String) -> Void) { self.url = url; self.fail = fail }
        func webView(_ view: WKWebView, decidePolicyFor action: WKNavigationAction,
                     decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
            decisionHandler(action.targetFrame?.isMainFrame == true && action.request.url == url ? .allow : .cancel)
        }
        func webView(_ view: WKWebView, decidePolicyFor response: WKNavigationResponse,
                     decisionHandler: @escaping (WKNavigationResponsePolicy) -> Void) {
            let status = (response.response as? HTTPURLResponse)?.statusCode ?? 0
            let allowed = response.isForMainFrame && response.response.url == url &&
                response.canShowMIMEType && (200..<300).contains(status)
            decisionHandler(allowed ? .allow : .cancel)
            if response.isForMainFrame && !allowed { fail("The gateway did not return the requested desktop.") }
        }
        func webView(_ view: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
            fail("The desktop could not open. Check the gateway address, network and TLS certificate.")
        }
        func webView(_ view: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
            fail("The desktop could not finish loading. Check the gateway and network.")
        }
        func webViewWebContentProcessDidTerminate(_ view: WKWebView) { fail("The desktop closed.") }
        @available(macOS 12, iOS 15, *)
        func webView(_ webView: WKWebView, requestMediaCapturePermissionFor origin: WKSecurityOrigin,
                     initiatedByFrame frame: WKFrameInfo, type: WKMediaCaptureType,
                     decisionHandler: @escaping (WKPermissionDecision) -> Void) { decisionHandler(.deny) }
    }
    private func make(_ context: Context) -> WKWebView {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.preferences.javaScriptCanOpenWindowsAutomatically = false
        config.allowsAirPlayForMediaPlayback = false
        config.mediaTypesRequiringUserActionForPlayback = []
        #if !os(macOS)
        config.allowsInlineMediaPlayback = true
        config.allowsPictureInPictureMediaPlayback = false
        #endif
        let view = WKWebView(frame: .zero, configuration: config)
        view.navigationDelegate = context.coordinator
        view.uiDelegate = context.coordinator
        view.load(URLRequest(url: target.url, cachePolicy: .reloadIgnoringLocalCacheData))
        return view
    }
    private static func stop(_ view: WKWebView) {
        view.navigationDelegate = nil
        view.uiDelegate = nil
        view.stopLoading()
        view.pauseAllMediaPlayback()
        view.loadHTMLString("", baseURL: nil)
    }
    #if os(macOS)
    func makeNSView(context: Context) -> WKWebView { make(context) }
    func updateNSView(_ view: WKWebView, context: Context) {}
    static func dismantleNSView(_ view: WKWebView, coordinator: Delegate) { stop(view) }
    #else
    func makeUIView(context: Context) -> WKWebView { make(context) }
    func updateUIView(_ view: WKWebView, context: Context) {}
    static func dismantleUIView(_ view: WKWebView, coordinator: Delegate) { stop(view) }
    #endif
}
#endif

#if os(tvOS)
import AVFoundation
import UIKit

// Decode one negotiated stereo Opus packet at a time. The converter must
// see each packet exactly once, including when it requests more input.
final class RemoteOpus {
    let output: AVAudioFormat
    let frames: AVAudioFrameCount
    private let input: AVAudioCompressedBuffer
    private let converter: AVAudioConverter

    init?(frames: Int) {
        guard RemoteGatewayEvent.validFrames(frames) else { return nil }
        self.frames = AVAudioFrameCount(frames)
        var format = AudioStreamBasicDescription(mSampleRate: 48000, mFormatID: kAudioFormatOpus,
            mFormatFlags: 0, mBytesPerPacket: 0, mFramesPerPacket: self.frames,
            mBytesPerFrame: 0, mChannelsPerFrame: 2, mBitsPerChannel: 0, mReserved: 0)
        guard let source = AVAudioFormat(streamDescription: &format),
              let output = AVAudioFormat(standardFormatWithSampleRate: 48000, channels: 2),
              let converter = AVAudioConverter(from: source, to: output) else { return nil }
        self.output = output
        self.converter = converter
        converter.primeMethod = .none
        input = AVAudioCompressedBuffer(format: source, packetCapacity: 1, maximumPacketSize: 8192)
    }

    func decode(_ packet: Data) -> AVAudioPCMBuffer? {
        guard packet.first == 2, (2...8193).contains(packet.count),
              let pcm = AVAudioPCMBuffer(pcmFormat: output, frameCapacity: frames),
              let description = input.packetDescriptions else { return nil }
        let count = packet.count - 1
        packet.copyBytes(to: input.data.assumingMemoryBound(to: UInt8.self), from: 1..<packet.count)
        input.packetCount = 1
        input.byteLength = UInt32(count)
        description.pointee = AudioStreamPacketDescription(mStartOffset: 0,
            mVariableFramesInPacket: frames, mDataByteSize: UInt32(count))
        var sent = false
        var error: NSError?
        let result = converter.convert(to: pcm, error: &error) { [input] _, status in
            if sent { status.pointee = .noDataNow; return nil }
            sent = true
            status.pointee = .haveData
            return input
        }
        return result != .error && pcm.frameLength == frames ? pcm : nil
    }
}

@MainActor private final class TVRemoteAudio {
    private let decoder: RemoteOpus
    private let engine = AVAudioEngine()
    private let player = AVAudioPlayerNode()
    private var queued: AVAudioFrameCount = 0

    init?(frames: Int) {
        guard let decoder = RemoteOpus(frames: frames) else { return nil }
        self.decoder = decoder
        engine.attach(player)
        engine.connect(player, to: engine.mainMixerNode, format: decoder.output)
        do {
            try engine.start()
        } catch {
            return nil
        }
    }

    func submit(_ packet: Data) {
        // Bound scheduled sound to 80 ms. Drop excess packets during a
        // network burst instead of letting audio lag behind the desktop.
        guard engine.isRunning, queued + decoder.frames <= 3840,
              let pcm = decoder.decode(packet) else { return }
        let count = pcm.frameLength
        queued += count
        player.scheduleBuffer(pcm, completionCallbackType: .dataRendered) { [weak self] _ in
            Task { @MainActor in
                guard let self else { return }
                self.queued -= count
            }
        }
        if !player.isPlaying { player.play() }
    }

    func stop() {
        player.stop()
        engine.stop()
    }
}

// tvOS has no WKWebView. Consume the same gateway's bounded WebSocket
// packet format directly, submitting compressed frames to AVFoundation.
private struct TVDesktop: View {
    let target: RemoteDestination
    let username: String
    @Binding var password: String
    @StateObject private var session = TVRemoteSession()
    @Environment(\.scenePhase) private var phase
    @FocusState private var desktopFocused: Bool
    var body: some View {
        VStack {
            Button { session.tap(.select) } label: {
                TVSurface(layer: session.layer)
                    .overlay(Text(session.status).foregroundStyle(.white))
            }
                .buttonStyle(.plain)
                .focused($desktopFocused)
                .onChange(of: desktopFocused && phase == .active, initial: true) { _, focused in
                    session.setInputFocus(focused)
                }
                .accessibilityLabel("Remote desktop")
                .onMoveCommand { direction in
                    switch direction {
                    case .left: session.tap(.left)
                    case .up: session.tap(.up)
                    case .right: session.tap(.right)
                    case .down: session.tap(.down)
                    default: break
                    }
                }
                .onPlayPauseCommand { session.tap(.space) }
            Text("Arrows move  ·  Select confirms  ·  Play/Pause sends Space  ·  Back disconnects")
                .font(.caption)
        }
        .task {
            guard !Task.isCancelled, phase == .active else { return }
            let secret = password
            password = ""
            await session.run(target, username, secret)
        }
        .onDisappear {
            session.setInputFocus(false)
            session.stop()
        }
    }
}

private struct TVSurface: UIViewRepresentable {
    let layer: AVSampleBufferDisplayLayer
    final class Surface: UIView {
        override func layoutSubviews() {
            super.layoutSubviews()
            layer.sublayers?.first?.frame = bounds
        }
    }
    func makeUIView(context: Context) -> Surface {
        let view = Surface()
        view.backgroundColor = .black
        layer.videoGravity = .resizeAspect
        view.layer.addSublayer(layer)
        return view
    }
    func updateUIView(_ view: Surface, context: Context) {}
}

private final class NoRemoteRedirects: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask,
                    willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}

@MainActor private final class TVRemoteSession: ObservableObject {
    @Published var status = "Connecting…"
    let layer = AVSampleBufferDisplayLayer()
    private var audio: TVRemoteAudio?
    private var format: CMVideoFormatDescription?
    private var socket: URLSessionWebSocketTask?
    private var network: URLSession?
    private var logout: URLRequest?
    private var inputFocus = RemoteSessionOwnership()
    private var pendingTap: Task<Void, Never>?
    private var accepted = false
    private var ownership = RemoteSessionOwnership()
    private var lastVideo: TimeInterval?
    private var watchdog: Task<Void,Never>?

    func stop() {
        ownership.stop()
        lastVideo = nil
        let finishing = pendingTap
        pendingTap = nil
        watchdog?.cancel()
        watchdog = nil
        let closing = socket
        socket = nil
        if let session = network, let request = logout {
            // Retire only this connection. Give an in-flight key-up a bounded
            // chance to finish before closing its socket and logging out.
            Task {
                if let finishing {
                    let deadline = Task {
                        try await Task.sleep(nanoseconds: 250_000_000)
                        closing?.cancel(with: .goingAway, reason: nil)
                    }
                    await finishing.value
                    deadline.cancel()
                }
                closing?.cancel(with: .goingAway, reason: nil)
                defer { session.invalidateAndCancel() }
                _ = try? await session.bytes(for: request)
            }
        } else {
            closing?.cancel(with: .goingAway, reason: nil)
            network?.invalidateAndCancel()
        }
        logout = nil
        network = nil
        accepted = false
        audio?.stop()
        audio = nil
        if #available(tvOS 17, *) {
            layer.sampleBufferRenderer.flush(removingDisplayedImage: true)
        } else {
            layer.flushAndRemoveImage()
        }
        format = nil
    }

    func run(_ target: RemoteDestination, _ name: String, _ password: String) async {
        guard !Task.isCancelled else { return }
        guard let host = target.hostID, let app = target.appID,
              let login = URL(string:"https://\(target.authority)/api/login"),
              let url = URL(string:"wss://\(target.authority)/api/host/stream/web_socket"),
              !name.isEmpty, !password.isEmpty else { status = "Enter a gateway account and Desktop link."; return }
        stop()
        let ticket = ownership.begin()
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 15
        config.urlCache = nil
        config.httpShouldSetCookies = false
        let session = URLSession(configuration:config, delegate:NoRemoteRedirects(), delegateQueue:nil)
        network = session
        defer { if network === session { stop() } }
        do {
            var request = URLRequest(url:login)
            request.httpMethod = "POST"
            request.setValue("application/json", forHTTPHeaderField:"Content-Type")
            request.httpBody = try JSONEncoder().encode(["name":name, "password":password])
            let (_, response) = try await session.bytes(for:request)
            try Task.checkCancellation()
            guard ownership.owns(ticket) else { return }
            guard let http = response as? HTTPURLResponse, http.statusCode == 200,
                  let cookie = http.value(forHTTPHeaderField:"Set-Cookie")?.split(separator:";").first,
                  cookie.range(of:#"^mlSession=[0-9a-fA-F]{64}\z"#, options:.regularExpression) != nil,
                  network === session else { status = "Gateway sign-in failed."; return }
            var revoke = URLRequest(url: login.deletingLastPathComponent().appendingPathComponent("logout"))
            revoke.httpMethod = "POST"
            revoke.timeoutInterval = 2
            revoke.setValue(String(cookie), forHTTPHeaderField: "Cookie")
            logout = revoke
            var upgrade = URLRequest(url:url)
            upgrade.setValue(String(cookie), forHTTPHeaderField:"Cookie")
            let ws = session.webSocketTask(with:upgrade)
            socket = ws
            ws.maximumMessageSize = 4_194_310
            ws.resume()
            let options: [String: Any] = ["host_id":host, "app_id":app, "width":1280, "height":720,
                "fps":60, "bitrate":10000, "hdr":false, "local_audio_play_mode":false,
                "supported_codecs":1, "preferred_codecs":1]
            let payload = try JSONSerialization.data(withJSONObject:["Request":options])
            try await ws.send(.string(String(decoding:payload, as:UTF8.self)))
            try Task.checkCancellation()
            guard ownership.owns(ticket), socket === ws else { return }
            let started = ProcessInfo.processInfo.systemUptime
            watchdog = Task { [weak self] in
                while !Task.isCancelled {
                    try? await Task.sleep(nanoseconds: 1_000_000_000)
                    guard !Task.isCancelled, let self, self.ownership.owns(ticket) else { return }
                    if ProcessInfo.processInfo.systemUptime - (self.lastVideo ?? started) > 20 {
                        self.status = "No desktop video. Check the host display and gateway."
                        self.stop()
                        return
                    }
                }
            }
            while !Task.isCancelled && ownership.owns(ticket) && socket === ws {
                let message = try await ws.receive()
                guard ownership.owns(ticket), socket === ws, !Task.isCancelled else { return }
                switch message {
                case let .string(json):
                    guard json.utf8.count <= 8192 else { throw URLError(.badServerResponse) }
                    let event = try JSONDecoder().decode(RemoteGatewayEvent.self, from: Data(json.utf8))
                    if let samples = event.audioFrames {
                        guard !accepted else { throw URLError(.cannotDecodeContentData) }
                        audio = TVRemoteAudio(frames: samples)
                        accepted = true
                    }
                case let .data(packet):
                    guard accepted, packet.count > 0 else { throw URLError(.badServerResponse) }
                    if packet.first == 1 {
                        try await render(packet, ticket: ticket)
                    } else if packet.first == 2 && format != nil {
                        audio?.submit(packet)
                    }
                @unknown default: throw URLError(.badServerResponse)
                }
            }
        } catch {
            guard ownership.owns(ticket) else { return }
            status = "Disconnected. Check the gateway, Sunshine pairing and H.264 support."
        }
    }
    private var canSendTap: Bool {
        guard format != nil, RemoteInputFreshness.allows(
            lastFrame: lastVideo, now: ProcessInfo.processInfo.systemUptime
        ) else { return false }
        if #available(tvOS 17, *) {
            return layer.sampleBufferRenderer.status == .rendering
        } else {
            return layer.status == .rendering
        }
    }

    func setInputFocus(_ focused: Bool) {
        if focused { _ = inputFocus.begin() }
        else { inputFocus.stop() }
    }

    func tap(_ key: RemoteKey) {
        guard let ws = socket, let focus = inputFocus.current, pendingTap == nil, canSendTap else { return }
        pendingTap = Task {
            defer { if socket === ws { pendingTap = nil } }
            do {
                try await key.sendIfAuthorized({
                    socket === ws && inputFocus.owns(focus) && canSendTap
                }, send: { try await ws.send(.data($0)) })
            } catch {
                if socket === ws {
                    status = "Disconnected while sending input."
                    stop()
                }
            }
        }
    }

    private func render(_ packet: Data, ticket: RemoteSessionOwnership.Ticket) async throws {
        let invalid = URLError(.cannotDecodeContentData)
        guard let video = try RemoteVideoPacket(packet, waitingForKeyframe: format == nil) else { return }
        let sps = video.sps, pps = video.pps, frame = video.frame
        var candidate = format
        if !sps.isEmpty && !pps.isEmpty {
            var nextFormat: CMVideoFormatDescription?
            let result = sps.withUnsafeBytes { (s:UnsafeRawBufferPointer) in
                pps.withUnsafeBytes { (p:UnsafeRawBufferPointer) in
                    CMVideoFormatDescriptionCreateFromH264ParameterSets(
                        allocator:kCFAllocatorDefault, parameterSetCount:2,
                        parameterSetPointers:[s.bindMemory(to:UInt8.self).baseAddress!,p.bindMemory(to:UInt8.self).baseAddress!],
                        parameterSetSizes:[s.count,p.count], nalUnitHeaderLength:4, formatDescriptionOut:&nextFormat)
                }
            }
            guard result == noErr else { throw invalid }
            candidate = nextFormat
        }
        guard let candidate else { throw invalid }
        let dimensions = CMVideoFormatDescriptionGetDimensions(candidate)
        guard dimensions.width > 0, dimensions.width <= 3840, dimensions.height > 0, dimensions.height <= 2160 else { throw invalid }
        // Preserve encoded-frame order and let AVFoundation apply backpressure.
        // Only this packet is held while waiting, with no polling on the main
        // thread and no stale connection allowed to enqueue after a reconnect.
        let deadline = ProcessInfo.processInfo.systemUptime + 2
        while true {
            try Task.checkCancellation()
            guard ownership.owns(ticket) else { throw CancellationError() }
            let ready: Bool
            if #available(tvOS 17, *) {
                let renderer = layer.sampleBufferRenderer
                guard renderer.status != .failed else { throw invalid }
                ready = renderer.isReadyForMoreMediaData
            } else {
                guard layer.status != .failed else { throw invalid }
                ready = layer.isReadyForMoreMediaData
            }
            if ready { break }
            guard ProcessInfo.processInfo.systemUptime < deadline else { throw URLError(.timedOut) }
            try await Task.sleep(nanoseconds: 4_000_000)
        }
        var block: CMBlockBuffer?
        guard CMBlockBufferCreateWithMemoryBlock(allocator:nil, memoryBlock:nil, blockLength:frame.count,
                blockAllocator:kCFAllocatorDefault, customBlockSource:nil, offsetToData:0, dataLength:frame.count,
                flags:0, blockBufferOut:&block) == noErr, let block else { throw invalid }
        let copied = frame.withUnsafeBytes {
            CMBlockBufferReplaceDataBytes(with:$0.baseAddress!, blockBuffer:block, offsetIntoDestination:0, dataLength:$0.count)
        }
        var sample: CMSampleBuffer?
        var size = frame.count
        var timing = CMSampleTimingInfo(duration:.invalid,
            presentationTimeStamp:CMClockGetTime(CMClockGetHostTimeClock()), decodeTimeStamp:.invalid)
        guard copied == noErr, CMSampleBufferCreateReady(allocator:nil, dataBuffer:block,
            formatDescription:candidate, sampleCount:1, sampleTimingEntryCount:1, sampleTimingArray:&timing,
            sampleSizeEntryCount:1, sampleSizeArray:&size, sampleBufferOut:&sample) == noErr,
            let sample else { throw invalid }
        if let entries = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary:true) as? [NSMutableDictionary] {
            entries.first?[kCMSampleAttachmentKey_DisplayImmediately] = true
        }
        if #available(tvOS 17, *) {
            layer.sampleBufferRenderer.enqueue(sample)
        } else {
            layer.enqueue(sample)
        }
        // Only submitted pictures authorize input or renew the video deadline.
        format = candidate
        lastVideo = ProcessInfo.processInfo.systemUptime
        if !status.isEmpty && status != "Audio unavailable" {
            status = audio == nil ? "Audio unavailable" : ""
        }
    }
}
#endif
