import SwiftUI

struct YouTubePublicCatalogPage: Decodable, Sendable {
    struct Item: Decodable, Sendable {
        let title: String
        let selection: YouTubePublicSelection
        let eligibility: YouTubePublicEligibility
    }
    let availability: String
    let items: [Item]
    let nextCursor: String?
}

/// Keep row positions and exact opaque cursors after the four resident pages are
/// evicted. A playlist can contain the same video more than once; row positions,
/// rather than video IDs, identify those separate provider occurrences.
struct YouTubeCatalogWindow {
    struct Page {
        let start: Int
        let count: Int
        let cursor: String?
        var items: [YouTubePublicCatalogPage.Item]?
        var range: Range<Int> { start..<(start + count) }
    }
    static let cacheLimit = 4
    static let markerLimit = 512
    private(set) var pages: [Page] = []
    private(set) var end = 0
    private(set) var nextCursor: String?
    private(set) var started = false
    var start: Int { pages.first?.start ?? 0 }
    var rows: Range<Int> { start..<end }
    var cachedCount: Int { pages.reduce(0) { $0 + ($1.items?.count ?? 0) } }
    var hasMore: Bool { !started || nextCursor != nil }

    func pageIndex(containing index: Int) -> Int? {
        var low = 0, high = pages.count
        while low < high {
            let middle = (low + high) / 2
            if pages[middle].start <= index { low = middle + 1 } else { high = middle }
        }
        guard low > 0, pages[low - 1].range.contains(index) else { return nil }
        return low - 1
    }
    func item(at index: Int) -> YouTubePublicCatalogPage.Item? {
        guard let position = pageIndex(containing: index), let items = pages[position].items else { return nil }
        let offset = index - pages[position].start
        return items.indices.contains(offset) ? items[offset] : nil
    }
    func cursor(at start: Int) -> String? {
        if let page = pages.first(where: { $0.start == start }) { return page.cursor }
        return nextCursor
    }
    func knows(_ cursor: String) -> Bool { pages.contains { $0.cursor == cursor } }

    mutating func install(_ page: YouTubePublicCatalogPage, at start: Int, cursor: String?) throws {
        guard page.availability == "ready", page.items.count <= 20 else {
            throw BluefinError.message("YouTube returned an invalid page.")
        }
        if let position = pages.firstIndex(where: { $0.start == start }) {
            guard page.items.count == pages[position].count else {
                throw BluefinError.message("This YouTube catalog changed. Refresh to load its current order.")
            }
            pages[position].items = page.items
            return // A reloaded earlier page cannot shrink the discovered range.
        }
        guard start == end, !started || nextCursor != nil else {
            throw BluefinError.message("This YouTube page no longer belongs to the current catalog.")
        }
        let next = end.addingReportingOverflow(page.items.count)
        guard !next.overflow else { throw BluefinError.message("Refresh this YouTube catalog to continue.") }
        if !page.items.isEmpty {
            pages.append(.init(start: start, count: page.items.count, cursor: cursor, items: page.items))
            end = next.partialValue
            if pages.count > Self.markerLimit { pages.removeFirst() }
        }
        nextCursor = page.nextCursor
        started = true
    }
    mutating func trim(around anchor: Int, visible: Set<Int>) {
        let keep = Set(pages.indices.filter { pages[$0].items != nil }.sorted {
            let a = visible.contains(where: pages[$0].range.contains)
            let b = visible.contains(where: pages[$1].range.contains)
            if a != b { return a }
            return abs(pages[$0].start - anchor) < abs(pages[$1].start - anchor)
        }.prefix(Self.cacheLimit))
        for position in pages.indices where !keep.contains(position) { pages[position].items = nil }
    }
}

@MainActor final class YouTubeCatalogModel: ObservableObject {
    typealias Loader = @MainActor (String?) async throws -> YouTubePublicCatalogPage
    @Published private(set) var window = YouTubeCatalogWindow()
    @Published private(set) var loading = false
    @Published private(set) var failures: [Int: String] = [:]
    @Published private(set) var needsRefresh = false
    private var scope: String?
    private var loader: Loader?
    private var generation = UUID()
    private var pending: Task<Void, Never>?
    private var visible = Set<Int>()
    private var anchor = 0
    private var endVisible = false
    var problem: String? { failures.keys.sorted().first.flatMap { failures[$0] } }

    func start(scope: String, loader: @escaping Loader) async {
        guard !Task.isCancelled else { return }
        if self.scope == scope, window.started {
            self.loader = loader
            schedule()
            return
        }
        clear()
        self.scope = scope
        self.loader = loader
        let token = generation
        await read(at: 0, token: token)
        if token == generation { schedule() }
    }
    func cancel() {
        generation = UUID()
        pending?.cancel(); pending = nil; loading = false
        visible = []; endVisible = false
    }
    func clear() {
        cancel()
        loader = nil; scope = nil; window = .init(); failures = [:]; needsRefresh = false; anchor = 0
    }
    func appear(_ index: Int) {
        visible.insert(index); anchor = index
        schedule()
    }
    func disappear(_ index: Int) {
        visible.remove(index)
        window.trim(around: anchor, visible: visible)
    }
    func showEnd(_ show: Bool) { endVisible = show; if show { schedule() } }
    func retry(_ start: Int) {
        guard !needsRefresh else { return }
        failures[start] = nil
        request(start)
    }
    private func schedule() {
        guard pending == nil, !loading, loader != nil, !needsRefresh else { return }
        let pages = Set(visible.compactMap { window.pageIndex(containing: $0) })
            .sorted { abs(window.pages[$0].start - anchor) < abs(window.pages[$1].start - anchor) }
        for position in pages.prefix(YouTubeCatalogWindow.cacheLimit) {
            let page = window.pages[position]
            if page.items == nil, failures[page.start] == nil { request(page.start); return }
        }
        if window.hasMore, failures[window.end] == nil,
           endVisible || visible.contains(where: { $0 >= window.end - 5 }) { request(window.end) }
    }
    private func request(_ start: Int) {
        guard pending == nil, !loading, !needsRefresh, failures[start] == nil else { return }
        let token = generation
        pending = Task { [weak self] in
            guard let self else { return }
            await read(at: start, token: token)
            guard generation == token else { return }
            pending = nil
            schedule()
        }
    }
    private func read(at start: Int, token: UUID) async {
        guard generation == token, let loader else { return }
        loading = true
        defer { if generation == token { loading = false } }
        do {
            let reloading = window.pages.contains { $0.start == start }
            var cursor = window.cursor(at: start)
            var followed = Set<String>()
            for _ in 0..<5 {
                let key = cursor ?? "<first>"
                guard followed.insert(key).inserted else {
                    throw BluefinError.message("YouTube repeated a page. Refresh to try again.")
                }
                let page = try await loader(cursor)
                try Task.checkCancellation()
                guard generation == token else { return }
                guard page.availability == "ready" else {
                    if page.availability == "cursorExpired" { needsRefresh = true }
                    let message = page.availability == "cursorExpired"
                        ? "This page expired. Refresh to start from the beginning."
                        : page.availability == "notFound"
                            ? "This YouTube source is unavailable or private."
                            : "YouTube browsing is currently unavailable."
                    throw BluefinError.message(message)
                }
                if let next = page.nextCursor,
                   next == cursor || (!reloading && (followed.contains(next) || window.knows(next))) {
                    throw BluefinError.message("YouTube repeated a page. Refresh to try again.")
                }
                if reloading || !page.items.isEmpty || page.nextCursor == nil {
                    try window.install(page, at: start, cursor: cursor)
                    window.trim(around: anchor, visible: visible)
                    failures[start] = nil
                    return
                }
                cursor = page.nextCursor
            }
            throw BluefinError.message("YouTube did not return a usable page. Try again.")
        } catch is CancellationError {} catch {
            if generation == token, !Task.isCancelled { failures[start] = error.localizedDescription }
        }
    }
}

struct YouTubePublicCatalogView: View {
    let source: YouTubePublicSource
    let title: String
    let canOpen: () -> Bool
    @EnvironmentObject private var store: LibraryStore
    @StateObject private var model = YouTubeCatalogModel()
    @State private var revision = UUID()
    @ScaledMetric(relativeTo: .body) private var rowHeight: CGFloat = 136

    var body: some View {
        let allowed = canOpen()
        let account = store.accountContext
        let paired = store.session != nil && !store.preview
        let scope = "\(source.watchUrl.absoluteString)|\(account)|\(paired)|\(revision)|\(allowed)"
        return List {
            if allowed {
                ForEach(model.window.rows, id: \.self) { index in
                    row(index)
                        .id(index)
                        .onAppear { model.appear(index) }
                        .onDisappear { model.disappear(index) }
                }
                if model.loading { ProgressView("Loading YouTube videos") }
                if let message = model.problem {
                    Text(message).foregroundStyle(.secondary)
                    if !model.needsRefresh, let start = model.failures.keys.sorted().first {
                        Button("Try again") { model.retry(start) }
                    }
                }
                if model.window.started, model.window.end == 0, !model.loading, model.problem == nil {
                    Text("This source has no public videos to show.").foregroundStyle(.secondary)
                }
                if model.window.hasMore, model.problem == nil {
                    Color.clear.frame(height: 1).accessibilityHidden(true)
                        .onAppear { model.showEnd(true) }
                        .onDisappear { model.showEnd(false) }
                }
                Button("Refresh") { revision = UUID() }
                #if os(tvOS)
                NavigationLink("Open channel or playlist on YouTube") {
                    YouTubeTVHandoffView(url: source.watchUrl, title: title, canOpen: canOpen)
                }
                #else
                Link("Open on YouTube", destination: source.watchUrl)
                #endif
            } else {
                Text("This source is disabled.").foregroundStyle(.secondary)
            }
        }
        .navigationTitle(title)
        .task(id: scope) {
            guard allowed else { model.clear(); return }
            await model.start(scope: scope) { cursor in
                guard canOpen(), store.accountContext == account,
                      (store.session != nil && !store.preview) == paired else { throw CancellationError() }
                var fields: [String: Any] = ["input": source.watchUrl.absoluteString]
                if let cursor { fields["cursor"] = cursor }
                let page: YouTubePublicCatalogPage
                if paired {
                    page = try await store.authenticated("youtubeHostedBrowse", fields: fields)
                } else {
                    guard let origin = YouTubePublicSource.publicOrigin else {
                        throw BluefinError.message("YouTube browsing is currently unavailable.")
                    }
                    fields["publicOrigin"] = origin
                    page = try await RustBridge.call("youtubePublicBrowse", fields: fields)
                }
                try Task.checkCancellation()
                guard canOpen(), store.accountContext == account,
                      (store.session != nil && !store.preview) == paired else { throw CancellationError() }
                return page
            }
        }
        .onDisappear { model.cancel() }
    }

    @ViewBuilder private func row(_ index: Int) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            if let item = model.window.item(at: index) {
                Text(item.title).font(.headline).lineLimit(2)
                #if os(tvOS)
                YouTubePublicButton(url: item.selection.watchUrl, title: item.title, canOpen: canOpen)
                #else
                if item.eligibility.availability == "ready" {
                    YouTubePublicButton(url: item.selection.watchUrl, title: item.title, canOpen: canOpen)
                }
                Link("Open on YouTube", destination: item.selection.watchUrl)
                #endif
            } else {
                if let start = model.window.pageIndex(containing: index).map({ model.window.pages[$0].start }),
                   let message = model.failures[start] {
                    Text(message).font(.caption).foregroundStyle(.secondary)
                } else {
                    ProgressView("Loading video")
                }
            }
        }
        .frame(minHeight: rowHeight, alignment: .leading)
        .padding(.vertical, 5)
    }
}

/// These are discovery starting points, never a substitute for YouTube's catalog
/// or the viewer's subscriptions. Channel IDs were checked against official feeds.
struct YouTubeDiscoveryTopic: Identifiable {
    let id: String
    let title: String
    let symbol: String
    let search: String
    let channels: [String]
    var url: URL { URL(string: YouTubeSearchResults.webSearch(search))! }
    static let all: [Self] = [
        .init(id: "science", title: "Science & space", symbol: "sparkles", search: "science and space", channels: ["UCLA_DiR1FfKNvjuUpBHmylQ", "UCHnyfMqiRRG1u-2MsSQLbXA", "UC7_gcs09iThXybpVgjHZ_7g", "UCZYTClx2T1of7BRZ86-8fow"]),
        .init(id: "learning", title: "Learning", symbol: "graduationcap", search: "education and learning", channels: ["UCsooa4yRKGN_zEE8iknghZA", "UCX6b17PVsYBQ0ip5gyeme-Q", "UCoxcjq-8xIDTYp3uz647V5A", "UCAuUUnT6oDeKwE6v1NGQxug"]),
        .init(id: "technology", title: "Technology", symbol: "desktopcomputer", search: "technology", channels: ["UCBJycsmduvYEL83R_U4JriQ", "UC8butISFwT-Wl7EV0hUK0BQ", "UCSMOQeBJ2RAnuFungnQOxLg", "UC6107grRI4m0o2-emgoDnAA"]),
        .init(id: "nature", title: "Nature & documentaries", symbol: "leaf", search: "nature documentaries", channels: ["UCwmZiChSryoWQCZMIQezgTg", "UCzR-rom72PHN9Zg7RML9EbA", "UCW39zufHfsuGgpLviKh297Q"]),
        .init(id: "music", title: "Music", symbol: "music.note", search: "live music performances", channels: ["UC4eYXhJI4-7wSWc8UNRwD4A", "UC3I2GFN_F8WudD_2jUZbojA"]),
        .init(id: "gaming", title: "Gaming", symbol: "gamecontroller", search: "gaming", channels: ["UC8aG3LDTDwNR1UQhSn9uVrw"]),
        .init(id: "sports", title: "Sports", symbol: "sportscourt", search: "sports highlights", channels: ["UCWJ2lWNubArHWmf3FIHbfcQ", "UCDVYQ4Zhbm3S2dlz7P1GBDg"]),
        .init(id: "cooking", title: "Food & cooking", symbol: "fork.knife", search: "cooking", channels: ["UCJFp8uSYCjXOMnkUyb3CQ3Q", "UCbpMy0Fg74eXXkvxJrtEn3w"]),
        .init(id: "travel", title: "Travel", symbol: "globe", search: "travel", channels: []),
        .init(id: "arts", title: "Arts & creativity", symbol: "paintpalette", search: "art and creativity", channels: ["UCj1VqrHhDte54oLgPG4xpuQ"]),
        .init(id: "podcasts", title: "Podcasts", symbol: "mic", search: "podcasts", channels: ["UCzQUP1qoWDoEbmsQxvdjxgQ"]),
        .init(id: "live", title: "Live", symbol: "dot.radiowaves.left.and.right", search: "live streams", channels: []),
    ]
}

/// Recent public uploads remain browsable while the wider provider search
/// is loading or unavailable. Search terms never leave the device here.
enum YouTubeGuestCatalog {
    static func channels(_ ids: [String]) -> [String] {
        var seen = Set<String>()
        return Array(ids.filter { value in
            value.utf8.count == 24 && value.range(of: "^UC[A-Za-z0-9_-]{22}$", options: .regularExpression) != nil
                && seen.insert(value).inserted
        }.prefix(64))
    }

    static func results(_ term: String, feeds: [String: [YouTubeSearchResults.Video]],
                        followed: [String] = []) -> [YouTubeSearchResults.Video] {
        let query = CatalogHit.normalize(term)
        guard !query.isEmpty else { return [] }
        let words = query.split(separator: " ")
        let topics = YouTubeDiscoveryTopic.all.filter { CatalogHit.normalize($0.title) == query || $0.id == query }
        let relevant = Set(topics.flatMap(\.channels))
        var seen = Set<String>()
        var matches = [(Int, YouTubeSearchResults.Video)]()
        for key in channels(followed + feeds.keys.sorted()) {
            for (index, item) in (feeds[key] ?? []).prefix(15).enumerated() {
                guard item.url != nil, !seen.contains(item.id) else { continue }
                let title = CatalogHit.normalize(item.title)
                let channel = CatalogHit.normalize(item.channel)
                let text = title + " " + channel
                let rank: Int
                if title == query { rank = 0 }
                else if channel == query { rank = 1 }
                else if title.contains(query) { rank = 2 }
                else if words.allSatisfy({ text.contains($0) }) { rank = 3 }
                else if relevant.contains(key) { rank = 4 }
                else { continue }
                seen.insert(item.id)
                matches.append((rank * 16 + index, item))
            }
        }
        return matches.sorted { lhs, rhs in
            if lhs.0 == rhs.0 { return lhs.1.id < rhs.1.id }
            return lhs.0 < rhs.0
        }.map(\.1)
    }
}

enum YouTubeAccountPage: String, CaseIterable, Identifiable {
    case home, subscriptions, library, history, account
    var id: Self { self }
    var title: String {
        switch self {
        case .home: return "Open YouTube"
        case .subscriptions: return "Subscriptions"
        case .library: return "Your library"
        case .history: return "Watch history"
        case .account: return "Account & Premium"
        }
    }
    var symbol: String {
        switch self {
        case .home: return "play.rectangle"
        case .subscriptions: return "rectangle.stack"
        case .library: return "play.rectangle.on.rectangle"
        case .history: return "clock.arrow.circlepath"
        case .account: return "person.crop.circle"
        }
    }
    var url: URL {
        let path: String
        switch self {
        case .home: path = "/"
        case .subscriptions: path = "/feed/subscriptions"
        case .library: path = "/feed/you"
        case .history: path = "/feed/history"
        case .account: path = "/paid_memberships"
        }
        return URL(string: "https://www.youtube.com" + path)!
    }
}

/// Search holds one provider page at a time. Opaque cursors preserve full browsing
/// without retaining an ever-growing collection of thumbnails and results.
@MainActor final class YouTubeSearchModel: ObservableObject {
    typealias Loader = @MainActor (String, String?) async throws -> YouTubeSearchResults
    @Published private(set) var items: [YouTubeSearchResults.Video] = []
    @Published private(set) var busy = false
    @Published private(set) var failure: String?
    @Published private(set) var page = 0
    @Published private(set) var nextCursor: String?
    @Published private(set) var loaded = false
    private var cursors: [String?] = [nil]
    private var generation = UUID()
    private var term = ""
    private var loader: Loader?
    var hasPrevious: Bool { page > 0 }
    var hasNext: Bool { nextCursor != nil }

    func start(term: String, loader: @escaping Loader) async {
        reset()
        guard YouTubeSearchResults.validSearch(term) else { return }
        self.term = term; self.loader = loader
        await read(index: 0, cursor: nil)
    }
    func nextPage() async {
        guard !busy, let nextCursor else { return }
        await read(index: page + 1, cursor: nextCursor)
    }
    func previousPage() async {
        guard !busy, page > 0, cursors.indices.contains(page - 1) else { return }
        await read(index: page - 1, cursor: cursors[page - 1])
    }
    func retry() async {
        guard !busy else { return }
        await read(index: page, cursor: cursors[page])
    }
    func reset() {
        generation = UUID(); items = []; busy = false; failure = nil
        page = 0; cursors = [nil]; nextCursor = nil; loaded = false; loader = nil
    }
    private func read(index: Int, cursor: String?) async {
        guard let loader, !busy else { return }
        let owner = generation
        busy = true; failure = nil
        defer { if owner == generation { busy = false } }
        do {
            let response = try await loader(term, cursor)
            try Task.checkCancellation()
            guard owner == generation else { return }
            guard response.items.count <= 20 else { throw URLError(.badServerResponse) }
            var seen = Set<String>()
            let videos = response.items.filter { $0.url != nil && seen.insert($0.id).inserted }
            if cursors.count <= index { cursors.append(cursor) }
            page = index; items = videos; loaded = true
            let next = response.nextCursor
            nextCursor = next.flatMap { value in cursors.prefix(index + 1).contains(where: { $0 == value }) ? nil : value }
        } catch {
            guard owner == generation, !Task.isCancelled else { return }
            failure = "Search in Bluefin is unavailable. Continue on YouTube to search its full catalog."
        }
    }
}

#if os(iOS)
import Foundation
import UIKit
import AuthenticationServices
import CryptoKit
import Security

struct YouTubeOAuthConfiguration: Equatable {
    let clientID: String
    var callbackScheme: String { clientID.split(separator: ".").reversed().joined(separator: ".") }
    var redirectURI: String { callbackScheme + ":/oauth2callback" }
    static func validated(clientID: String, schemes: [String]) -> Self? {
        guard clientID.utf8.count <= 256,
              clientID.range(of: "^[A-Za-z0-9_-]+\\.apps\\.googleusercontent\\.com$", options: .regularExpression) != nil else { return nil }
        let result = Self(clientID: clientID)
        return schemes.contains(result.callbackScheme) ? result : nil
    }
    static var bundled: Self? {
        guard let id = Bundle.main.object(forInfoDictionaryKey: "BluefinYouTubeClientID") as? String,
              let types = Bundle.main.object(forInfoDictionaryKey: "CFBundleURLTypes") as? [[String: Any]] else { return nil }
        return validated(clientID: id, schemes: types.flatMap { $0["CFBundleURLSchemes"] as? [String] ?? [] })
    }
    static var available: Bool { bundled != nil }
}

enum YouTubeAccountFailure: LocalizedError {
    case configuration, cancelled, invalidResponse, reconnect, permission, quota, unavailable, keychain, differentAccount
    var errorDescription: String? {
        switch self {
        case .configuration: return "YouTube account connection is not available in this build."
        case .cancelled: return "YouTube connection was cancelled."
        case .invalidResponse: return "YouTube returned an invalid response. Try again."
        case .reconnect: return "Connect your YouTube account again to continue."
        case .permission: return "YouTube did not grant access to this feature."
        case .quota: return "YouTube’s request limit has been reached. Try again later."
        case .unavailable: return "YouTube could not complete this request. Try again."
        case .keychain: return "Your YouTube connection could not be stored securely. Unlock this device and try again."
        case .differentAccount: return "A different YouTube account was selected. Connect that account before changing its subscriptions."
        }
    }
}

struct YouTubeAuthorizationAttempt {
    static let readScope = "https://www.googleapis.com/auth/youtube.readonly"
    static let writeScope = "https://www.googleapis.com/auth/youtube.force-ssl"
    let configuration: YouTubeOAuthConfiguration
    let state: String
    let verifier: String
    let scopes: Set<String>
    let expiresAt: Date
    static func make(_ configuration: YouTubeOAuthConfiguration, write: Bool = false) throws -> Self {
        func random() throws -> String {
            var bytes = [UInt8](repeating: 0, count: 32)
            guard SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes) == errSecSuccess else { throw YouTubeAccountFailure.unavailable }
            return encode(Data(bytes))
        }
        return try .init(configuration: configuration, state: random(), verifier: random(),
                         scopes: write ? [readScope, writeScope] : [readScope], expiresAt: Date().addingTimeInterval(600))
    }
    static func encode(_ data: Data) -> String {
        data.base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "")
    }
    var authorizationURL: URL {
        var parts = URLComponents(string: "https://accounts.google.com/o/oauth2/v2/auth")!
        parts.queryItems = [
            .init(name: "client_id", value: configuration.clientID), .init(name: "redirect_uri", value: configuration.redirectURI),
            .init(name: "response_type", value: "code"), .init(name: "scope", value: scopes.sorted().joined(separator: " ")),
            .init(name: "state", value: state), .init(name: "code_challenge_method", value: "S256"),
            .init(name: "code_challenge", value: Self.encode(Data(SHA256.hash(data: Data(verifier.utf8))))),
            .init(name: "access_type", value: "offline"), .init(name: "include_granted_scopes", value: "true"),
            .init(name: "prompt", value: "consent")
        ]
        return parts.url!
    }
    func code(from url: URL, now: Date = Date()) throws -> String {
        guard now < expiresAt, url.absoluteString.utf8.count <= 8192,
              let parts = URLComponents(url: url, resolvingAgainstBaseURL: false),
              parts.scheme == configuration.callbackScheme, parts.host == nil, parts.path == "/oauth2callback",
              parts.user == nil, parts.password == nil, parts.port == nil, parts.fragment == nil else { throw YouTubeAccountFailure.invalidResponse }
        let query = parts.queryItems ?? []
        guard Set(query.map(\.name)).count == query.count, query.first(where: { $0.name == "state" })?.value == state else { throw YouTubeAccountFailure.invalidResponse }
        if query.contains(where: { $0.name == "error" }) { throw YouTubeAccountFailure.cancelled }
        guard let code = query.first(where: { $0.name == "code" })?.value, !code.isEmpty, code.utf8.count <= 4096,
              !code.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains) else { throw YouTubeAccountFailure.invalidResponse }
        return code
    }
}

@MainActor private final class YouTubeAccountBrowser: NSObject, ASWebAuthenticationPresentationContextProviding {
    private var session: ASWebAuthenticationSession?
    private var continuation: CheckedContinuation<URL, Error>?
    private var attemptID = UUID()
    func authorize(_ attempt: YouTubeAuthorizationAttempt) async throws -> URL {
        cancel()
        let owner = UUID(); attemptID = owner
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { pending in
                continuation = pending
                let value = ASWebAuthenticationSession(url: attempt.authorizationURL, callbackURLScheme: attempt.configuration.callbackScheme) { [weak self] url, _ in
                    Task { @MainActor in self?.finish(url, owner: owner) }
                }
                value.presentationContextProvider = self
                session = value
                if !value.start() { finish(nil, owner: owner) }
            }
        } onCancel: { Task { @MainActor in if self.attemptID == owner { self.cancel() } } }
    }
    func cancel() {
        attemptID = UUID()
        let old = session; session = nil
        old?.cancel()
        let pending = continuation; continuation = nil
        pending?.resume(throwing: CancellationError())
    }
    private func finish(_ url: URL?, owner: UUID) {
        guard owner == attemptID else { return }
        session = nil
        let pending = continuation; continuation = nil
        if let url { pending?.resume(returning: url) }
        else { pending?.resume(throwing: YouTubeAccountFailure.cancelled) }
    }
    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows).first(where: \.isKeyWindow) ?? UIWindow()
    }
}

struct YouTubeGoogleToken: Codable {
    let clientID: String
    let accessToken: String
    let refreshToken: String?
    let expiresAt: Date
    let scopes: Set<String>
    var canRead: Bool { scopes.contains(YouTubeAuthorizationAttempt.readScope) || canWrite }
    var canWrite: Bool { scopes.contains(YouTubeAuthorizationAttempt.writeScope) || scopes.contains("https://www.googleapis.com/auth/youtube") }
    static func parse(_ data: Data, clientID: String, scopes: Set<String>, previousRefresh: String? = nil) throws -> Self {
        guard let value = try JSONSerialization.jsonObject(with: data) as? [String: Any],
              value["token_type"] as? String == "Bearer", let access = value["access_token"] as? String,
              valid(access), let seconds = value["expires_in"] as? Double, seconds > 0, seconds <= 86400 else { throw YouTubeAccountFailure.invalidResponse }
        let refresh = value["refresh_token"] as? String ?? previousRefresh
        guard refresh.map(valid) ?? true else { throw YouTubeAccountFailure.invalidResponse }
        let granted = (value["scope"] as? String).map { Set($0.split(separator: " ").map(String.init)) } ?? scopes
        let token = Self(clientID: clientID, accessToken: access, refreshToken: refresh,
                         expiresAt: Date().addingTimeInterval(seconds), scopes: granted)
        guard token.canRead else { throw YouTubeAccountFailure.permission }
        return token
    }
    private static func valid(_ value: String) -> Bool {
        !value.isEmpty && value.utf8.count <= 8192 && !value.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains)
    }
}

struct YouTubeAccountStorage {
    let load: @MainActor () throws -> YouTubeGoogleToken?
    let save: @MainActor (YouTubeGoogleToken) throws -> Void
    let remove: @MainActor () throws -> Void
    static func keychain(clientID: String) -> Self {
        let query: [String: Any] = [kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: (Bundle.main.bundleIdentifier ?? "Bluefin") + ".youtube.oauth",
            kSecAttrAccount as String: clientID]
        return .init(load: {
            var read = query; read[kSecReturnData as String] = true; read[kSecMatchLimit as String] = kSecMatchLimitOne
            var result: CFTypeRef?
            let status = SecItemCopyMatching(read as CFDictionary, &result)
            if status == errSecItemNotFound { return nil }
            guard status == errSecSuccess, let data = result as? Data, data.count <= 32768 else { throw YouTubeAccountFailure.keychain }
            return try JSONDecoder().decode(YouTubeGoogleToken.self, from: data)
        }, save: { token in
            let data = try JSONEncoder().encode(token)
            let status = SecItemUpdate(query as CFDictionary, [kSecValueData as String: data] as CFDictionary)
            if status == errSecItemNotFound {
                var write = query; write[kSecValueData as String] = data
                write[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
                guard SecItemAdd(write as CFDictionary, nil) == errSecSuccess else { throw YouTubeAccountFailure.keychain }
            } else if status != errSecSuccess { throw YouTubeAccountFailure.keychain }
        }, remove: {
            let status = SecItemDelete(query as CFDictionary)
            guard status == errSecSuccess || status == errSecItemNotFound else { throw YouTubeAccountFailure.keychain }
        })
    }
}

struct YouTubeSubscription: Identifiable, Equatable {
    let id: String
    let channelID: String
    let title: String
    let thumbnail: URL?
    static func validChannel(_ id: String) -> Bool {
        id.range(of: "^UC[A-Za-z0-9_-]{22}$", options: .regularExpression) != nil
    }
    static func parse(_ value: [String: Any]) -> Self? {
        guard let id = value["id"] as? String, (1...128).contains(id.utf8.count),
              id.utf8.allSatisfy({ (65...90).contains($0) || (97...122).contains($0) || (48...57).contains($0) || $0 == 45 || $0 == 95 || $0 == 61 }),
              let snippet = value["snippet"] as? [String: Any], let resource = snippet["resourceId"] as? [String: Any],
              let channel = resource["channelId"] as? String, validChannel(channel),
              let title = snippet["title"] as? String, !title.isEmpty, title.utf8.count <= 1024 else { return nil }
        let thumbs = snippet["thumbnails"] as? [String: [String: Any]]
        let raw = (thumbs?["medium"] ?? thumbs?["default"])?["url"] as? String
        let image = raw.flatMap { URL(string: $0) }.flatMap { url -> URL? in
            guard url.scheme == "https", url.user == nil, url.password == nil, url.port == nil,
                  let host = url.host, host.hasSuffix(".ggpht.com") || host.hasSuffix(".googleusercontent.com") || host == "i.ytimg.com" else { return nil }
            return url
        }
        return .init(id: id, channelID: channel, title: title, thumbnail: image)
    }
}

@MainActor final class YouTubeAccountModel: ObservableObject {
    typealias Sender = @MainActor (URLRequest) async throws -> (Data, HTTPURLResponse)
    typealias Authorizer = @MainActor (YouTubeAuthorizationAttempt) async throws -> URL
    static let shared = YouTubeAccountModel()
    @Published private(set) var subscriptions: [YouTubeSubscription] = []
    @Published private(set) var subscriptionsCursor: String?
    @Published private(set) var connected = false
    @Published private(set) var busy = false
    @Published private(set) var failure: String?
    @Published private(set) var accountRevision = UUID()
    private let configuration: YouTubeOAuthConfiguration?
    private let storage: YouTubeAccountStorage
    private let sender: Sender
    private let authorize: Authorizer
    private let browser: YouTubeAccountBrowser
    private var token: YouTubeGoogleToken?
    private var refresh: Task<YouTubeGoogleToken, Error>?
    private var generation = UUID()
    private var ownChannel: String?

    init(configuration: YouTubeOAuthConfiguration? = .bundled, storage: YouTubeAccountStorage? = nil,
         sender: Sender? = nil, authorizer: Authorizer? = nil) {
        self.configuration = configuration
        let vault = storage ?? .keychain(clientID: configuration?.clientID ?? "unconfigured")
        self.storage = vault
        let browser = YouTubeAccountBrowser(); self.browser = browser
        authorize = authorizer ?? { try await browser.authorize($0) }
        let config = URLSessionConfiguration.ephemeral
        config.httpShouldSetCookies = false; config.httpCookieStorage = nil; config.urlCredentialStorage = nil
        config.urlCache = nil; config.timeoutIntervalForRequest = 15
        let session = URLSession(configuration: config, delegate: DirectoryDelegate(), delegateQueue: nil)
        self.sender = sender ?? { request in
            let (data, response) = try await session.data(for: request)
            guard let response = response as? HTTPURLResponse else { throw YouTubeAccountFailure.unavailable }
            return (data, response)
        }
        if let configuration {
            do {
                if let saved = try vault.load(), saved.clientID == configuration.clientID, saved.canRead {
                    token = saved; connected = true
                }
            } catch { failure = YouTubeAccountFailure.keychain.localizedDescription }
        }
    }
    func connect() async {
        guard !busy else { return }
        generation = UUID(); refresh?.cancel(); refresh = nil
        let owner = generation
        busy = true; failure = nil
        defer { if owner == generation { busy = false } }
        do {
            try await signIn(write: false)
            try await refreshSubscriptions(reset: true)
        } catch is CancellationError {} catch { if owner == generation { failure = (error as? YouTubeAccountFailure ?? .unavailable).localizedDescription } }
    }
    private func signIn(write: Bool) async throws {
        guard let configuration else { throw YouTubeAccountFailure.configuration }
        let owner = generation
        let attempt = try YouTubeAuthorizationAttempt.make(configuration, write: write)
        let returned = try await authorize(attempt)
        try Task.checkCancellation()
        guard owner == generation else { throw CancellationError() }
        let code = try attempt.code(from: returned)
        let data = try await form("https://oauth2.googleapis.com/token", fields: [
            "client_id": configuration.clientID, "redirect_uri": configuration.redirectURI,
            "grant_type": "authorization_code", "code": code, "code_verifier": attempt.verifier])
        guard owner == generation else { throw CancellationError() }
        let signed = try YouTubeGoogleToken.parse(data, clientID: configuration.clientID, scopes: attempt.scopes,
                                                  previousRefresh: write ? token?.refreshToken : nil)
        if write, !signed.canWrite { throw YouTubeAccountFailure.permission }
        if write {
            guard let expected = ownChannel, YouTubeSubscription.validChannel(expected) else { throw YouTubeAccountFailure.reconnect }
            let identity = try await api("channels", query: ["part": "id", "mine": "true"], using: signed.accessToken)
            guard (identity["items"] as? [[String: Any]])?.first?["id"] as? String == expected else { throw YouTubeAccountFailure.differentAccount }
        }
        try Task.checkCancellation()
        guard owner == generation else { throw CancellationError() }
        try storage.save(signed)
        token = signed; connected = true
        if !write { accountRevision = UUID(); subscriptions = []; subscriptionsCursor = nil; ownChannel = nil }
    }
    func disconnect() async {
        generation = UUID(); accountRevision = UUID(); refresh?.cancel(); refresh = nil; browser.cancel()
        let old = token
        do { try storage.remove() } catch { busy = false; failure = YouTubeAccountFailure.keychain.localizedDescription; return }
        token = nil; connected = false; subscriptions = []; subscriptionsCursor = nil; ownChannel = nil
        let owner = generation
        failure = nil; busy = true
        defer { if owner == generation { busy = false } }
        if let revoke = old?.refreshToken ?? old?.accessToken {
            _ = try? await form("https://oauth2.googleapis.com/revoke", fields: ["token": revoke])
        }
    }
    func loadSubscriptions(reset: Bool = true) async {
        guard connected, !busy else { return }
        let owner = generation
        busy = true; failure = nil
        defer { if owner == generation { busy = false } }
        do { try await refreshSubscriptions(reset: reset) }
        catch is CancellationError {} catch { if owner == generation { failure = (error as? YouTubeAccountFailure ?? .unavailable).localizedDescription } }
    }
    private func refreshSubscriptions(reset: Bool) async throws {
        let owner = generation
        var query = ["part": "snippet", "mine": "true", "maxResults": "50", "order": "alphabetical"]
        if !reset {
            guard let cursor = subscriptionsCursor else { return }
            query["pageToken"] = cursor
        }
        let response = try await api("subscriptions", query: query)
        guard let rows = response["items"] as? [[String: Any]], rows.count <= 50 else { throw YouTubeAccountFailure.invalidResponse }
        let list = rows.compactMap(YouTubeSubscription.parse)
        guard list.count == rows.count, owner == generation else { throw YouTubeAccountFailure.invalidResponse }
        var seen = Set<String>()
        subscriptions = ((reset ? [] : subscriptions) + list).filter { seen.insert($0.id).inserted }
        let next = cursor(response["nextPageToken"])
        subscriptionsCursor = next == query["pageToken"] ? nil : next
        if ownChannel == nil {
            let identity = try await api("channels", query: ["part": "id", "mine": "true"])
            guard owner == generation else { throw CancellationError() }
            ownChannel = (identity["items"] as? [[String: Any]])?.first?["id"] as? String
        }
    }
    func subscribe(channelID: String) async {
        guard !busy, connected, YouTubeSubscription.validChannel(channelID) else { return }
        let owner = generation
        busy = true; failure = nil
        defer { if owner == generation { busy = false } }
        do {
            if token?.canWrite != true { try await signIn(write: true) }
            _ = try await api("subscriptions", query: ["part": "snippet"], method: "POST",
                              body: ["snippet": ["resourceId": ["kind": "youtube#channel", "channelId": channelID]]])
            try await refreshSubscriptions(reset: true)
        } catch is CancellationError {} catch { if owner == generation { failure = (error as? YouTubeAccountFailure ?? .unavailable).localizedDescription } }
    }
    func unsubscribe(_ subscription: YouTubeSubscription) async {
        guard !busy, connected, subscriptions.contains(where: { $0.id == subscription.id && $0.channelID == subscription.channelID }) else { return }
        let owner = generation
        busy = true; failure = nil
        defer { if owner == generation { busy = false } }
        do {
            if token?.canWrite != true { try await signIn(write: true) }
            _ = try await api("subscriptions", query: ["id": subscription.id], method: "DELETE")
            subscriptions.removeAll { $0.id == subscription.id }
        } catch is CancellationError {} catch { if owner == generation { failure = (error as? YouTubeAccountFailure ?? .unavailable).localizedDescription } }
    }
    func resolveChannel(_ input: String) async throws -> String {
        let value = input.trimmingCharacters(in: .whitespacesAndNewlines)
        if YouTubeSubscription.validChannel(value) { return value }
        guard value.hasPrefix("@"), (2...100).contains(value.count),
              !value.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) || CharacterSet.whitespacesAndNewlines.contains($0) }) else { throw YouTubeAccountFailure.invalidResponse }
        let response = try await api("channels", query: ["part": "id", "forHandle": value])
        guard let id = (response["items"] as? [[String: Any]])?.first?["id"] as? String,
              YouTubeSubscription.validChannel(id) else { throw YouTubeAccountFailure.invalidResponse }
        return id
    }
    func uploads(channelID: String, cursor: String? = nil) async throws -> YouTubeSearchResults {
        guard YouTubeSubscription.validChannel(channelID) else { throw YouTubeAccountFailure.invalidResponse }
        let channel = try await api("channels", query: ["part": "contentDetails", "id": channelID])
        guard let row = (channel["items"] as? [[String: Any]])?.first, row["id"] as? String == channelID,
              let details = row["contentDetails"] as? [String: Any], let related = details["relatedPlaylists"] as? [String: Any],
              let playlist = related["uploads"] as? String, Self.identifier(playlist, limit: 128) else { throw YouTubeAccountFailure.invalidResponse }
        var query = ["part": "snippet,contentDetails", "playlistId": playlist, "maxResults": "20"]
        if let cursor { guard self.cursor(cursor) != nil else { throw YouTubeAccountFailure.invalidResponse }; query["pageToken"] = cursor }
        let response = try await api("playlistItems", query: query)
        return try videos(response, playlist: true)
    }
    func search(term: String, cursor: String? = nil) async throws -> YouTubeSearchResults {
        guard YouTubeSearchResults.validSearch(term) else { throw YouTubeAccountFailure.invalidResponse }
        var query = ["part": "snippet", "type": "video", "q": term, "maxResults": "20", "videoEmbeddable": "true", "videoSyndicated": "true"]
        if let cursor { guard self.cursor(cursor) != nil else { throw YouTubeAccountFailure.invalidResponse }; query["pageToken"] = cursor }
        return try videos(await api("search", query: query), playlist: false)
    }
    private func videos(_ response: [String: Any], playlist: Bool) throws -> YouTubeSearchResults {
        guard let rows = response["items"] as? [[String: Any]], rows.count <= 20 else { throw YouTubeAccountFailure.invalidResponse }
        var seen = Set<String>()
        let items = rows.compactMap { row -> YouTubeSearchResults.Video? in
            let details = row["contentDetails"] as? [String: Any]
            let identity = row["id"] as? [String: Any]
            guard let id = (playlist ? details : identity)?["videoId"] as? String,
                  let snippet = row["snippet"] as? [String: Any], let title = snippet["title"] as? String else { return nil }
            let video = YouTubeSearchResults.Video(id: id, title: title,
                channel: (snippet["videoOwnerChannelTitle"] ?? snippet["channelTitle"]) as? String ?? "YouTube")
            return video.url != nil && seen.insert(id).inserted ? video : nil
        }
        return .init(items: items, next: cursor(response["nextPageToken"]))
    }
    private func cursor(_ value: Any?) -> String? {
        guard let value = value as? String, Self.identifier(value, limit: 256) else { return nil }
        return value
    }
    private static func identifier(_ value: String, limit: Int) -> Bool {
        (1...limit).contains(value.utf8.count) && value.utf8.allSatisfy {
            (65...90).contains($0) || (97...122).contains($0) || (48...57).contains($0) || $0 == 45 || $0 == 95 || $0 == 61
        }
    }
    private func accessToken() async throws -> String {
        guard let token, let configuration else { throw YouTubeAccountFailure.reconnect }
        if token.expiresAt > Date().addingTimeInterval(60) { return token.accessToken }
        if let refresh { return try await refresh.value.accessToken }
        guard let credential = token.refreshToken else { throw YouTubeAccountFailure.reconnect }
        let owner = generation
        let task = Task { @MainActor in
            let data = try await self.form("https://oauth2.googleapis.com/token", fields: [
                "grant_type": "refresh_token", "client_id": configuration.clientID, "refresh_token": credential])
            try Task.checkCancellation()
            guard owner == self.generation else { throw CancellationError() }
            let renewed = try YouTubeGoogleToken.parse(data, clientID: configuration.clientID, scopes: token.scopes, previousRefresh: credential)
            try self.storage.save(renewed); self.token = renewed
            return renewed
        }
        refresh = task
        defer { if owner == generation { refresh = nil } }
        return try await task.value.accessToken
    }
    private func api(_ resource: String, query: [String: String], method: String = "GET", body: [String: Any]? = nil,
                     using explicitToken: String? = nil) async throws -> [String: Any] {
        let owner = generation
        let access: String
        if let explicitToken { access = explicitToken } else { access = try await accessToken() }
        guard owner == generation else { throw CancellationError() }
        var parts = URLComponents(string: "https://www.googleapis.com/youtube/v3/" + resource)!
        parts.queryItems = query.sorted { $0.key < $1.key }.map { .init(name: $0.key, value: $0.value) }
        var request = URLRequest(url: parts.url!); request.httpMethod = method
        request.setValue("Bearer " + access, forHTTPHeaderField: "Authorization")
        if let body { request.httpBody = try JSONSerialization.data(withJSONObject: body); request.setValue("application/json", forHTTPHeaderField: "Content-Type") }
        let data = try await send(request)
        try Task.checkCancellation()
        guard owner == generation else { throw CancellationError() }
        if data.isEmpty { return [:] }
        guard let json = try JSONSerialization.jsonObject(with: data) as? [String: Any] else { throw YouTubeAccountFailure.invalidResponse }
        return json
    }
    private func form(_ url: String, fields: [String: String]) async throws -> Data {
        var parts = URLComponents(); parts.queryItems = fields.sorted { $0.key < $1.key }.map { .init(name: $0.key, value: $0.value) }
        var request = URLRequest(url: URL(string: url)!); request.httpMethod = "POST"
        request.httpBody = parts.percentEncodedQuery?.replacingOccurrences(of: "+", with: "%2B").data(using: .utf8)
        request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        return try await send(request)
    }
    private func send(_ request: URLRequest) async throws -> Data {
        let (data, response) = try await sender(request)
        guard data.count <= 2_097_152, response.url == request.url else { throw YouTubeAccountFailure.invalidResponse }
        switch response.statusCode {
        case 200...299: return data
        case 400: throw request.url?.host == "oauth2.googleapis.com" ? YouTubeAccountFailure.reconnect : YouTubeAccountFailure.unavailable
        case 401: throw YouTubeAccountFailure.reconnect
        case 403:
            let value = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
            let error = value?["error"] as? [String: Any]
            let reasons = (error?["errors"] as? [[String: Any]])?.compactMap { $0["reason"] as? String } ?? []
            throw reasons.contains(where: { ["quotaExceeded", "dailyLimitExceeded"].contains($0) }) ? YouTubeAccountFailure.quota : YouTubeAccountFailure.permission
        case 429: throw YouTubeAccountFailure.quota
        default: throw YouTubeAccountFailure.unavailable
        }
    }
}

@MainActor struct YouTubeAccountLibraryView: View {
    @ObservedObject var model: YouTubeAccountModel = .shared
    @State private var handle = ""
    @State private var removing: YouTubeSubscription?
    @State private var resolving = false
    @State private var resolutionFailure: String?
    var body: some View {
        if YouTubeOAuthConfiguration.available {
            VStack(alignment: .leading, spacing: 16) {
                HStack {
                    Text("Your subscriptions").font(.headline)
                    Spacer()
                    if model.busy { ProgressView() }
                    if model.connected {
                        Button("Disconnect") { Task { await model.disconnect() } }.font(.caption)
                    } else {
                        Button("Connect YouTube") { Task { await model.connect() } }.disabled(model.busy)
                    }
                }
                if let failure = model.failure { Text(failure).font(.caption).foregroundStyle(.secondary) }
                if model.connected {
                    ForEach(model.subscriptions) { subscription in
                        HStack(spacing: 12) {
                            NavigationLink {
                                YouTubeSubscribedUploadsView(subscription: subscription, model: model)
                            } label: {
                                HStack(spacing: 12) {
                                    AsyncImage(url: subscription.thumbnail) { image in image.resizable().scaledToFill() }
                                        placeholder: { Image(systemName: "person.crop.circle").resizable().scaledToFit() }
                                        .frame(width: 44, height: 44).clipShape(Circle())
                                    Text(subscription.title).font(.subheadline).lineLimit(2)
                                }
                            }
                            Spacer()
                            Button { removing = subscription } label: { Image(systemName: "minus.circle") }
                                .accessibilityLabel("Unsubscribe from " + subscription.title).disabled(model.busy)
                        }
                    }
                    if model.subscriptionsCursor != nil {
                        Button("More subscriptions") { Task { await model.loadSubscriptions(reset: false) } }.disabled(model.busy)
                    }
                    if model.subscriptions.isEmpty && !model.busy {
                        Text("No subscriptions to show.").font(.caption).foregroundStyle(.secondary)
                    }
                    DisclosureGroup("Add a subscription") {
                        VStack(alignment: .leading, spacing: 12) {
                            TextField("YouTube @handle or channel ID", text: $handle).autocorrectionDisabled().textInputAutocapitalization(.never)
                            Button(resolving ? "Finding channel…" : "Subscribe") {
                                resolving = true; resolutionFailure = nil
                                Task {
                                    defer { resolving = false }
                                    do { let id = try await model.resolveChannel(handle); await model.subscribe(channelID: id) }
                                    catch { resolutionFailure = error.localizedDescription }
                                }
                            }.disabled(handle.isEmpty || model.busy || resolving)
                            if let resolutionFailure { Text(resolutionFailure).font(.caption).foregroundStyle(.secondary) }
                        }.padding(.top, 10)
                    }
                    Button("Refresh subscriptions") { Task { await model.loadSubscriptions() } }.font(.caption).disabled(model.busy)
                }
            }
            .task { if model.connected { await model.loadSubscriptions() } }
            .confirmationDialog("Unsubscribe from " + (removing?.title ?? "this channel") + "?", isPresented: Binding(
                get: { removing != nil }, set: { if !$0 { removing = nil } }), titleVisibility: .visible) {
                if let removing {
                    Button("Unsubscribe", role: .destructive) { Task { await model.unsubscribe(removing) }; self.removing = nil }
                }
                Button("Cancel", role: .cancel) { removing = nil }
            }
        }
    }
}

@MainActor private struct YouTubeSubscribedUploadsView: View {
    let subscription: YouTubeSubscription
    @ObservedObject var model: YouTubeAccountModel
    @State private var result: YouTubeSearchResults?
    @State private var cursors: [String?] = [nil]
    @State private var page = 0
    @State private var loading = false
    @State private var failure: String?
    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 20) {
                if loading { ProgressView("Loading videos") }
                if let failure { Text(failure).foregroundStyle(.secondary) }
                ForEach(result?.items ?? []) { video in
                    VStack(alignment: .leading, spacing: 12) {
                        AsyncImage(url: URL(string: "https://i.ytimg.com/vi/" + video.id + "/hqdefault.jpg")) { image in
                            image.resizable().scaledToFit()
                        } placeholder: { Color.secondary.opacity(0.1).aspectRatio(16 / 9, contentMode: .fit) }
                        Text(video.title).font(.headline)
                        if let url = video.url {
                            YouTubePublicButton(url: url, title: video.title, canOpen: { model.connected })
                            Link("Watch on YouTube", destination: url)
                        }
                    }
                }
                HStack {
                    if page > 0 { Button("Previous page") { page -= 1 } }
                    Spacer()
                    if let next = result?.nextCursor, !cursors.contains(where: { $0 == next }) {
                        Button("Next page") {
                            if cursors.count > page + 1 { cursors.removeSubrange((page + 1)..<cursors.count) }
                            cursors.append(next); page += 1
                        }
                    }
                }.disabled(loading || !model.connected)
            }.padding(20)
        }
        .navigationTitle(subscription.title).bluefinBackNavigation().bluefinScreenSurface()
        .task(id: "\(model.accountRevision)|\(page)") {
            loading = true; failure = nil; result = nil
            defer { loading = false }
            guard model.connected else { return }
            do { result = try await model.uploads(channelID: subscription.channelID, cursor: cursors[page]) }
            catch is CancellationError {} catch { if !Task.isCancelled { failure = (error as? YouTubeAccountFailure ?? .unavailable).localizedDescription } }
        }
    }
}
#endif

// TV account, catalog and App Store links are separate from the embedded player.
#if os(tvOS)
struct YouTubeTVHandoffView: View {
    let url: URL
    let title: String
    var canOpen: () -> Bool = { true }
    @StateObject private var launch = YouTubeTVLaunchModel()
    @State private var storeFailed = false
    private var isVideo: Bool { YouTubeVideoButton.supports(url: url) }
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                Text("Continue in YouTube").font(.title2.bold())
                HStack(alignment: .top, spacing: 50) {
                    VStack(alignment: .leading, spacing: 22) {
                        Button {
                            Task { await launch.open(url, canOpen: canOpen) }
                        } label: {
                            Label(launch.phase == .opening ? "Opening YouTube…" : isVideo ? "Watch in YouTube" : "Open YouTube on this TV",
                                  systemImage: "play.rectangle")
                        }.bluefinActionStyle(primary: true).disabled(launch.phase == .opening || !canOpen())
                        if launch.phase == .unavailable {
                            Text("YouTube didn’t open this link. Open YouTube from the Apple TV Home screen, or scan the code to continue on your phone.")
                                .foregroundStyle(.secondary)
                        } else if launch.phase == .opened {
                            Text("YouTube opened. If this page or video didn’t appear, find it in YouTube using the title below.")
                                .foregroundStyle(.secondary)
                        }
                        Text(title).font(.headline)
                        Text(isVideo
                             ? "YouTube handles playback. Sign in there with your Premium account to use its benefits."
                             : "Sign in in YouTube’s left menu. Your subscriptions, library and Premium benefits belong to that account.")
                            .foregroundStyle(.secondary)
                        if !isVideo {
                            Text("For a category or search, use Search in YouTube. For your subscriptions or library, choose them in YouTube’s menu.")
                                .foregroundStyle(.secondary)
                        }
                        Button("Find YouTube in the App Store") {
                            UIApplication.shared.open(URL(string: "https://apps.apple.com/app/id544007664")!) { success in
                                storeFailed = !success
                            }
                        }.bluefinActionStyle()
                        if storeFailed {
                            Text("Open the App Store on Apple TV and search for YouTube by Google.")
                                .foregroundStyle(.secondary)
                        }
                        Text("To connect your phone: in YouTube on this TV, open Settings → Link with TV code. Enter that code in YouTube on your phone.")
                            .font(.caption).foregroundStyle(.secondary)
                    }.frame(maxWidth: .infinity, alignment: .leading)
                    VStack(spacing: 12) {
                        BluefinQrCode(text: url.absoluteString, compactControls: true, maximumArtworkWidth: 320)
                        Text("Open this exact page on your phone").font(.caption).foregroundStyle(.secondary)
                    }.frame(width: 350)
                }
            }.padding(48)
        }
        .bluefinScreenSurface().bluefinBackNavigation()
        .onDisappear { launch.cancel() }
    }
}
#endif
