#if os(iOS)
import CryptoKit
import SwiftUI
import WebKit

struct GPUISettingsSection: View {
    @State private var presented = false

    var body: some View {
        Section {
            Button { presented = true } label: {
                Label("Open Bluefin GPUI", systemImage: "rectangle.on.rectangle")
            }
            .accessibilityIdentifier("openGPUI")
            .fullScreenCover(isPresented: $presented) { GPUIHost() }
        } header: {
            Text("Experimental")
        } footer: {
            Text("Explore public media in the shared Rust interface. Your connected libraries stay in the Apple app. GPUI preferences last until you close GPUI.")
        }
    }
}

struct GPUIHost: View {
    var onDone: (() -> Void)? = nil
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var scenePhase
    @EnvironmentObject private var store: LibraryStore
    @State private var failed = false
    @State private var publisher: URL?
    @State private var showingConnect = false

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("Bluefin GPUI").font(.headline)
                Spacer()
                Button("Done") {
                    if let onDone { onDone() } else { dismiss() }
                }.frame(minWidth: 44, minHeight: 44)
                    .accessibilityIdentifier("closeGPUI")
            }.padding(.horizontal)
            if failed {
                Spacer()
                Text("Bluefin GPUI couldn’t start. This view needs WebAssembly and accelerated graphics.")
                    .multilineTextAlignment(.center).padding()
                Button("Try Again") { failed = false }.buttonStyle(.borderedProminent)
                Spacer()
            } else {
                GPUIWebView(active: scenePhase == .active && !showingConnect,
                            onFailure: { failed = true },
                            onPublisher: { if !showingConnect { publisher = $0 } },
                            onConnect: { if publisher == nil { showingConnect = true } })
            }
        }
        .sheet(isPresented: $showingConnect) {
            BluefinNavigation { MeshConnectionsView() }
                .environmentObject(store)
                .foregroundStyle(BluefinStyle.text)
                .tint(BluefinStyle.accent)
        }
        .alert("Open publisher in your browser?", isPresented: Binding(
            get: { publisher != nil }, set: { if !$0 { publisher = nil } }
        ), presenting: publisher) { url in
            Button("Open") { UIApplication.shared.open(url) }
            Button("Cancel", role: .cancel) {}
        } message: { url in
            Text(verbatim: url.absoluteString)
        }
    }
}

private struct GPUIWebView: UIViewRepresentable {
    let active: Bool
    let onFailure: () -> Void
    let onPublisher: (URL) -> Void
    let onConnect: () -> Void

    func makeCoordinator() -> GPUIWebSession {
        GPUIWebSession(onFailure: onFailure, onPublisher: onPublisher, onConnect: onConnect)
    }

    func makeUIView(context: Context) -> WKWebView { context.coordinator.makeView() }

    func updateUIView(_ view: WKWebView, context: Context) {
        context.coordinator.active = active
        if !active { view.pauseAllMediaPlayback() }
    }

    static func dismantleUIView(_ view: WKWebView, coordinator: GPUIWebSession) {
        coordinator.close(view)
    }
}

/// The page can ask to present Connect, but cannot call native APIs or read a result.
/// Each presentation gets a fresh origin scoped to this one web view.
@MainActor final class GPUIWebSession: NSObject, WKURLSchemeHandler, WKNavigationDelegate, WKUIDelegate, WKScriptMessageHandler {
    private static let scheme = "bluefin-gpui"
    private static let connectHandler = "bluefinConnect"
    // The page dispatches a plain Event. Only the isolated world can post to Swift.
    // Older WebKit versions lack UserActivation, so remember a recent trusted input.
    private static let connectScript = """
        (() => {
            let lastInput = -Infinity
            if (!navigator.userActivation) {
                for (const type of ['pointerup', 'click', 'keydown']) {
                    window.addEventListener(type, event => {
                        if (event.isTrusted) lastInput = performance.now()
                    }, true)
                }
            }
            window.addEventListener('bluefin-connect', event => {
                if (event.target !== window || event.constructor !== Event) return
                if (!(navigator.userActivation?.isActive ?? (performance.now() - lastInput < 1000))) return
                lastInput = -Infinity
                window.webkit.messageHandlers.\(connectHandler).postMessage(null)
            })
        })()
        """
    private static let core = [
        "index.html": "text/html", "bluefin_gpui.js": "text/javascript",
        "bluefin_gpui_bg.wasm": "application/wasm"
    ]
    private static func file(_ name: String) -> URL? {
        guard let file = Bundle.main.resourceURL?.appendingPathComponent("GPUIWeb/dist")
            .appendingPathComponent(name), FileManager.default.fileExists(atPath: file.path)
        else { return nil }
        return file
    }
    static let isBundled = core.keys.allSatisfy { GPUIWebSession.file($0) != nil }

    private static let mediaHosts = [
        "test-streams.mux.dev", "www.peach.themazzone.com", "video.blender.org", "tile.loc.gov",
        "incompetech.com", "ccmixter.org", "archive.org", "www.archive.org",
        "d34w7g4gy10iej.cloudfront.net", "streams.prd.commavservices.eu", "stream.radioparadise.com"
    ]
    private static let publishers: Set<String> = [
        "video.blender.org", "peach.blender.org", "durian.blender.org", "www.loc.gov",
        "www.dvidshub.net", "incompetech.com", "ccmixter.org", "librivox.org", "archive.org",
        "commons.wikimedia.org", "www.gutenberg.org", "audiovisual.ec.europa.eu", "radioparadise.com"
    ]

    static func permitsPublisher(_ url: URL) -> Bool {
        guard url.scheme == "https", publishers.contains(url.host ?? ""),
              url.user == nil, url.password == nil, url.port == nil || url.port == 443,
              url.fragment == nil else { return false }
        guard let query = url.query else { return true }
        return url.host == "incompetech.com" && url.path == "/music/royalty-free/index.html"
            && query.range(of: #"^isrc=[A-Z0-9]{12}\z"#, options: .regularExpression) != nil
    }

    // Hash only the trusted release's inline bootstrap. The shared HTML, JS and
    // WebAssembly are passed through byte for byte, including on an offline launch.
    private static func policy(for data: Data) -> String? {
        guard let html = String(data: data, encoding: .utf8),
              let start = html.range(of: #"<script type="module">"#)?.upperBound,
              let end = html[start...].range(of: "</script>")?.lowerBound else { return nil }
        let hash = Data(SHA256.hash(data: Data(html[start..<end].utf8))).base64EncodedString()
        let media = mediaHosts.map { "https://\($0)" }.joined(separator: " ")
        return "default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; "
            + "script-src 'self' 'sha256-\(hash)' 'wasm-unsafe-eval'; style-src 'unsafe-inline'; "
            + "connect-src 'self' https://video.blender.org/lazy-static/thumbnails/; worker-src 'none'; media-src \(media)"
    }

    private let root = URL(string: "\(scheme)://\(UUID().uuidString.lowercased())/")!
    var entry: URL { root.appendingPathComponent("index.html") }
    var active = true
    private let onFailure: () -> Void
    private let onPublisher: (URL) -> Void
    private let onConnect: () -> Void
    private var startup: Task<Void, Never>?

    init(onFailure: @escaping () -> Void, onPublisher: @escaping (URL) -> Void,
         onConnect: @escaping () -> Void) {
        self.onFailure = onFailure
        self.onPublisher = onPublisher
        self.onConnect = onConnect
    }

    func makeView() -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.allowsInlineMediaPlayback = true
        configuration.allowsPictureInPictureMediaPlayback = false
        configuration.preferences.javaScriptCanOpenWindowsAutomatically = false
        configuration.setURLSchemeHandler(self, forURLScheme: Self.scheme)
        let controller = configuration.userContentController
        controller.add(self, contentWorld: .defaultClient, name: Self.connectHandler)
        controller.addUserScript(WKUserScript(source: Self.connectScript, injectionTime: .atDocumentStart,
                                              forMainFrameOnly: true, in: .defaultClient))
        let view = WKWebView(frame: .zero, configuration: configuration)
        view.navigationDelegate = self
        view.uiDelegate = self
        view.allowsLinkPreview = false
        // The Metal-backed GPUI canvas owns panning. UIKit must not add a
        // second viewport translation when the keyboard or safe area changes.
        view.scrollView.contentInsetAdjustmentBehavior = .never
        view.scrollView.bounces = false
        view.scrollView.isScrollEnabled = false
        view.accessibilityIdentifier = "bluefinGPUI"
        view.load(URLRequest(url: entry))
        return view
    }

    func close(_ view: WKWebView) {
        active = false
        view.configuration.userContentController.removeScriptMessageHandler(
            forName: Self.connectHandler, contentWorld: .defaultClient)
        startup?.cancel()
        view.navigationDelegate = nil
        view.uiDelegate = nil
        view.pauseAllMediaPlayback()
        view.stopLoading()
    }

    func permitsConnect(isMainFrame: Bool, frameURL: URL?, documentURL: URL?) -> Bool {
        active && isMainFrame && frameURL == entry && documentURL == entry
    }

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        let frame = message.frameInfo
        let origin = frame.securityOrigin
        guard message.name == Self.connectHandler, message.body is NSNull, message.world == .defaultClient,
              permitsConnect(isMainFrame: frame.isMainFrame, frameURL: frame.request.url, documentURL: message.webView?.url),
              origin.protocol == Self.scheme, origin.host == root.host, origin.port == 0 else { return }
        onConnect()
    }

    func assetName(for request: URLRequest) -> String? {
        guard request.httpMethod == "GET", let url = request.url,
              url.absoluteString.hasPrefix(root.absoluteString) else { return nil }
        let name = String(url.absoluteString.dropFirst(root.absoluteString.count))
        if Self.core[name] != nil { return name }
        let snippet = #"^snippets/[A-Za-z0-9_-]+-[0-9a-f]{16}/[A-Za-z0-9_-]+\.js\z"#
        guard name == "media-worker.js" || name.range(of: snippet, options: .regularExpression) != nil,
              Self.file(name) != nil else { return nil }
        return name
    }

    func webView(_ webView: WKWebView, start task: WKURLSchemeTask) {
        guard let name = assetName(for: task.request), let file = Self.file(name),
              let url = task.request.url,
              let data = try? Data(contentsOf: file, options: .mappedIfSafe) else {
            task.didFailWithError(URLError(.resourceUnavailable))
            return
        }
        var headers = [
            "Content-Type": Self.core[name] ?? "text/javascript",
            "Cache-Control": "no-store",
            "X-Content-Type-Options": "nosniff",
            "Referrer-Policy": "no-referrer"
        ]
        if name == "index.html" {
            guard let policy = Self.policy(for: data) else {
                task.didFailWithError(URLError(.cannotParseResponse))
                return
            }
            headers["Content-Security-Policy"] = policy
        }
        task.didReceive(HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: headers)!)
        task.didReceive(data)
        task.didFinish()
    }

    // Local resources are delivered synchronously on the main actor.
    func webView(_ webView: WKWebView, stop task: WKURLSchemeTask) {}

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        let local = action.targetFrame?.isMainFrame == true && action.request.url == entry
            && action.request.httpMethod == "GET"
        if active, action.targetFrame == nil, action.sourceFrame.isMainFrame,
           action.sourceFrame.request.url == entry, let url = action.request.url,
           Self.permitsPublisher(url) {
            onPublisher(url)
        }
        decisionHandler(local ? .allow : .cancel)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        // GPUI creates its IME textarea only after WGPU has initialized its surface.
        // Loading the HTML or finding a temporary canvas alone isn't a successful launch.
        startup?.cancel()
        startup = Task { [weak self, weak webView] in
            for _ in 0..<80 {
                do { try await Task.sleep(nanoseconds: 250_000_000) } catch { return }
                guard let webView else { return }
                let ready = try? await webView.evaluateJavaScript(
                    "!!(document.querySelector('canvas') && document.querySelector('textarea'))")
                if ready as? Bool == true { return }
            }
            if !Task.isCancelled { self?.onFailure() }
        }
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        onFailure()
    }
    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        onFailure()
    }
    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { onFailure() }
}
#endif
