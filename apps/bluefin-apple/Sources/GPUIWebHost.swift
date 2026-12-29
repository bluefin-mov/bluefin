import SwiftUI

#if os(iOS)
import AVFAudio
import Combine
import CryptoKit
import WebKit

struct GPUIHost: View {
    var primary = false
    @State private var showingLibraries = false
    @State private var showingSettings = false
    @State private var showingMusic = false
    @Environment(\.dynamicTypeSize) private var typeSize
    private var usesMusicTabs: Bool {
        primary && showingMusic && BluefinPlayerPlacement.usesNativeAccessory(at: typeSize)
    }
    @State private var startAtMusicServices = false
    @State private var dockHeight = 0
    @State private var dockBottom = NativeMusicDock.defaultBottom
    @State private var showingAssistant = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.colorScheme) private var scheme
    @EnvironmentObject private var store: LibraryStore
    @State private var failed = false
    @State private var publisher: URL?
    private struct Destination: Identifiable { let url: URL; var id: URL { url } }
    @State private var youtube: Destination?
    @State private var showingRemote = false
    @State private var showingConnect = false

    private func leave() {
        if primary { showingSettings = true } else { dismiss() }
    }

    var body: some View {
        VStack(spacing: 0) {
            if !primary {
                HStack {
                    Spacer()
                    Button("Done", action: leave)
                        .frame(minWidth: 44, minHeight: 44)
                        .accessibilityIdentifier("closeGPUI")
                }.padding(.horizontal)
            }
            if failed {
                Spacer()
                Text("bluefin GPUI couldn’t start. This view needs WebAssembly and accelerated graphics.")
                    .multilineTextAlignment(.center).padding()
                Button("Try Again") { failed = false }.buttonStyle(.borderedProminent)
                Spacer()
            } else {
                GPUIWebView(dockHeight: dockHeight, onMusicLibrary: {
                    startAtMusicServices = false
                    showingMusic = true
                }, onDockPlacement: { dockBottom = $0 }, active: scenePhase == .active && !showingLibraries && !showingRemote && !showingConnect && !showingSettings && !showingMusic && !showingAssistant && youtube == nil && (store.playback == nil || store.roomMinimized || (store.playback?.item.Type == "Audio" && !store.musicExpanded)), store: store, onNative: leave,
                            onYouTube: { youtube = Destination(url:$0) },
                            onFailure: { failed = true },
                            onPublisher: { if !showingConnect { publisher = $0 } },
                            onConnect: { if publisher == nil { showingConnect = true } },
                            onRemote: { if publisher == nil { showingRemote = true } })
                    // Let WKWebView report its safe insets to GPUI. Keep
                    // SwiftUI responsible for the keyboard and the Done row.
                    .ignoresSafeArea(.container, edges: primary ? .all : [.horizontal, .bottom])
                    .id(store.accountContext)
            }
        }
        // Match the GPUI canvas through the home indicator's safe area.
        .background((scheme == .dark ? BluefinStyle.background :
            Color(red: 238.0 / 255, green: 243.0 / 255, blue: 250.0 / 255)).ignoresSafeArea())
        .onReceive(NotificationCenter.default.publisher(for: Notification.Name("BluefinOpenMusicLibrary"))) { message in
            guard let owner = message.object as? LibraryStore, owner === store, scenePhase == .active else { return }
            startAtMusicServices = true
            showingMusic = true
        }
        .onReceive(NotificationCenter.default.publisher(for: Notification.Name("BluefinOpenMusicAssistant"))) { message in
            guard let owner = message.object as? LibraryStore, owner === store,
                  scenePhase == .active, !showingMusic else { return }
            showingAssistant = true
        }
        .onChange(of: store.accountContext) { _ in
            showingAssistant = false
            showingLibraries = false
            showingMusic = false
            dockBottom = NativeMusicDock.defaultBottom
        }
        .sheet(isPresented: $showingAssistant) {
            BluefinNavigation {
                MusicAssistantHostView()
                    .toolbar {
                        ToolbarItem(placement: .cancellationAction) {
                            Button("Done") { showingAssistant = false }
                        }
                    }
            }.environmentObject(store).tint(BluefinStyle.accent)
            .modifier(LibraryFeedback(active: true))
        }
        // Keep the library and dock under the same presentation owner. A
        // separate sheet here blocks the root Now Playing and device covers.
        .accessibilityHidden(showingMusic)
        #if DEBUG && targetEnvironment(simulator)
        .onAppear {
            if store.preview && ProcessInfo.processInfo.arguments.contains("--bluefin-ui-open-music") {
                showingMusic = true
            }
        }
        #endif
        .overlay {
            if showingMusic {
                Group {
                    if #available(iOS 26, *), usesMusicTabs {
                        MusicTabs(startInServices: startAtMusicServices,
                                  settings: { showingSettings = true },
                                  close: { showingMusic = false })
                    } else {
                        MusicHubView(openSettings: { showingSettings = true }, startInLibrary: startAtMusicServices,
                                     startInServices: startAtMusicServices, bottomAccessoryHeight: CGFloat(dockHeight),
                                     closeLibrary: { showingMusic = false })
                    }
                }
                .environment(\.bluefinConnect, { showingConnect = true })
                .background(BluefinStyle.background.ignoresSafeArea())
                .tint(BluefinStyle.accent)
            }
        }
        .overlay(alignment: .bottom) {
            if primary && !usesMusicTabs {
                NativeMusicDock(bottom: showingMusic ? MusicHubView.tabBarHeight + 6 : dockBottom, height: $dockHeight)
            }
        }
        // The shared catalog replaces LibraryTabs on iPhone. Register the
        // same library shortcut and keep failures on the visible presenter.
        .onAppear {
            if primary {
                NativeIntegrations.shared.openLibrary = { [presented = $showingLibraries] in
                    presented.wrappedValue = true
                }
            }
        }
        .modifier(LibraryFeedback(active: primary && !showingLibraries && !showingSettings &&
                                  !showingAssistant && !showingRemote && !showingConnect &&
                                  youtube == nil && publisher == nil))
        .sheet(isPresented: $showingLibraries) {
            BluefinNavigation {
                LibrariesView()
                    .toolbar {
                        ToolbarItem(placement: .confirmationAction) {
                            Button("Done") { showingLibraries = false }
                        }
                    }
            }
            .environmentObject(store)
            .tint(BluefinStyle.accent)
            .modifier(LibraryFeedback(active: true))
        }
        .sheet(isPresented: $showingSettings) {
            BluefinNavigation {
                SettingsView()
                    .toolbar {
                        ToolbarItem(placement: .confirmationAction) {
                            Button("Done") { showingSettings = false }
                        }
                    }
            }.environmentObject(store)
            .modifier(LibraryFeedback(active: true))
        }
        .sheet(item: $youtube) { choice in
            GPUIYouTubeView(url: choice.url).environmentObject(store)
        }
        .fullScreenCover(isPresented: $showingRemote) {
            BluefinNavigation { RemoteView() }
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

/// Each tab retains its own navigation stack. The system moves the single
/// accessory between the expanded and inline bars as the user scrolls.
@available(iOS 26, *)
private struct MusicTabs: View {
    @EnvironmentObject private var store: LibraryStore
    @Environment(\.bluefinConnect) private var connect
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var selected: MusicDestination
    @State private var showServices: Bool
    let settings: () -> Void
    let close: () -> Void

    init(startInServices: Bool, settings: @escaping () -> Void, close: @escaping () -> Void) {
        _selected = State(initialValue: startInServices ? .library : .initial)
        _showServices = State(initialValue: startInServices)
        self.settings = settings
        self.close = close
    }

    var body: some View {
        TabView(selection: $selected) {
            ForEach(MusicDestination.allCases.filter { $0 != .search }) { tab in
                Tab(tab.rawValue, systemImage: tab.symbol, value: tab) {
                    section(tab)
                }
            }
            Tab(value: MusicDestination.search, role: .search) {
                section(.search)
            }
        }
        .tabBarMinimizeBehavior(reduceMotion ? .never : .onScrollDown)
        .modifier(NativeTabBarAccessory(appleMusic: store.appleMusic, deviceMusic: store.deviceMusic,
                                       hidden: store.playback.map { $0.item.Type != "Audio" } ?? false))
        .foregroundStyle(.primary)
        .sheet(isPresented: $showServices) {
            BluefinNavigation {
                MusicServicesView().toolbar {
                    ToolbarItem(placement: .confirmationAction) { Button("Done") { showServices = false } }
                }
            }
            .modifier(LibraryFeedback(active: true))
        }
    }

    private func section(_ tab: MusicDestination) -> some View {
        NavigationStack {
            page(tab)
                .navigationTitle(tab.rawValue)
                .navigationBarTitleDisplayMode(.large)
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        Menu {
                            if !store.preview {
                                ConnectAppleMusicButton(apple: store.appleMusic)
                            }
                            Button { showServices = true } label: {
                                Label("Connect & Import Music", systemImage: "person.crop.circle.badge.plus")
                            }
                            NavigationLink(destination: MusicAssistantHostView()) {
                                Label("Music Assistant", systemImage: "hifispeaker.2")
                            }
                            if let connect {
                                Button(action: connect) { Label("Bluefin Connect", systemImage: "qrcode") }
                            }
                            Button(action: settings) { Label("Settings", systemImage: "gearshape") }
                        } label: {
                            Label("Music account and services", systemImage: "person.crop.circle")
                        }
                        .accessibilityIdentifier("musicServices")
                    }
                    ToolbarItem(placement: .topBarTrailing) {
                        Button(action: close) { Label("Close Music", systemImage: "xmark") }
                    }
                }
        }

    }

    @ViewBuilder private func page(_ tab: MusicDestination) -> some View {
        switch tab {
        case .listen:
            MusicHomeView(showLibrary: { selected = .library }, showSearch: { selected = .search })
        case .discover: MusicNewView()
        case .radio: MusicRadioView()
        case .library: UnifiedMusicLibraryHomeView()
        case .search: MusicSearchTab()
        }
    }
}

/// The native player owns playback even when the shared catalog owns navigation.
/// Measure the actual accessory (including Dynamic Type), never the space below it.
struct NativeMusicDock: View {
    static let defaultBottom = 84
    var bottom: Int
    @Binding var height: Int
    @EnvironmentObject private var store: LibraryStore

    static func placement(_ value: Int) -> Int? {
        (-1...160).contains(value) ? value : nil
    }

    var body: some View {
        let hidden = bottom < 0 || store.musicExpanded || (store.playback != nil && store.playback?.item.Type != "Audio")
        LibraryMiniPlayer()
            .frame(maxWidth: 604)
            .fixedSize(horizontal: false, vertical: true)
            .onGeometryChange(for: Int.self) { Int(ceil($0.size.height)) } action: { height = $0 }
            .opacity(hidden ? 0 : 1)
            .allowsHitTesting(!hidden)
            .accessibilityHidden(hidden)
            .padding(.bottom, CGFloat(max(0, bottom - 5)))
    }
}

private struct GPUIWebView: UIViewRepresentable {
    let dockHeight: Int
    let onMusicLibrary: () -> Void
    let onDockPlacement: (Int) -> Void
    let active: Bool
    let store: LibraryStore
    let onNative: () -> Void
    let onYouTube: (URL) -> Void
    let onFailure: () -> Void
    let onPublisher: (URL) -> Void
    let onConnect: () -> Void
    let onRemote: () -> Void

    func makeCoordinator() -> GPUIWebSession {
        GPUIWebSession(onFailure: onFailure, onPublisher: onPublisher, onConnect: onConnect, library: GPUILibrary(store), onYouTube: onYouTube, onNative: onNative, onRemote: onRemote, onMusicLibrary: onMusicLibrary, onDockPlacement: onDockPlacement)
    }

    func makeUIView(context: Context) -> WKWebView { context.coordinator.makeView() }

    func updateUIView(_ view: WKWebView, context: Context) {
        context.coordinator.active = active
        context.coordinator.setDockHeight(dockHeight, in: view)
        if !active { view.pauseAllMediaPlayback() }
    }

    static func dismantleUIView(_ view: WKWebView, coordinator: GPUIWebSession) {
        coordinator.close(view)
    }
}

/// The private page endpoint returns projected library data only. Connect is a separate action.
/// Each presentation gets a fresh origin scoped to this one web view.
@MainActor final class GPUIWebSession: NSObject, WKURLSchemeHandler, WKNavigationDelegate, WKUIDelegate, WKScriptMessageHandler, WKScriptMessageHandlerWithReply {
    private let gameFiles = GPUIGameFiles()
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
            window.bluefinHasInput = () => navigator.userActivation?.isActive ?? (performance.now() - lastInput < 1000)
            window.addEventListener('bluefin-remote', event => {
                if (event.target !== window || event.constructor !== Event || 'detail' in event || !window.bluefinHasInput()) return
                lastInput = -Infinity
                window.webkit.messageHandlers.\(connectHandler).postMessage("remote")
            })
            window.addEventListener('bluefin-connect', event => {
                if (event.target !== window || event.constructor !== Event) return
                if (!(navigator.userActivation?.isActive ?? (performance.now() - lastInput < 1000))) return
                lastInput = -Infinity
                window.webkit.messageHandlers.\(connectHandler).postMessage(null)
            })
        })()
        """
    private static let geometry: Set<String> = ["heritage.bin", "furnishings.bin", "fixtures.bin", "lunar.bin"]
    private static let cabinetImages: Set<String> = Set([
        "amplifier", "auditorium-360", "cinema-360", "cinema", "coast", "den-360", "den",
        "heritage", "loft-360", "loft", "moon-print", "nocturne", "oled-360", "parlor-360",
        "parlor", "still-life", "textiles", "walnut", "waterfront"
    ].map { $0 + ".webp" } + (0...5).map { "radiance-\($0).webp" } + (0...10).flatMap { ["seat-\($0).webp", "upright-\($0).webp"] })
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

    private static let publishers: Set<String> = [
        "video.blender.org", "peach.blender.org", "durian.blender.org", "www.loc.gov",
        "www.dvidshub.net", "incompetech.com", "ccmixter.org", "librivox.org", "archive.org",
        "commons.wikimedia.org", "www.gutenberg.org", "audiovisual.ec.europa.eu", "radioparadise.com"
    ]

    static func permitsPublisher(_ url: URL) -> Bool {
        if ["https://apps.apple.com/app/id1000551566", "https://apps.apple.com/app/id1246969117",
            "https://docs.lizardbyte.dev/projects/sunshine/latest/", "https://bluefin.mov/#games"].contains(url.absoluteString) { return true }
        if GPUILibrary.publisherAllowed(url) { return true }
        if url.host == "en.wikipedia.org" {
            return url.absoluteString.range(of: #"^https://en\.wikipedia\.org/\?curid=[1-9][0-9]{0,11}\z"#, options: .regularExpression) != nil
        }
        if url.host == "podcasts.apple.com" {
            return url.absoluteString.range(of: #"^https://podcasts\.apple\.com/us/podcast/[A-Za-z0-9%_-]+/id[0-9]{1,12}(\?i=[0-9]{1,16})?\z"#, options: .regularExpression) != nil
        }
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
        // The shared Rust playback plan validates the selected station's
        // public HTTPS URL. Stations do not share a fixed set of origins.
        return "default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; "
            + "script-src 'self' 'sha256-\(hash)' 'wasm-unsafe-eval'; style-src 'unsafe-inline'; img-src data:; "
            + "connect-src 'self' https://use1-1.relay.n0.iroh.link/ping wss://use1-1.relay.n0.iroh.link/relay https://usw1-1.relay.n0.iroh.link/ping wss://usw1-1.relay.n0.iroh.link/relay https://all.api.radio-browser.info/json/stations/search https://en.wikipedia.org/w/api.php https://query.wikidata.org/sparql https://upload.wikimedia.org/wikipedia/ https://thumb.wikimedia.org/wikipedia/ https://video.blender.org/lazy-static/thumbnails/ https://i.ytimg.com/vi/ https://a.espncdn.com/i/teamlogos/ https://itunes.apple.com/lookup https://itunes.apple.com/search https://image.tmdb.org/t/p/ https://is1-ssl.mzstatic.com/image/thumb/ https://is2-ssl.mzstatic.com/image/thumb/ https://is3-ssl.mzstatic.com/image/thumb/ https://is4-ssl.mzstatic.com/image/thumb/ https://is5-ssl.mzstatic.com/image/thumb/; worker-src 'none'; media-src https:"
    }

    private let root = URL(string: "\(scheme)://\(UUID().uuidString.lowercased())/")!
    var entry: URL { root.appendingPathComponent("index.html") }
    var active = true
    private let onFailure: () -> Void
    private let onPublisher: (URL) -> Void
    private let onRemote: () -> Void
    private let onConnect: () -> Void
    private let library: GPUILibrary?
    private let onMusicLibrary: () -> Void
    private let onDockPlacement: (Int) -> Void
    private var dockHeight = 0

    func setDockHeight(_ height: Int, in view: WKWebView, force: Bool = false) {
        guard force || dockHeight != height else { return }
        dockHeight = height
        guard view.url == entry else { return }
        view.evaluateJavaScript("window.__bluefinNativeDockHeight = \(height); window.dispatchEvent(new Event('resize')); void 0")
    }

    private let onYouTube: (URL) -> Void
    private let onNative: () -> Void
    private var roomObservation: AnyCancellable?
    private var modeObservation: AnyCancellable?
    private var gameDisplayObservation: AnyCancellable?
    private var outputObservation: NSKeyValueObservation?
    private var startup: Task<Void, Never>?

    init(onFailure: @escaping () -> Void, onPublisher: @escaping (URL) -> Void,
         onConnect: @escaping () -> Void, library: GPUILibrary? = nil,
         onYouTube: @escaping (URL) -> Void = { _ in }, onNative: @escaping () -> Void = {},
         onRemote: @escaping () -> Void = {}, onMusicLibrary: @escaping () -> Void = {}, onDockPlacement: @escaping (Int) -> Void = { _ in }) {
        self.onMusicLibrary = onMusicLibrary
        self.onDockPlacement = onDockPlacement
        self.onRemote = onRemote
        self.onNative = onNative
        self.library = library
        self.onYouTube = onYouTube
        self.onFailure = onFailure
        self.onPublisher = onPublisher
        self.onConnect = onConnect
    }

    // The web view gets a fresh origin for each account. Persist only device
    // layout and public channel/league choices. Never snapshot browser storage.
    static let preferenceKeys = ["bluefin.gpui.puzzles.v1", "bluefin.gpui.navigation.v1", "bluefin.gpui.shelves.v1", "bluefin.gpui.sports.v1", "bluefin.gpui.shows",
                                 "bluefin.gpui.favoriteChannels", "bluefin.gpui.captions.v1", "bluefin.gpui.topBar", "bluefin.gpui.glass", "bluefin.gpui.rooms", "bluefin.gpui.skipHolidays",
                                 "bluefin.freeLibraries.v1", "bluefin.freeTV.enabled"]
    private static let preferencePrefix = "bluefin.sharedUI."

    static func validated(_ key: String, _ raw: String) -> Bool {
        guard preferenceKeys.contains(key) else { return false }
        if key == "bluefin.gpui.puzzles.v1" { return GPUIGameFileRules.progress(raw) }
        guard raw.utf8.count <= 12_288 else { return false }
        switch key {
        case "bluefin.gpui.rooms": return ["auto", "on", "off"].contains(raw)
        case "bluefin.gpui.captions.v1": return raw == "on" || raw == "off"
        case "bluefin.gpui.shows":
            guard raw.utf8.count <= 4096, let shows = try? JSONDecoder().decode([String].self, from: Data(raw.utf8)) else { return false }
            return shows.allSatisfy { $0.hasPrefix("show-") && (6...17).contains($0.utf8.count) && $0.utf8.dropFirst(5).allSatisfy { (48...57).contains($0) } }
        case "bluefin.gpui.topBar", "bluefin.gpui.glass", "bluefin.gpui.skipHolidays", "bluefin.freeTV.enabled": return raw == "true" || raw == "false"
        case "bluefin.freeLibraries.v1":
            guard let json = try? JSONSerialization.jsonObject(with:Data(raw.utf8)) as? [String:Any],
                  Set(json.keys).isSubset(of:["enabled","country","sourceOverrides"]),
                  json["enabled"] is Bool, let flags = json["sourceOverrides"] as? [String:Bool], flags.count <= 128,
                  flags.keys.allSatisfy({ $0.range(of:#"^[a-z0-9-]{1,80}\z"#,options:.regularExpression) != nil }) else { return false }
            return json["country"] is NSNull || PublicCatalogRegion.codes.contains(json["country"] as? String ?? "")
        default:
            guard let array = try? JSONDecoder().decode([String].self, from:Data(raw.utf8)) else { return false }
            return array.count <= 512 && array.allSatisfy { !$0.isEmpty && $0.utf8.count <= 256 &&
                $0.rangeOfCharacter(from:.controlCharacters) == nil && !$0.contains("://") }
        }
    }

    static func preferenceScript(_ prefs: UserDefaults) -> String {
        let library = FreeLibraryPreferences.current(in:prefs)
        let flags = library.overrides.filter { !$0.key.hasPrefix("custom-") }
        var saved: [String:String] = [:]
        for key in preferenceKeys {
            if let value = prefs.string(forKey:preferencePrefix + key), validated(key,value) { saved[key] = value }
        }
        var source: [String:Any] = ["country":library.country, "sourceOverrides":flags, "enabled":library.enabled]
        if let raw = saved["bluefin.freeLibraries.v1"],
           let override = try? JSONSerialization.jsonObject(with:Data(raw.utf8)) as? [String:Any] { source = override }
        source["removedItemIds"] = library.removedKeys.compactMap { key -> String? in
            let parts = key.split(separator:":",maxSplits:1)
            guard parts.count == 2, !parts[0].hasPrefix("custom-") else { return nil }
            return parts.joined(separator:"|")
        }
        if let encoded = try? JSONSerialization.data(withJSONObject:source) {
            saved["bluefin.freeLibraries.v1"] = String(decoding:encoded,as:UTF8.self)
        }
        if saved["bluefin.freeTV.enabled"] == nil {
            saved["bluefin.freeTV.enabled"] = PublicLiveCatalog.enabled(in:prefs) ? "true" : "false"
        }
        let seed = (try? JSONEncoder().encode(saved))?.base64EncodedString() ?? "e30="
        let keys = (try? JSONEncoder().encode(preferenceKeys)).map { String(decoding:$0,as:UTF8.self) } ?? "[]"
        return """
        (() => {
            const bytes = Uint8Array.from(atob('\(seed)'), c => c.charCodeAt(0))
            const stored = JSON.parse(new TextDecoder().decode(bytes))
            for (const [k,v] of Object.entries(stored)) localStorage.setItem(k,v)
            // Native playback covers the library without unloading its page.
            // Keep the last sent value current so a subsequent change back
            // to the previous setting is still sent to the native host.
            window.addEventListener('bluefin-native-room-mode', ({detail}) => {
                if (!['auto','on','off'].includes(detail)) return
                localStorage.setItem('bluefin.gpui.rooms', detail)
                stored['bluefin.gpui.rooms'] = detail
            })
            window.addEventListener('bluefin-preferences', () => {
                for (const key of \(keys)) {
                    let raw = localStorage.getItem(key)
                    if (!raw || raw === stored[key]) continue
                    stored[key] = raw
                    if (key === 'bluefin.freeLibraries.v1') {
                        const {enabled, country, sourceOverrides} = JSON.parse(raw)
                        raw = JSON.stringify({enabled, country, sourceOverrides})
                    }
                    window.webkit.messageHandlers.bluefinPage.postMessage(JSON.stringify({op:'preference', key, raw})).catch(()=>{})
                }
            })
            window.addEventListener('bluefin-native', () => {
                window.webkit.messageHandlers.bluefinPage.postMessage('{"op":"native"}').catch(()=>{})
            })
        })()
        """
    }

    func makeView() -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.allowsInlineMediaPlayback = true
        configuration.allowsAirPlayForMediaPlayback = true
        configuration.allowsPictureInPictureMediaPlayback = true
        configuration.preferences.javaScriptCanOpenWindowsAutomatically = false
        configuration.setURLSchemeHandler(self, forURLScheme: Self.scheme)
        let controller = configuration.userContentController
        controller.add(self, contentWorld: .defaultClient, name: Self.connectHandler)
        controller.add(self, contentWorld: .page, name: "bluefinDock")
        controller.addScriptMessageHandler(self, contentWorld: .page, name: "bluefinGames")
        controller.addUserScript(WKUserScript(source: Self.connectScript, injectionTime: .atDocumentStart,
                                              forMainFrameOnly: true, in: .defaultClient))
        if library != nil {
            controller.addScriptMessageHandler(self, contentWorld: .page, name: "bluefinPage")
            controller.addUserScript(WKUserScript(source: Self.preferenceScript(.standard),
                                                  injectionTime: .atDocumentStart, forMainFrameOnly: true))
            let endpoints = """
            window.addEventListener('bluefin-music-library', event => {
                event.preventDefault()
                window.webkit.messageHandlers.bluefinPage.postMessage('{"op":"musicLibrary"}').catch(() => {})
            })
            window.addEventListener('bluefin-dock-placement', () => {
                const bottom = window.__bluefinNativeDockBottom
                if (Number.isInteger(bottom)) window.webkit.messageHandlers.bluefinDock.postMessage(bottom)
            })
            window.bluefinYouTubeHighlights = () => window.webkit.messageHandlers.bluefinPage.postMessage('{"op":"highlights"}')
            window.bluefinOpenYouTube = url => {
                window.webkit.messageHandlers.bluefinPage.postMessage(JSON.stringify({op:"youtube",url})).catch(()=>{})
                return true
            }
            """
            controller.addUserScript(WKUserScript(source: endpoints, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        }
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
        gameFiles.cancel()
        view.configuration.userContentController.removeScriptMessageHandler(forName: "bluefinGames", contentWorld: .page)
        view.configuration.userContentController.removeScriptMessageHandler(forName: "bluefinDock", contentWorld: .page)
        roomObservation = nil
        modeObservation = nil
        gameDisplayObservation = nil
        outputObservation = nil
        library?.close()
        view.configuration.userContentController.removeScriptMessageHandler(forName: "bluefinPage", contentWorld: .page)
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
        if message.name == "bluefinDock" {
            guard message.world == .page, frame.isMainFrame, frame.request.url == entry,
                  message.webView?.url == entry, origin.protocol == Self.scheme,
                  origin.host == root.host, origin.port == 0,
                  let value = message.body as? Int, let bottom = NativeMusicDock.placement(value) else { return }
            onDockPlacement(bottom)
            return
        }
        guard message.name == Self.connectHandler, message.world == .defaultClient,
              permitsConnect(isMainFrame: frame.isMainFrame, frameURL: frame.request.url, documentURL: message.webView?.url),
              origin.protocol == Self.scheme, origin.host == root.host, origin.port == 0 else { return }
        if message.body is NSNull { onConnect() }
        else if message.body as? String == "remote" { onRemote() }
    }

    static func hasTrustedInput(in view: WKWebView) async throws -> Bool {
        // The overload labeled in:in: is callback-based and returns Void.
        // Read the actual Boolean from the isolated client world.
        let result = try await view.evaluateJavaScript("window.bluefinHasInput()", in: nil, contentWorld: .defaultClient)
        return result as? Bool == true
    }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage,
                               replyHandler: @escaping (Any?, String?) -> Void) {
        let frame = message.frameInfo
        let origin = frame.securityOrigin
        if message.name == "bluefinGames" {
            guard message.world == .page, let view = message.webView,
                  permitsConnect(isMainFrame: frame.isMainFrame, frameURL: frame.request.url, documentURL: view.url),
                  origin.protocol == Self.scheme, origin.host == root.host, origin.port == 0,
                  let input = message.body as? [String:Any] else { replyHandler(nil,"Unavailable"); return }
            gameFiles.receive(input, view:view, reply:replyHandler)
            return
        }
        guard message.name == "bluefinPage", message.world == .page, let library, let view = message.webView,
              permitsConnect(isMainFrame: frame.isMainFrame, frameURL: frame.request.url, documentURL: view.url),
              origin.protocol == Self.scheme, origin.host == root.host, origin.port == 0,
              let text = message.body as? String, text.utf8.count <= 132096,
              let input = try? JSONSerialization.jsonObject(with:Data(text.utf8)) as? [String:Any],
              let operation = input["op"] as? String else { replyHandler(nil,"Unavailable"); return }
        // Games may hold 24 bounded levels and 16 explicitly remembered sources.
        // Only that preference can use an envelope larger than the normal limit.
        guard text.utf8.count <= 16384 || (operation == "preference" && input["key"] as? String == "bluefin.gpui.puzzles.v1")
        else { replyHandler(nil,"Unavailable"); return }
        Task { @MainActor [weak self, weak view] in
            do {
                guard let self, let view, self.active, library.current, view.url == self.entry else { throw CancellationError() }
                if ["play","youtube","favorite","record","native","sendRequest"].contains(operation) {
                    let authorized = try await Self.hasTrustedInput(in: view)
                    guard self.active, library.current, view.url == self.entry else { throw CancellationError() }
                    guard authorized else {
                        if operation == "play" {
                            replyHandler(#"{"playing":false,"reason":"input"}"#, nil)
                            return
                        }
                        throw CancellationError()
                    }
                }
                let value: String
                if operation == "musicLibrary" {
                    guard input.count == 1 else { throw CancellationError() }
                    self.onMusicLibrary()
                    value = "{}"
                } else if operation == "native" {
                    self.onNative()
                    value = "{}"
                } else if operation == "preference" {
                    guard let key = input["key"] as? String, let raw = input["raw"] as? String,
                          Self.validated(key,raw) else { throw CancellationError() }
                    UserDefaults.standard.set(raw,forKey:Self.preferencePrefix + key)
                    value = "{}"
                } else if operation == "highlights" {
                    value = await GPUIYouTube.highlights()
                } else if operation == "youtube" {
                    guard let raw = input["url"] as? String, let url = URL(string:raw), GPUIYouTube.permits(url) else { throw CancellationError() }
                    self.onYouTube(url)
                    value = "{}"
                } else {
                    let result = try await library.respond(Data(text.utf8))
                    value = result.image ? "image:" + result.data.base64EncodedString() : String(decoding:result.data,as:UTF8.self)
                }
                guard library.current, view.url == self.entry else { throw CancellationError() }
                replyHandler(value,nil)
            } catch { replyHandler(nil,"Unavailable") }
        }
    }

    func assetName(for request: URLRequest) -> String? {
        guard request.httpMethod == "GET", let url = request.url,
              url.absoluteString.hasPrefix(root.absoluteString) else { return nil }
        let name = String(url.absoluteString.dropFirst(root.absoluteString.count))
        if Self.core[name] != nil || Self.geometry.contains(name) || Self.cabinetImages.contains(name) { return name }
        let snippet = #"^snippets/[A-Za-z0-9_-]+-[0-9a-f]{16}/[A-Za-z0-9_-]+\.js\z"#
        guard name == "media-worker.js" || name == "room-mic.js" || name.range(of: snippet, options: .regularExpression) != nil,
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
            "Content-Type": Self.core[name] ?? (Self.geometry.contains(name) ? "application/octet-stream" : Self.cabinetImages.contains(name) ? "image/webp" : "text/javascript"),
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
        guard active, webView.url == entry else { return }
        setDockHeight(dockHeight, in: webView, force: true)
        // iOS reports capture (including mirroring) without identifying the
        // receiver. Don't infer AirPlay video from an audio route.
        gameDisplayObservation = NotificationCenter.default.publisher(for: UIScreen.capturedDidChangeNotification)
            .map { _ in () }.prepend(()).sink { [weak self, weak webView] _ in
                Task { @MainActor [weak self, weak webView] in
                    guard let self, self.active, let webView, webView.url == self.entry else { return }
                    let shared = webView.window?.windowScene?.screen.isCaptured ?? UIScreen.main.isCaptured
                    webView.evaluateJavaScript("window.bluefinScreenShared = \(shared)")
                }
            }
        modeObservation = NotificationCenter.default.publisher(for: Notification.Name("BluefinPlayerRoomModeChanged"))
            .sink { [weak self, weak webView] notification in
                guard let self, let webView, webView.url == self.entry,
                      let mode = notification.object as? String,
                      Self.validated("bluefin.gpui.rooms", mode) else { return }
                Task { @MainActor [weak self, weak webView] in
                    guard let self, let webView, webView.url == self.entry else { return }
                    _ = try? await webView.callAsyncJavaScript(
                        "window.dispatchEvent(new CustomEvent('bluefin-native-room-mode', {detail:mode}))",
                        arguments: ["mode": mode], in: nil, contentWorld: .page)
                }
            }
        roomObservation = RoomPolicy.shared.$constrained.sink { [weak self, weak webView] limited in
            guard let self, self.active, let webView, webView.url == self.entry else { return }
            webView.evaluateJavaScript("window.__bluefinConstrained = \(limited)")
        }
        // The local document can adjust its decorative radio needles without
        // sampling audio, activating a microphone or changing system volume.
        outputObservation = AVAudioSession.sharedInstance().observe(\.outputVolume, options: [.initial, .new]) {
            [weak self, weak webView] _, change in
            guard let level = change.newValue, (0...1).contains(level) else { return }
            Task { @MainActor [weak self, weak webView] in
                guard let self, self.active, let webView, webView.url == self.entry else { return }
                _ = try? await webView.callAsyncJavaScript("""
                    document.documentElement.dataset.bluefinOutput = String(level)
                    document.querySelectorAll('video').forEach(v => v.dispatchEvent(new Event('volumechange')))
                    """, arguments: ["level": NSNumber(value: level)], in: nil, contentWorld: .defaultClient)
            }
        }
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
    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { gameFiles.cancel(); onFailure() }
}
#endif

/// Only the inspected Music Assistant origin is eligible for this presentation.
/// This view has its own ephemeral login and no GPUI bridge or Bluefin cookies.
struct MusicAssistantHostView: View {
    #if os(iOS)
    @EnvironmentObject private var store: LibraryStore
    @State private var page: AssistantPage?
    @State private var invalidAddress = false
    #endif
    var body: some View {
        #if os(iOS)
        MusicAssistantView { server, allowLocal in
            guard let destination = AssistantPage(server: server, allowLocal: allowLocal, account: store.accountContext) else {
                invalidAddress = true
                return
            }
            page = destination
        }
        .onChange(of: store.accountContext) { _ in page = nil }
        .onChange(of: store.signingOut) { if $0 { page = nil } }
        .onChange(of: store.session) { if $0 == nil { page = nil } }
        .sheet(item: $page) { selected in
            BluefinNavigation {
                AssistantBrowser(page: selected)
                    .navigationTitle(selected.url.host ?? "Music Assistant")
                    .navigationBarTitleDisplayMode(.inline)
                    .toolbar {
                        ToolbarItem(placement: .confirmationAction) {
                            Button("Done") { page = nil }
                        }
                    }
            }
        }
        .alert("Check your Music Assistant address", isPresented: $invalidAddress) {
            Button("OK", role: .cancel) {}
        }
        #else
        MusicAssistantView()
        #endif
    }
}

#if os(iOS)
import WebKit

private struct AssistantBrowser: View {
    let page: AssistantPage
    @State private var failed = false
    var body: some View {
        if failed {
            VStack(spacing: 18) {
                Text("Music Assistant couldn’t open").font(.headline)
                Text("Check the server and its address. Sign-ins that leave this server must be completed in Music Assistant.")
                    .multilineTextAlignment(.center)
                Button("Try again") { failed = false }
            }.padding()
        } else {
            AssistantBrowserContent(page: page, failed: $failed).id(page.id)
        }
    }
}

@MainActor private struct AssistantBrowserContent: UIViewRepresentable {
    @EnvironmentObject private var store: LibraryStore
    let page: AssistantPage
    @Binding var failed: Bool

    func makeCoordinator() -> Delegate {
        Delegate(page, $failed) { [weak store] in
            guard let store, !store.signingOut, !store.preview, store.session != nil else { return nil }
            return store.accountContext
        }
    }
    func makeUIView(context: Context) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.allowsInlineMediaPlayback = true
        configuration.preferences.javaScriptCanOpenWindowsAutomatically = false
        let web = WKWebView(frame: .zero, configuration: configuration)
        web.navigationDelegate = context.coordinator
        web.uiDelegate = context.coordinator
        web.allowsBackForwardNavigationGestures = true
        guard context.coordinator.permits(page.url) else {
            context.coordinator.invalidate(web)
            return web
        }
        web.load(URLRequest(url: page.url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 15))
        return web
    }
    func updateUIView(_ view: WKWebView, context: Context) {
        if !context.coordinator.permits(page.url) { context.coordinator.invalidate(view) }
    }
    static func dismantleUIView(_ view: WKWebView, coordinator: Delegate) {
        coordinator.invalidate(view)
    }

    @MainActor final class Delegate: NSObject, WKNavigationDelegate, WKUIDelegate {
        let page: AssistantPage
        let failed: Binding<Bool>
        private let currentAccount: @MainActor () -> UUID?
        private var retired = false
        init(_ page: AssistantPage, _ failed: Binding<Bool>, currentAccount: @escaping @MainActor @Sendable () -> UUID?) {
            self.page = page
            self.failed = failed
            self.currentAccount = currentAccount
        }
        func permits(_ candidate: URL?) -> Bool {
            !retired && page.permits(candidate, account: currentAccount())
        }
        func invalidate(_ web: WKWebView) {
            guard !retired else { return }
            retired = true
            web.navigationDelegate = nil
            web.uiDelegate = nil
            web.stopLoading()
            web.pauseAllMediaPlayback()
            web.loadHTMLString("<!doctype html>", baseURL: nil)
            web.isHidden = true
        }
        func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                     decisionHandler: @escaping @MainActor @Sendable (WKNavigationActionPolicy) -> Void) {
            let allow = action.targetFrame != nil && permits(action.request.url)
            decisionHandler(allow ? .allow : .cancel)
            if !allow && action.targetFrame?.isMainFrame == true { failed.wrappedValue = true }
        }
        func webView(_ webView: WKWebView, decidePolicyFor response: WKNavigationResponse,
                     decisionHandler: @escaping @MainActor @Sendable (WKNavigationResponsePolicy) -> Void) {
            let allow = response.canShowMIMEType && permits(response.response.url)
                && (response.response as? HTTPURLResponse).map { (200...399).contains($0.statusCode) } == true
            decisionHandler(allow ? .allow : .cancel)
            if !allow && response.isForMainFrame { failed.wrappedValue = true }
        }
        func webView(_ webView: WKWebView, requestMediaCapturePermissionFor origin: WKSecurityOrigin,
                     initiatedByFrame frame: WKFrameInfo, type: WKMediaCaptureType,
                     decisionHandler: @escaping @MainActor @Sendable (WKPermissionDecision) -> Void) {
            decisionHandler(.deny)
        }
        func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
            if (error as NSError).code != NSURLErrorCancelled { failed.wrappedValue = true }
        }
        func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
            if (error as NSError).code != NSURLErrorCancelled { failed.wrappedValue = true }
        }
        func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { failed.wrappedValue = true }
    }
}
#endif
