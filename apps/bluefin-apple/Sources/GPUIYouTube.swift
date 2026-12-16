#if os(iOS) || os(tvOS)
import SwiftUI

/// Only the public feed and canonical YouTube destinations cross the GPUI
/// boundary. The browser, OAuth tokens and account library stay native.
enum GPUIYouTube {
    static func permits(_ url: URL) -> Bool {
        let raw = url.absoluteString
        guard raw.utf8.count <= 2048, raw.hasPrefix("https://www.youtube.com/"),
              let parts = URLComponents(url: url, resolvingAgainstBaseURL: false),
              parts.host == "www.youtube.com", parts.user == nil, parts.password == nil,
              parts.port == nil, parts.fragment == nil else { return false }
        if YouTubeAccountPage.allCases.contains(where: { $0.url.absoluteString == raw }) { return true }
        switch parts.percentEncodedPath {
        case "/watch":
            guard let query = parts.percentEncodedQuery, YouTubeVideoButton.supports(url: url),
                  query.range(of: #"^v=[A-Za-z0-9_-]{11}(&t=[1-9][0-9]{0,9}s)?\z"#,
                              options: .regularExpression) != nil else { return false }
            if let start = parts.queryItems?.last, start.name == "t" {
                return start.value.flatMap { Int32($0.dropLast()) } != nil
            }
            return true
        case "/playlist":
            guard let query = parts.percentEncodedQuery, query.hasPrefix("list=") else { return false }
            let id = query.dropFirst(5)
            return (12...80).contains(id.utf8.count) &&
                query.range(of: #"^list=(PL|UU|OLAK5uy_)[A-Za-z0-9_-]+\z"#, options: .regularExpression) != nil
        case "/results":
            guard let items = parts.queryItems, items.count == 1, items[0].name == "search_query",
                  let text = items[0].value else { return false }
            return YouTubeSearchResults.validSearch(text)
        default:
            guard parts.query == nil else { return false }
            if parts.percentEncodedPath.range(of: #"^/channel/UC[A-Za-z0-9_-]{22}\z"#,
                                              options: .regularExpression) != nil { return true }
            return YouTubeTVRoute.isPublicHandle(parts)
        }
    }

    @MainActor static func search(_ input: [String: Any], store: LibraryStore) async throws -> Data {
        guard let query = input["query"] as? String, YouTubeSearchResults.validSearch(query),
              store.session != nil, !store.preview,
              Set(input.keys).isSubset(of: ["op", "query", "cursor"]) else { throw CancellationError() }
        var fields: [String: Any] = ["query": query]
        if let value = input["cursor"] {
            guard let cursor = value as? String,
                  cursor.range(of: #"^[A-Za-z0-9_=-]{1,256}\z"#, options: .regularExpression) != nil
            else { throw CancellationError() }
            fields["cursor"] = cursor
        }
        let account = store.accountContext
        let page: YouTubeSearchResults
        #if os(iOS)
        if YouTubeAccountModel.shared.connected {
            page = try await YouTubeAccountModel.shared.search(term: query, cursor: fields["cursor"] as? String)
            guard YouTubeAccountModel.shared.connected else { throw CancellationError() }
        } else {
            page = try await store.authenticated("youtubeSearch", fields: fields)
        }
        #else
        page = try await store.authenticated("youtubeSearch", fields: fields)
        #endif
        guard store.accountContext == account, page.items.count <= 20 else { throw CancellationError() }
        let items = try page.items.map { video -> [String: String] in
            guard video.url != nil, !video.channel.isEmpty else { throw CancellationError() }
            return ["id":video.id, "title":video.title, "channel":video.channel]
        }
        var result: [String: Any] = ["items": items]
        if let cursor = page.nextCursor { result["next"] = cursor }
        return try JSONSerialization.data(withJSONObject: result)
    }

    #if os(iOS)
    private static let catalog = Highlights()
    static func highlights() async -> String { await catalog.read() }

    /// A closed/reopened GPUI sheet cannot start a second fan-out while a
    /// refresh is in progress. Both the channel list and the row count are fixed.
    private actor Highlights {
        var pending: Task<String, Never>?
        var cached = "[]"
        var validUntil = Date.distantPast

        func read() async -> String {
            if Date() < validUntil { return cached }
            if let pending { return await pending.value }
            let job = Task { await GPUIYouTube.loadHighlights() }
            pending = job
            cached = await job.value
            validUntil = Date().addingTimeInterval(cached == "[]" ? 30 : 300)
            pending = nil
            return cached
        }
    }

    private static func loadHighlights() async -> String {
        let topics = YouTubeDiscoveryTopic.all
        let channels = YouTubeGuestCatalog.channels(topics.flatMap { $0.channels.prefix(2) })
        var feeds = [String: [YouTubeSearchResults.Video]]()
        let deadline = Date().addingTimeInterval(8)
        await withTaskGroup(of: (String, [YouTubeSearchResults.Video]).self) { jobs in
            var queue = channels.makeIterator()
            for _ in 0..<4 {
                if let id = queue.next() { jobs.addTask { (id, await ChannelEntries.recent(id)) } }
            }
            jobs.addTask {
                try? await Task.sleep(nanoseconds: 8_000_000_000)
                return ("", [])
            }
            for await (id, entries) in jobs {
                guard !Task.isCancelled, !id.isEmpty, Date() < deadline else { jobs.cancelAll(); break }
                feeds[id] = entries
                if let next = queue.next() {
                    jobs.addTask { (next, await ChannelEntries.recent(next)) }
                } else if feeds.count == channels.count {
                    jobs.cancelAll()
                    break
                }
            }
        }
        return encode(feeds)
    }

    static func encode(_ feeds: [String: [YouTubeSearchResults.Video]]) -> String {
        var seen = Set<String>()
        var rows = [[String: String]]()
        feedRows: for index in 0..<15 {
            for topic in YouTubeDiscoveryTopic.all {
                for id in topic.channels.prefix(2) {
                    guard let feed = feeds[id], feed.indices.contains(index) else { continue }
                    let video = feed[index]
                    guard video.url != nil, !video.channel.isEmpty,
                          [video.title, video.channel].allSatisfy({
                              $0.rangeOfCharacter(from: .controlCharacters) == nil
                          }), seen.insert(video.id).inserted else { continue }
                    rows.append(["id": video.id, "title": video.title, "channel": video.channel, "topic": topic.title])
                    if rows.count == 240 { break feedRows }
                }
            }
        }
        guard let data = try? JSONSerialization.data(withJSONObject: rows), data.count <= 1_048_576 else { return "[]" }
        return String(decoding: data, as: UTF8.self)
    }
    #endif
}

struct GPUIYouTubeView: View {
    let url: URL
    #if os(iOS)
    @EnvironmentObject private var store: LibraryStore
    @Environment(\.dismiss) private var dismiss
    @State private var selection: YouTubePublicSelection?
    @State private var showOriginal = false
    @State private var showSubscriptions = false
    #endif

    var body: some View {
        if !GPUIYouTube.permits(url) {
            Text("This YouTube link is unavailable.")
        } else {
            #if os(tvOS)
            YouTubeTVHandoffView(url: url, title: url.absoluteString)
            #else
            if url == YouTubeAccountPage.subscriptions.url, YouTubeOAuthConfiguration.available {
                BluefinNavigation {
                    ScrollView {
                        YouTubeAccountLibraryView().padding()
                        Button("Open subscriptions on YouTube") { showSubscriptions = true }
                            .sheet(isPresented: $showSubscriptions) { YouTubePage(url: url).ignoresSafeArea() }
                    }
                    .navigationTitle("YouTube")
                    .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } } }
                }
            } else if url.path == "/watch", !showOriginal,
                      (store.session != nil && !store.preview) || YouTubePublicSource.publicOrigin != nil {
                if let selection {
                    YouTubeVideoSheet(url: url, title: "YouTube", publicSelection: selection,
                                      canOpen: { true }, onOpenOriginal: { showOriginal = true })
                } else {
                    ProgressView("Opening YouTube…").task(id: url) {
                        let parsed = try? await YouTubePublicSelection.parse(url.absoluteString)
                        guard !Task.isCancelled else { return }
                        if let parsed, parsed.watchUrl == url { selection = parsed } else { showOriginal = true }
                    }
                }
            } else {
                // Official watch/search/account pages work without an API key.
                // Safari owns the page and the viewer's Google session.
                YouTubePage(url: url).ignoresSafeArea()
            }
            #endif
        }
    }
}
#endif
