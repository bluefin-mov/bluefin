import SwiftUI

#if os(iOS)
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

@MainActor enum NativePublisherLinks {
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
}
#endif

/// The native client retains its own Music Assistant token. Only the
/// reviewed server URL can leave the app, on a separate user action.
struct MusicAssistantHostView: View {
    #if os(iOS)
    @EnvironmentObject private var store: LibraryStore
    @Environment(\.scenePhase) private var phase
    @Environment(\.openURL) private var openURL
    @State private var page: AssistantPage?
    @State private var unavailable = false
    #endif

    var body: some View {
        #if os(iOS)
        MusicAssistantView { server, allowLocal in
            guard phase == .active, store.session != nil, !store.signingOut, !store.preview,
                  let target = AssistantPage(server: server, allowLocal: allowLocal, account: store.accountContext)
            else { unavailable = true; return }
            page = target
        }
        .alert(item: $page) { selected in
            Alert(title: Text("Open Music Assistant in your browser?"),
                  message: Text(verbatim: selected.url.absoluteString),
                  primaryButton: .default(Text("Open")) {
                      guard phase == .active, !store.signingOut, !store.preview, store.session != nil,
                            selected.permits(selected.url, account: store.accountContext) else { return }
                      openURL(selected.url) { if !$0 { unavailable = true } }
                  }, secondaryButton: .cancel())
        }
        .onChange(of: store.accountContext) { _ in page = nil }
        .onChange(of: store.signingOut) { if $0 { page = nil } }
        .onChange(of: store.session) { if $0 == nil { page = nil } }
        .onChange(of: phase) { if $0 != .active { page = nil } }
        .alert("Couldn’t open Music Assistant", isPresented: $unavailable) {
            Button("OK", role: .cancel) {}
        }
        #else
        MusicAssistantView()
        #endif
    }
}
