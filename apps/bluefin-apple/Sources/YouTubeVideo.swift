import SwiftUI
import UIKit
#if os(iOS) || os(visionOS)
import WebKit
#endif

struct YouTubePublicSelection: Decodable, Sendable {
    let schemaVersion: Int
    let kind: String
    let id: String
    let watchUrl: URL
    let startSeconds: UInt32

    static func parse(_ input: String) async throws -> Self {
        try await RustBridge.call("youtubePublicPrepare", fields: ["input": input])
    }
}

struct YouTubePublicSource: Decodable, Sendable {
    let kind: String
    let watchUrl: URL

    static func parse(_ input: String) async throws -> Self {
        try await RustBridge.call("youtubePublicSourcePrepare", fields: ["input": input])
    }

    static var publicOrigin: String? {
        guard let value = Bundle.main.object(forInfoDictionaryKey: "BluefinPublicCatalogOrigin") as? String,
              let url = URL(string: value), url.scheme == "https", url.host != nil,
              url.user == nil, url.password == nil, url.query == nil, url.fragment == nil else { return nil }
        return value
    }
}

struct YouTubePublicCatalogLink: View {
    let url: URL
    let title: String
    let canOpen: () -> Bool
    @State private var source: YouTubePublicSource?

    var body: some View {
        Group {
            if let source {
                NavigationLink {
                    YouTubePublicCatalogView(source: source, title: title, canOpen: canOpen)
                } label: {
                    Label(source.kind == "playlist" ? "Browse playlist" : "Browse channel",
                          systemImage: "rectangle.stack")
                }.buttonStyle(.borderedProminent).disabled(!canOpen())
            }
        }
        .task(id: url) {
            source = nil
            let selected = try? await YouTubePublicSource.parse(url.absoluteString)
            if !Task.isCancelled { source = selected }
        }
    }
}

struct YouTubePublicEligibility: Decodable, Sendable {
    struct Video: Decodable, Sendable {
        let videoId: String
        let madeForKids: Bool
    }
    let availability: String
    let videos: [Video]
    let expiresAt: UInt64?
}

/// Only explicitly selected public video and playlist links get an in-app
/// player. The caller can continue to offer its original-source link.
struct YouTubePublicButton: View {
    let url: URL
    let title: String
    var canOpen: () -> Bool = { true }
    @State private var selection: YouTubePublicSelection?

    var body: some View {
        #if os(iOS) || os(visionOS)
        Group {
            if let selection {
                YouTubeVideoButton(url: selection.watchUrl, title: title,
                                   publicSelection: selection, canOpen: canOpen)
                    .disabled(!canOpen())
            }
        }
        .task(id: url) {
            selection = nil
            let value = try? await YouTubePublicSelection.parse(url.absoluteString)
            if !Task.isCancelled { selection = value }
        }
        #elseif os(tvOS)
        if YouTubeVideoButton.supports(url: url) {
            YouTubeVideoButton(url: url, title: title, canOpen: canOpen).disabled(!canOpen())
        }
        #endif
    }
}

/// The official YouTube player is a platform SDK boundary. Rust validates the
/// source identity and current server admission; no URL enters AVPlayer.
struct YouTubeVideoButton: View {
    let url: URL
    var title: String
    var canOpen: () -> Bool
    private let publicSelection: YouTubePublicSelection?
    @State private var presented = false
    @State private var unavailable = false

    init(url: URL, title: String = "YouTube video", publicSelection: YouTubePublicSelection? = nil,
         canOpen: @escaping () -> Bool = { true }) {
        self.url = url
        self.title = title
        self.canOpen = canOpen
        self.publicSelection = publicSelection
    }

    static func supports(url: URL) -> Bool {
        let raw = url.absoluteString
        guard raw.count <= 2048, !raw.contains("\\"), !raw.contains("%"),
              raw.utf8.allSatisfy({ $0 > 32 && $0 < 127 }),
              let parts = URLComponents(url: url, resolvingAgainstBaseURL: false),
              parts.scheme == "https", parts.user == nil, parts.password == nil,
              parts.port == nil, parts.fragment == nil, let host = parts.host,
              ["youtube.com", "www.youtube.com", "m.youtube.com", "youtu.be"].contains(host) else { return false }
        let query = parts.queryItems ?? []
        guard Set(query.map(\.name)).count == query.count,
              !(query.contains { $0.name == "t" } && query.contains { $0.name == "start" }) else { return false }
        let id: String
        if host == "youtu.be" {
            guard !query.contains(where: { $0.name == "v" }) else { return false }
            let path = String(parts.path.dropFirst())
            id = path.hasSuffix("/") ? String(path.dropLast()) : path
        } else if parts.path == "/watch" {
            guard let value = query.first(where: { $0.name == "v" })?.value else { return false }
            id = value
        } else {
            guard !query.contains(where: { $0.name == "v" }) else { return false }
            let path = parts.path.split(separator: "/", omittingEmptySubsequences: false)
            guard path.count == 3 || (path.count == 4 && path[3].isEmpty),
                  path[0].isEmpty, ["shorts", "live", "embed"].contains(String(path[1])) else { return false }
            id = String(path[2])
        }
        return id.count == 11 && id.utf8.allSatisfy {
            (65...90).contains($0) || (97...122).contains($0) || (48...57).contains($0) || $0 == 45 || $0 == 95
        }
    }

    var body: some View {
        Group {
            #if os(iOS) || os(visionOS)
            Button {
                guard canOpen(), publicSelection != nil || Self.supports(url: url) else { unavailable = true; return }
                presented = true
            } label: {
                Label("Play with YouTube", systemImage: "play.rectangle")
            }
            .sheet(isPresented: $presented) {
                YouTubeVideoSheet(url: url, title: title, publicSelection: publicSelection, canOpen: canOpen)
            }
            #elseif os(tvOS)
            if Self.supports(url: url) {
                NavigationLink {
                    YouTubeTVHandoffView(url: url, title: title, canOpen: canOpen)
                } label: {
                    Label("Watch in YouTube", systemImage: "play.rectangle")
                }.disabled(!canOpen())
            } else {
                Button { unavailable = true } label: {
                    Label("Open on YouTube", systemImage: "arrow.up.forward.app")
                }
            }
            #endif
        }
        .alert("YouTube video unavailable", isPresented: $unavailable) {
            Button("OK", role: .cancel) {}
        } message: {
            Text("This link is no longer available here. Open the video in YouTube on a supported device.")
        }
    }
}

#if os(iOS) || os(visionOS)
private struct YouTubeAccountPreparation: Decodable, Sendable {
    let videoId: String
    let startSeconds: UInt32
    let watchUrl: URL
    let availability: String
    let canEmbed: Bool
    let madeForKids: Bool?
    let expiresAt: UInt64?
}

private struct YouTubePreparation {
    let videos: [String]
    let startSeconds: UInt32
    let expiresAt: UInt64
}

@MainActor private final class YouTubeVideoModel: ObservableObject {
    @Published var preparation: YouTubePreparation?
    @Published var status = "YouTube provides this video through its official player."
    @Published var busy = false
    @Published private(set) var requiresNewSelection = false
    private var work: Task<Void, Never>?
    private var generation = UUID()
    private(set) var claimingPlayback = false
    private var active = true
    weak var webView: WKWebView?

    func prepare(library: LibraryStore, url: URL, publicSelection: YouTubePublicSelection?,
                 canOpen: @escaping () -> Bool) {
        guard !busy, active, canOpen(), !requiresNewSelection else { return }
        let owner = generation
        let account = TrailersAccount.identity(library.session)
        let context = library.accountContext
        let paired = library.session != nil && !library.preview
        busy = true
        status = "Checking this video’s playback availability…"
        work = Task {
            defer { if generation == owner { busy = false; work = nil } }
            do {
                try Task.checkCancellation()
                guard generation == owner, active, canOpen(),
                      account == TrailersAccount.identity(library.session),
                      library.accountContext == context,
                      (library.session != nil && !library.preview) == paired else { throw CancellationError() }
                let prepared: YouTubePreparation?
                if let publicSelection {
                    prepared = try await publicPreparation(library: library, publicSelection)
                } else {
                    prepared = try await accountPreparation(library: library, url: url)
                }
                try Task.checkCancellation()
                guard generation == owner, active, canOpen(),
                      account == TrailersAccount.identity(library.session),
                      library.accountContext == context,
                      (library.session != nil && !library.preview) == paired else { return }
                guard let prepared, Double(prepared.expiresAt) > Date().timeIntervalSince1970 else { return }
                claimingPlayback = true
                defer { claimingPlayback = false }
                try await library.withDeviceMusicPlayback {
                    try await library.deviceMusic.stopPlayback()?.value
                    try Task.checkCancellation()
                    guard self.generation == owner, self.active, canOpen(),
                          account == TrailersAccount.identity(library.session),
                          library.accountContext == context,
                          (library.session != nil && !library.preview) == paired,
                          Double(prepared.expiresAt) > Date().timeIntervalSince1970 else { throw CancellationError() }
                    NotificationCenter.default.post(name: Notification.Name("bluefin.externalPlaybackWillStart"),
                                                    object: nil, userInfo: ["provider": "youtube"])
                    self.status = "Loading YouTube’s player…"
                    self.preparation = prepared
                }
            } catch is CancellationError {
            } catch {
                if generation == owner { status = "This video’s playback status could not be verified. Open it on YouTube." }
            }
        }
    }

    private func publicPreparation(library: LibraryStore, _ selection: YouTubePublicSelection) async throws -> YouTubePreparation? {
        let response: YouTubePublicEligibility
        if library.session != nil && !library.preview {
            response = try await library.authenticated("youtubeHostedEligibility",
                fields: ["input": selection.watchUrl.absoluteString])
        } else {
            guard let origin = YouTubePublicSource.publicOrigin else {
                reportAvailability("notConfigured")
                return nil
            }
            response = try await RustBridge.call("youtubePublicEligibility",
                fields: ["input": selection.watchUrl.absoluteString, "publicOrigin": origin])
        }
        try Task.checkCancellation()
        guard response.availability == "ready", let expires = response.expiresAt,
              !response.videos.isEmpty else {
            reportAvailability(response.availability)
            return nil
        }
        return .init(videos: response.videos.map(\.videoId), startSeconds: selection.startSeconds,
                     expiresAt: expires)
    }

    private func accountPreparation(library: LibraryStore, url: URL) async throws -> YouTubePreparation? {
        let response: YouTubeAccountPreparation = try await library.authenticated("youtubePrepare",
            fields: ["url": url.absoluteString])
        try Task.checkCancellation()
        guard response.canEmbed, response.madeForKids != nil, let expires = response.expiresAt else {
            reportAvailability(response.availability)
            return nil
        }
        return .init(videos: [response.videoId], startSeconds: response.startSeconds, expiresAt: expires)
    }

    private func reportAvailability(_ value: String) {
        switch value {
        case "notConfigured": status = "The in-app YouTube player is unavailable. Open this link on YouTube."
        case "notEmbeddable": status = "An owner has disabled embedded playback. Open this link on YouTube."
        case "notFound": status = "This link or one of its videos is unavailable or private."
        case "playlistTooLarge": status = "Bluefin can check up to 50 videos in a playlist. Open the full playlist on YouTube."
        default: status = "Bluefin could not verify this link for embedded playback. Open it on YouTube."
        }
    }

    func playerReady(_ source: WKWebView) {
        guard source === webView else { return }
        status = "YouTube player ready."
        if active { source.evaluateJavaScript("window.bluefinStart?.()") }
    }

    func setActive(_ value: Bool) {
        active = value
        if !value {
            work?.cancel()
            webView?.evaluateJavaScript("window.bluefinPause?.()")
        }
        webView?.setAllMediaPlaybackSuspended(!value, completionHandler: nil)
    }

    func stop() {
        generation = UUID()
        work?.cancel(); work = nil; busy = false
        disposeWebView()
        preparation = nil
    }

    func disposeWebView(_ target: WKWebView? = nil) {
        guard let webView = target ?? self.webView else { return }
        webView.setAllMediaPlaybackSuspended(true, completionHandler: nil)
        webView.evaluateJavaScript("window.bluefinDispose?.()")
        webView.stopLoading()
        webView.configuration.userContentController.removeScriptMessageHandler(forName: "bluefinYouTube")
        webView.loadHTMLString("", baseURL: nil)
        if self.webView === webView { self.webView = nil }
    }

    func providerFailed(code: Int) {
        switch code {
        case 101, 150: status = "This video’s owner does not allow embedded playback. Open it on YouTube."
        case 100: status = "This video is unavailable or private. Open it on YouTube to check access."
        case 153: status = "YouTube could not verify this app’s player. Open this video on YouTube."
        default: status = "YouTube could not play this video here. Open it on YouTube."
        }
        disposeWebView()
        preparation = nil
    }

    func providerChangedSelection() {
        requiresNewSelection = true
        stop()
        status = "This YouTube video is no longer verified. Select a video in Bluefin to check it before playing."
    }
}

struct YouTubeVideoSheet: View {
    let url: URL
    let title: String
    let publicSelection: YouTubePublicSelection?
    let canOpen: () -> Bool
    var onOpenOriginal: (() -> Void)? = nil
    @EnvironmentObject private var library: LibraryStore
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var scenePhase
    @StateObject private var model = YouTubeVideoModel()
    @State private var privacyExpanded = false

    var body: some View {
        NavigationView {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    Text(title).font(.title2.bold())
                    if let preparation = model.preparation {
                        YouTubeOfficialPlayer(preparation: preparation, model: model)
                            .frame(minWidth: 200, maxWidth: .infinity, minHeight: 270, idealHeight: 300)
                            .background(BluefinStyle.background)
                            .accessibilityLabel("YouTube video player")
                    }
                    Text(model.status).foregroundStyle(.secondary)
                    if model.preparation == nil && !model.requiresNewSelection {
                        Text("Continue to accept YouTube’s Terms of Service and the Bluefin YouTube privacy notice below.")
                        Button("Agree and continue with YouTube") {
                            model.prepare(library: library, url: url, publicSelection: publicSelection, canOpen: canOpen)
                        }.buttonStyle(.borderedProminent).disabled(model.busy || !canOpen())
                    }
                    if model.busy { ProgressView() }
                    DisclosureGroup("Bluefin YouTube privacy notice", isExpanded: $privacyExpanded) {
                        VStack(alignment: .leading, spacing: 12) {
                            if publicSelection != nil, library.session == nil || library.preview {
                                Text("Bluefin uses YouTube API Services. Its public eligibility service sends the selected video or playlist ID to Google to check embedding and Made for Kids status. This check uses no Bluefin account.")
                            } else {
                                Text("Bluefin uses YouTube API Services. Your connected Bluefin library sends the selected video or playlist IDs to Google to check embedding and Made for Kids status.")
                            }
                            Text("YouTube’s player connects directly to Google and may receive your IP address, app identity, device information and cookies under Google’s Privacy Policy. Bluefin does not collect YouTube playback events, add these videos to your watch history, store Google credentials, or download their media. This applies to every video, including videos marked Made for Kids. Close the player to stop playback.")
                            Link("YouTube Terms of Service", destination: URL(string: "https://www.youtube.com/t/terms")!)
                            Link("Google Privacy Policy", destination: URL(string: "https://policies.google.com/privacy")!)
                        }.padding(.top, 10)
                    }
                    Button(model.requiresNewSelection ? "Open original selection on YouTube" : "Open on YouTube") {
                        guard canOpen() else { model.stop(); return }
                        model.stop()
                        if let onOpenOriginal {
                            onOpenOriginal()
                        } else {
                            UIApplication.shared.open(url)
                            dismiss()
                        }
                    }.buttonStyle(.bordered)
                }.padding(20)
            }
            .bluefinScreenSurface()
            .navigationTitle("YouTube")
            .toolbar { ToolbarItem(placement: .cancellationAction) {
                Button("Close") { model.stop(); dismiss() }
            } }
        }
        .navigationViewStyle(.stack)
        .onAppear { model.setActive(scenePhase == .active) }
        .onChange(of: scenePhase) { model.setActive($0 == .active) }
        .onChange(of: TrailersAccount.identity(library.session)) { _ in model.stop(); dismiss() }
        .onChange(of: library.accountContext) { _ in model.stop(); dismiss() }
        .onReceive(NotificationCenter.default.publisher(for: Notification.Name("bluefin.externalPlaybackWillStart"))) { event in
            if event.userInfo?["provider"] as? String != "youtube", !model.claimingPlayback {
                model.stop(); dismiss()
            }
        }
        .onDisappear { model.stop() }
    }
}

private struct YouTubeOfficialPlayer: UIViewRepresentable {
    let preparation: YouTubePreparation
    @ObservedObject var model: YouTubeVideoModel

    func makeCoordinator() -> Coordinator { Coordinator(model: model) }

    func makeUIView(context: Context) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.allowsInlineMediaPlayback = true
        configuration.allowsPictureInPictureMediaPlayback = false
        // This view is created only after an explicit Play selection and
        // eligibility check. Preserve that play intent through provider loading.
        configuration.mediaTypesRequiringUserActionForPlayback = []
        configuration.userContentController.add(context.coordinator, name: "bluefinYouTube")
        let view = WKWebView(frame: .zero, configuration: configuration)
        view.navigationDelegate = context.coordinator
        view.uiDelegate = context.coordinator
        view.isOpaque = false
        view.backgroundColor = .clear
        view.scrollView.backgroundColor = .clear
        view.scrollView.isScrollEnabled = false
        model.webView = view
        // The provider requires the installed app's real bundle ID, not the
        // media server, a fabricated web domain, or a credential-bearing URL.
        guard let identifier = Bundle.main.bundleIdentifier?.lowercased(),
              identifier.utf8.allSatisfy({ (97...122).contains($0) || (48...57).contains($0) || $0 == 45 || $0 == 46 }),
              let origin = URL(string: "https://" + identifier),
              let first = preparation.videos.first, preparation.videos.count <= 50,
              preparation.videos.allSatisfy({ id in
                  id.utf8.count == 11 && id.utf8.allSatisfy {
                      (65...90).contains($0) || (97...122).contains($0) || (48...57).contains($0) || $0 == 45 || $0 == 95
                  }
              }),
              Double(preparation.expiresAt) > Date().timeIntervalSince1970 else {
            DispatchQueue.main.async { model.providerFailed(code: 153) }
            return view
        }
        context.coordinator.origin = origin
        var embed = URLComponents()
        embed.scheme = "https"
        embed.host = "www.youtube-nocookie.com"
        embed.path = "/embed/" + first
        embed.queryItems = [
            .init(name: "enablejsapi", value: "1"), .init(name: "origin", value: origin.absoluteString),
            .init(name: "playsinline", value: "1"), .init(name: "controls", value: "1"),
            .init(name: "autoplay", value: "0"), .init(name: "start", value: String(preparation.startSeconds))
        ]
        if preparation.videos.count > 1 {
            embed.queryItems?.append(.init(name: "playlist", value: preparation.videos.dropFirst().joined(separator: ",")))
        }
        guard let embedURL = embed.url else {
            DispatchQueue.main.async { model.providerFailed(code: 2) }
            return view
        }
        let src = embedURL.absoluteString.replacingOccurrences(of: "&", with: "&amp;")
        let admittedIDs = preparation.videos.map { "\"\($0)\"" }.joined(separator: ",")
        let html = """
        <!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1">
        <meta name="referrer" content="strict-origin-when-cross-origin">
        <style>html,body{margin:0;width:100%;height:100%}iframe{display:block;width:100%;height:100%;min-width:200px;min-height:200px;border:0}</style></head><body>
        <iframe id="player" title="YouTube video" allow="autoplay; encrypted-media; fullscreen" allowfullscreen
        referrerpolicy="strict-origin-when-cross-origin"
        src="\(src)"></iframe>
        <script>
        let player,ready=false,retired=false,startPending=true,startRequested=false,deadline=null,deadlineAt=0,retry=null,deadlineGeneration=0;
        const admitted=new Set([\(admittedIDs)]);
        const report=(kind,code)=>window.webkit.messageHandlers.bluefinYouTube.postMessage({kind,code});
        const clearDeadline=()=>{
          deadlineGeneration++;
          if(deadline!==null){clearTimeout(deadline);deadline=null}
          if(retry!==null){clearTimeout(retry);retry=null}
          deadlineAt=0;
        };
        const retire=target=>{
          if(retired)return;
          retired=true;startPending=false;startRequested=false;clearDeadline();
          try{target?.stopVideo()}catch(_){}
          try{target?.destroy()}catch(_){}
        };
        const failWait=()=>{
          if(retired)return;
          if(!ready||startPending&&startRequested){retire(player);report('error',0)}
          else clearDeadline();
        };
        const waitForPlayback=()=>{
          if(retired||deadline!==null)return;
          const generation=++deadlineGeneration;
          deadlineAt=performance.now()+15000;
          deadline=setTimeout(()=>{
            if(retired||generation!==deadlineGeneration)return;
            failWait();
          },15000);
        };
        waitForPlayback();
        const cancelStart=()=>{startPending=false;startRequested=false;if(ready)clearDeadline()};
        window.bluefinPause=()=>{cancelStart();try{player?.pauseVideo()}catch(_){}};
        window.bluefinDispose=()=>retire(player);
        const videoID=target=>{
          try{
            const raw=target.getVideoUrl();
            if(typeof raw!=='string'||!raw||raw.length>2048)return null;
            const url=new URL(raw);
            if(url.protocol!=='https:'||url.username||url.password||url.port)return null;
            const host=url.hostname,path=url.pathname.split('/');
            const youtube=['www.youtube.com','youtube.com','m.youtube.com'].includes(host);
            let id;
            if(youtube&&url.pathname==='/watch'){
              const ids=url.searchParams.getAll('v');
              if(ids.length===1)id=ids[0];
            }else if(host==='youtu.be'&&path.length===2){
              id=path[1];
            }else if(path.length===3&&((youtube&&['embed','shorts','live'].includes(path[1]))||
                     (host==='www.youtube-nocookie.com'&&path[1]==='embed'))){
              id=path[2];
            }
            return id?.length===11&&/^[A-Za-z0-9_-]{11}$/.test(id)?id:null;
          }catch(_){return null}
        };
        const retireIfChanged=(target,playing=false,identity)=>{
          if(retired)return true;
          const id=identity===undefined?videoID(target):identity;
          if(id&&admitted.has(id))return false;
          if(!id&&!playing)return false;
          retire(target);
          report('selectionChanged',0);
          return true;
        };
        const attemptStart=()=>{
          if(!ready||retired||!startPending||!startRequested)return;
          if(deadline!==null&&performance.now()>=deadlineAt){failWait();return}
          const identity=videoID(player);
          if(retireIfChanged(player,false,identity))return;
          if(!identity){
            waitForPlayback();
            if(retry===null){
              const generation=deadlineGeneration;
              retry=setTimeout(()=>{
                if(retired||generation!==deadlineGeneration)return;
                retry=null;attemptStart();
              },100);
            }
            return;
          }
          startPending=false;startRequested=false;clearDeadline();player.playVideo();
        };
        window.bluefinStart=()=>{
          if(!ready||retired||!startPending)return;
          startRequested=true;attemptStart();
        };
        window.onYouTubeIframeAPIReady=()=>{if(retired)return;player=new YT.Player('player',{events:{
          onReady:event=>{if(!retireIfChanged(event.target)){
            if(!ready){ready=true;clearDeadline();report('ready',0)}
            attemptStart();
          }},
          onStateChange:event=>{
            if(retireIfChanged(event.target,event.data===1))return;
            if(event.data===2)cancelStart();else attemptStart();
          },
          onAutoplayBlocked:()=>{if(!retired)report('autoplayBlocked',0)},
          onError:event=>{if(!retired)report('error',event.data)}
        }})};
        </script>
        <script src="https://www.youtube.com/iframe_api" referrerpolicy="strict-origin-when-cross-origin" onerror="report('error',0)"></script>
        </body></html>
        """
        view.loadHTMLString(html, baseURL: origin)
        return view
    }

    func updateUIView(_ uiView: WKWebView, context: Context) {}

    static func dismantleUIView(_ uiView: WKWebView, coordinator: Coordinator) {
        coordinator.model?.disposeWebView(uiView)
        uiView.navigationDelegate = nil
        uiView.uiDelegate = nil
    }

    final class Coordinator: NSObject, WKScriptMessageHandler, WKNavigationDelegate, WKUIDelegate {
        weak var model: YouTubeVideoModel?
        var origin: URL?
        init(model: YouTubeVideoModel) { self.model = model }

        func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
            guard let source = message.webView, source === model?.webView,
                  message.frameInfo.isMainFrame, let body = message.body as? [String: Any] else { return }
            switch body["kind"] as? String {
            case "ready": model?.playerReady(source)
            case "autoplayBlocked": model?.status = "YouTube requires another tap. Use the player’s Play button."
            case "error": model?.providerFailed(code: body["code"] as? Int ?? 0)
            case "selectionChanged": model?.providerChangedSelection()
            default: break
            }
        }

        func webView(_ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction,
                     decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
            guard webView === model?.webView else { decisionHandler(.cancel); return }
            guard navigationAction.targetFrame?.isMainFrame != false else { decisionHandler(.allow); return }
            guard let url = navigationAction.request.url else { decisionHandler(.cancel); return }
            if url.scheme == "about" || url == origin { decisionHandler(.allow); return }
            if navigationAction.navigationType == .linkActivated, url.scheme == "https" {
                model?.setActive(false)
                UIApplication.shared.open(url)
            }
            decisionHandler(.cancel)
        }

        func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
                     for navigationAction: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
            guard webView === model?.webView else { return nil }
            if navigationAction.navigationType == .linkActivated,
               let url = navigationAction.request.url, url.scheme == "https" {
                model?.setActive(false)
                UIApplication.shared.open(url)
            }
            return nil
        }
    }
}
#endif

/// The TV app's video route is a best-effort handoff, not a playback API. Keep
/// the original HTTPS link for QR and universal-link fallback; an accepted URL
/// says nothing about playback or the viewer's YouTube account.
enum YouTubeTVRoute {
    static func isPublicHandle(_ parts: URLComponents) -> Bool {
        guard parts.query == nil, parts.percentEncodedPath.hasPrefix("/@") else { return false }
        let handle = parts.path.dropFirst(2).unicodeScalars
        guard (1...30).contains(handle.count), let first = handle.first, let last = handle.last,
              CharacterSet.alphanumerics.contains(first), CharacterSet.alphanumerics.contains(last)
        else { return false }
        let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "._-"))
        return handle.allSatisfy { allowed.contains($0) }
    }

    static func applicationURL(for url: URL) -> URL? {
        guard let parts = URLComponents(url: url, resolvingAgainstBaseURL: false),
              parts.scheme == "https", parts.user == nil, parts.password == nil,
              parts.port == nil, parts.fragment == nil,
              ["youtube.com", "www.youtube.com", "m.youtube.com", "youtu.be"].contains(parts.host ?? "") else { return nil }
        if YouTubeVideoButton.supports(url: url) {
            guard (parts.queryItems ?? []).allSatisfy({
                ["v", "t", "start", "list", "index", "si", "feature"].contains($0.name)
            }) else { return nil }
            let id: String?
            if parts.host == "youtu.be" { id = parts.path.split(separator: "/").first.map(String.init) }
            else if parts.path == "/watch" { id = parts.queryItems?.first { $0.name == "v" }?.value }
            else { id = parts.path.split(separator: "/").last.map(String.init) }
            return id.flatMap { URL(string: "youtube://watch/" + $0) }
        }
        // Public channel/playlist pages also have a usable exact-link QR handoff.
        if parts.path.range(of: "^/channel/UC[A-Za-z0-9_-]{22}$", options: .regularExpression) != nil,
           parts.query == nil { return URL(string: "youtube://") }
        if isPublicHandle(parts) { return URL(string: "youtube://") }
        if parts.path == "/playlist", let query = parts.queryItems, query.count == 1,
           query[0].name == "list", let id = query[0].value, (1...128).contains(id.utf8.count),
           id.utf8.allSatisfy({ (65...90).contains($0) || (97...122).contains($0) ||
               (48...57).contains($0) || $0 == 45 || $0 == 95 }) { return URL(string: "youtube://") }
        let accountPaths = ["/", "/feed/subscriptions", "/feed/you", "/feed/history", "/paid_memberships"]
        if accountPaths.contains(parts.path), parts.query == nil { return URL(string: "youtube://") }
        if parts.path == "/results", let query = parts.queryItems, query.count == 1,
           query[0].name == "search_query", let value = query[0].value,
           YouTubeSearchResults.validSearch(value) { return URL(string: "youtube://") }
        return nil
    }
}

@MainActor final class YouTubeTVLaunchModel: ObservableObject {
    enum Phase: Equatable { case idle, opening, opened, unavailable }
    typealias Opener = @MainActor (URL, Bool) async -> Bool
    @Published private(set) var phase: Phase = .idle
    private let opener: Opener
    private var generation = UUID()
    init(opener: Opener? = nil) {
        self.opener = opener ?? { url, universal in
            await withCheckedContinuation { continuation in
                UIApplication.shared.open(url, options: universal ? [.universalLinksOnly: true] : [:]) {
                    continuation.resume(returning: $0)
                }
            }
        }
    }
    func open(_ url: URL, canOpen: @MainActor () -> Bool = { true }) async {
        guard phase != .opening, canOpen(), let app = YouTubeTVRoute.applicationURL(for: url) else { return }
        let owner = UUID(); generation = owner; phase = .opening
        // Never discard a query or a channel by trying the bare app URL
        // before the official universal link has had a chance to handle it.
        let exactFirst = app.absoluteString == "youtube://" && url.path != "/"
        let opened = await opener(exactFirst ? url : app, exactFirst)
        guard generation == owner, !Task.isCancelled, canOpen() else { return }
        if opened { phase = .opened; return }
        let linked = await opener(exactFirst ? app : url, !exactFirst)
        guard generation == owner, !Task.isCancelled, canOpen() else { return }
        phase = linked ? .opened : .unavailable
    }
    func cancel() { generation = UUID(); phase = .idle }
}
