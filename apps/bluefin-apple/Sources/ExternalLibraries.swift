import Foundation
import SwiftUI

struct ExternalLibraryDescriptor: Codable, Hashable, Sendable {
    let kind: String
    let url: String
    var title: String? = nil
    var fields: [String: Any] {
        var result: [String: Any] = ["kind": kind, "url": url]
        if let title { result["title"] = title }
        return result
    }
}
struct SavedExternalLibrary: Codable, Hashable, Sendable, Identifiable {
    let id: String
    let descriptor: ExternalLibraryDescriptor
}
struct ExternalLibraryInspection: Decodable, Sendable {
    let schema: Int
    let descriptor: ExternalLibraryDescriptor
    let source: FreeLibrarySource
}
enum ExternalLibraryPreferences {
    static let key = "bluefin.freeLibraries.externalSources"
    static func decode(_ raw: String) -> [SavedExternalLibrary] {
        guard let data = raw.data(using: .utf8), data.count <= 262_144,
              let entries = try? JSONDecoder().decode([SavedExternalLibrary].self, from: data),
              entries.count <= 64, Set(entries.map(\.id)).count == entries.count else { return [] }
        return entries
    }
    static func saved(in preferences: UserDefaults = .standard) -> [SavedExternalLibrary] {
        decode(preferences.string(forKey: key) ?? "[]")
    }
    static func adding(_ entry: SavedExternalLibrary, to raw: String) throws -> String {
        guard let data = raw.data(using: .utf8), data.count <= 262_144,
              (try? JSONDecoder().decode([SavedExternalLibrary].self, from: data)) != nil else {
            throw BluefinError.message("Saved source settings could not be read. They have been preserved.")
        }
        var entries = decode(raw)
        guard !entries.contains(where: { $0.id == entry.id }) else {
            throw BluefinError.message("This source is already in your libraries.")
        }
        guard entries.count < 64 else { throw BluefinError.message("Remove a source before adding another.") }
        entries.append(entry)
        let encoded = try JSONEncoder().encode(entries)
        guard encoded.count <= 262_144, let result = String(data: encoded, encoding: .utf8) else {
            throw BluefinError.message("The source could not be saved.")
        }
        return result
    }
    static func removing(_ id: String, from raw: String) -> String {
        let entries = decode(raw).filter { $0.id != id }
        return (try? JSONEncoder().encode(entries)).flatMap { String(data: $0, encoding: .utf8) } ?? raw
    }
}

struct AddExternalLibraryView: View {
    @Environment(\.dismiss) private var dismiss
    @AppStorage(ExternalLibraryPreferences.key) private var saved = "[]"
    @AppStorage("publicCatalogCountry") private var country = PublicCatalogRegion.initial
    @State private var kind: String
    @State private var address = ""
    @State private var name = ""
    @State private var adding = false
    @State private var failure: String?
    @State private var task: Task<Void, Never>?
    init(kind: String = "rss", address: String = "", title: String = "") {
        _kind = State(initialValue: kind)
        _address = State(initialValue: address)
        _name = State(initialValue: title)
    }
    private let kinds = [("rss", "Podcast or media feed"), ("opds", "Book catalog"),
                         ("m3u", "Live TV playlist (M3U)"),
                         ("peertube", "PeerTube"), ("catalog", "Public media catalog"),
                         ("website", "Library or website"), ("youtube", "YouTube")]
    var body: some View {
        BluefinForm {
            Section {
                Picker("Source type", selection: $kind) {
                    ForEach(kinds, id: \.0) { entry in Text(entry.1).tag(entry.0) }
                }
                TextField(kind == "youtube" ? "YouTube link or ID" : "Public HTTPS address", text: $address)
                    .autocorrectionDisabled()
                    .accessibilityIdentifier("externalLibraryURL")
                TextField("Name (optional)", text: $name)
                    .accessibilityIdentifier("externalLibraryName")
            } footer: {
                Text("Add a public feed, book catalog, live TV playlist, or YouTube video, playlist, or channel. Use Bluefin Connect for a private Bluefin library.")
            }
            Section {
                Button(adding ? "Adding source…" : "Add source") {
                    task?.cancel(); adding = true; failure = nil
                    task = Task {
                        defer { adding = false }
                        do {
                            var input = address.trimmingCharacters(in: .whitespacesAndNewlines)
                            if kind == "youtube", !input.hasPrefix("https://") {
                                if let source = try? await YouTubePublicSource.parse(input) {
                                    input = source.watchUrl.absoluteString
                                } else {
                                    try Task.checkCancellation()
                                    input = try await YouTubePublicSelection.parse(input).watchUrl.absoluteString
                                }
                            }
                            let draft = ExternalLibraryDescriptor(kind: kind, url: input,
                                title: name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : name.trimmingCharacters(in: .whitespacesAndNewlines))
                            let result: ExternalLibraryInspection = try await FreeLibraryAPI.request("externalSourceInspect",
                                fields: ["source": draft.fields, "country": PublicCatalogRegion.codes.contains(country) ? country : "unselected"])
                            try Task.checkCancellation()
                            guard result.schema == 1, result.source.id.hasPrefix("custom-") else {
                                throw BluefinError.message("This public source could not be added.")
                            }
                            saved = try ExternalLibraryPreferences.adding(.init(id: result.source.id, descriptor: result.descriptor), to: saved)
                            dismiss()
                        } catch { if !Task.isCancelled { failure = error.localizedDescription } }
                    }
                }.disabled(adding || address.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    .accessibilityIdentifier("addExternalLibrary")
                if let failure { Text(failure).foregroundStyle(BluefinStyle.secondaryText) }
            }
        }
        .navigationTitle("Add a source").bluefinBackNavigation()
        .onDisappear { task?.cancel(); task = nil }
    }
}

// Directory metadata never authorizes playback. Following a show runs the same
// public-source inspection as a manually added RSS feed.
struct PodcastDirectory: Decodable, Sendable {
    struct Show: Decodable, Identifiable, Sendable {
        let collectionId: Int64
        let collectionName: String
        let artistName: String?
        let feedUrl: String?
        let collectionViewUrl: String?
        var artworkUrl600: String? = nil
        var artworkUrl100: String? = nil
        var artwork: URL? {
            guard let raw = artworkUrl600 ?? artworkUrl100, let url = FreeLibraryItem.webURL(raw),
                  url.host?.hasSuffix(".mzstatic.com") == true, url.port == nil else { return nil }
            return url
        }
        var id: Int64 { collectionId }
        var feed: URL? {
            guard let raw = feedUrl, raw.utf8.count <= 2048,
                  let url = FreeLibraryItem.webURL(raw), url.scheme == "https", url.fragment == nil,
                  url.user == nil, url.password == nil else { return nil }
            return url
        }
        var page: URL? {
            guard let raw = collectionViewUrl, let url = URL(string: raw), url.scheme == "https",
                  url.host == "podcasts.apple.com", url.user == nil, url.password == nil, url.port == nil else { return nil }
            return url
        }
    }
    let results: [Show]
    static func search(_ term: String) async throws -> [Show] {
        var parts = URLComponents(string: "https://itunes.apple.com/search")!
        parts.queryItems = [URLQueryItem(name: "term", value: term), URLQueryItem(name: "media", value: "podcast"),
                            URLQueryItem(name: "entity", value: "podcast"), URLQueryItem(name: "limit", value: "25"),
                            URLQueryItem(name: "country", value: Locale.current.regionCode ?? "US")]
        guard let url = parts.url else { throw URLError(.badURL) }
        let config = URLSessionConfiguration.ephemeral
        config.httpShouldSetCookies = false
        config.httpCookieStorage = nil
        config.urlCache = nil
        config.urlCredentialStorage = nil
        config.timeoutIntervalForResource = 14
        let session = URLSession(configuration: config, delegate: DirectoryDelegate(), delegateQueue: nil)
        defer { session.invalidateAndCancel() }
        let (bytes, response) = try await session.bytes(from: url)
        guard (response as? HTTPURLResponse)?.statusCode == 200,
              response.expectedContentLength <= 1_048_576 else { throw URLError(.badServerResponse) }
        var data = Data()
        for try await byte in bytes {
            guard data.count < 1_048_576 else { throw URLError(.dataLengthExceedsMaximum) }
            data.append(byte)
        }
        let page = try JSONDecoder().decode(Self.self, from: data)
        var seen = Set<Int64>()
        return page.results.prefix(25).filter {
            $0.id > 0 && !$0.collectionName.isEmpty && $0.collectionName.utf8.count <= 512 &&
            ($0.feed != nil || $0.page != nil) && seen.insert($0.id).inserted
        }
    }
}
final class DirectoryDelegate: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}

struct YouTubeSearchResults: Decodable, Sendable {
    struct Video: Decodable, Identifiable, Sendable {
        let id: String
        let title: String
        let channel: String
        var url: URL? {
            guard id.utf8.count == 11, id.utf8.allSatisfy({ byte in
                (65...90).contains(byte) || (97...122).contains(byte) || (48...57).contains(byte) || byte == 45 || byte == 95
            }), !title.isEmpty, title.utf8.count <= 1024, channel.utf8.count <= 1024 else { return nil }
            return URL(string: "https://www.youtube.com/watch?v=" + id)
        }
    }
    let items: [Video]
    var next: String? = nil
    var nextCursor: String? {
        guard let next, (1...256).contains(next.utf8.count), next.utf8.allSatisfy({
            (65...90).contains($0) || (97...122).contains($0) || (48...57).contains($0) ||
            $0 == 45 || $0 == 95 || $0 == 61
        }) else { return nil }
        return next
    }
    static func validSearch(_ term: String) -> Bool {
        (2...160).contains(term.count) && !term.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains)
    }

    static func webSearch(_ term: String) -> String {
        var parts = URLComponents(string: "https://www.youtube.com/results")!
        parts.queryItems = [URLQueryItem(name: "search_query", value: term)]
        return parts.url?.absoluteString.replacingOccurrences(of: "+", with: "%2B") ?? "https://www.youtube.com/"
    }
}

struct PodcastSearch: View {
    let term: String
    @EnvironmentObject private var store: LibraryStore
    @State private var shows: [PodcastDirectory.Show] = []
    @State private var trial = 0
    @State private var searching = false
    @State private var message: String?
    @State private var submitted = ""
    var body: some View {
        Group {
            Button {
                submitted = term
                trial += 1
            } label: {
                Label("Find shows on Apple Podcasts", systemImage: "magnifyingglass")
            }
            .disabled(searching || !(2...160).contains(term.count))
            .accessibilityIdentifier("publisherSearch")
            .task(id: trial) { await lookup() }
            .onChange(of: term) { _ in reset() }
            .onChange(of: store.accountContext) { _ in reset() }
            if searching { ProgressView() }
            if submitted == term {
                if let message { Text(message).foregroundStyle(.secondary) }
                ForEach(shows) { show in
                    NavigationLink {
                        List {
                            if let feed = show.feed {
                                NavigationLink(destination: AddExternalLibraryView(kind: "rss", address: feed.absoluteString, title: show.collectionName)) {
                                    Label("Follow in Bluefin", systemImage: "plus.circle")
                                }
                                Text("Adding this show lets Bluefin load episodes from " + (feed.host ?? "the publisher") + ".")
                            }
                            if let page = show.page { PublisherLink(title: "Open in Apple Podcasts", address: page.absoluteString) }
                        }.navigationTitle(show.collectionName).bluefinBackNavigation()
                    } label: {
                        VStack(alignment: .leading) {
                            Text(show.collectionName).font(.headline)
                            Text(show.artistName ?? "Podcast").foregroundStyle(.secondary)
                        }
                    }
                }
            }
        }
    }

    private func lookup() async {
        guard trial > 0, submitted == term, !submitted.isEmpty else { return }
        let current = trial, context = store.accountContext
        searching = true
        defer { if current == trial { searching = false } }
        message = nil; shows = []
        do {
            let results = try await PodcastDirectory.search(submitted)
            guard !Task.isCancelled, current == trial, context == store.accountContext else { return }
            shows = results
            if shows.isEmpty { message = "No matches. Try a different title." }
        } catch {
            guard !Task.isCancelled, current == trial else { return }
            message = "The podcast directory is unavailable. Add a public RSS feed below or try again."
        }
    }
    private func reset() {
        submitted = ""; searching = false; shows = []; message = nil; trial += 1
    }
}
