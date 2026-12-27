import SwiftUI
import Security

struct MusicAssistantCapabilities: Codable, Sendable {
    let search: Bool
    let library: Bool
    // Saved connections predate playlist support. Reconnect refreshes this.
    var playlists: Bool?
    var wholePlaylist: Bool?
    var favorites: Bool?
    let players: Bool
    let queue: Bool
    let play: Bool
    let resume: Bool
    let pause: Bool
    let next: Bool
    let previous: Bool
    let stop: Bool
}

struct MusicAssistantInfo: Codable, Sendable {
    let server: String
    let serverId: String
    let userId: String
    let name: String
    let username: String
    let version: String
    let schemaVersion: UInt64?
    let capabilities: MusicAssistantCapabilities
}

private struct MusicAssistantConnection: Codable, Sendable {
    let owner: String
    let info: MusicAssistantInfo
    let token: String
    let allowHttp: Bool
    var fields: [String: Any] {
        ["server": info.server, "token": token, "allowLocalHttp": allowHttp,
         "expectedServerId": info.serverId, "expectedUserId": info.userId]
    }
}

struct MusicAssistantPlaylist: Decodable, Identifiable, Equatable, Sendable {
    let id: String
    let title: String
    let dynamic: Bool
    let available: Bool

    // Library playlist identifiers are strictly decimal. This collection
    // is local to Bluefin and is never sent as a provider playlist ID.
    static let favorites = Self(id: "favorites", title: "Favorite Songs", dynamic: false, available: true)
}

struct MusicAssistantPlaylistPage: Decodable, Sendable {
    let items: [MusicAssistantPlaylist]
    let nextOffset: UInt64
    let hasMore: Bool
}

/// The only part of an MA track admitted to the Bluefin matching operation.
/// Album and version must survive the round trip to distinguish editions.
struct MusicAssistantRecording: Codable, Equatable, Sendable {
    let id: String
    let title: String
    let artists: [String]
    let album: String?
    let version: String?
    let isrc: String?
    let durationMs: UInt64?
    let explicit: Bool?
}

struct MusicAssistantTrack: Decodable, Identifiable, Equatable, Sendable {
    let id: String
    let uri: String
    let title: String
    let artist: String
    let album: String
    let duration: Double?
    let available: Bool
    let provider: String
    let position: UInt64?
    let match: MusicAssistantRecording?
}

struct MusicAssistantTrackPage: Decodable, Sendable {
    let items: [MusicAssistantTrack]
    let nextOffset: UInt64
    let hasMore: Bool
}

struct MusicAssistantReview {
    // createPlaylist accepts a single batch of up to 200 library IDs.
    static let limit = 200

    static func append(_ page: MusicAssistantTrackPage, to entries: inout [MusicAssistantTrack],
                       collection: MusicAssistantPlaylist? = nil) throws {
        let count = entries.count + page.items.count
        guard count <= limit else {
            throw BluefinError.message("Choose a playlist with up to 200 entries. Nothing was saved.")
        }
        guard page.items.count <= 50, page.nextOffset == UInt64(count),
              page.hasMore == (page.items.count == 50),
              page.items.enumerated().allSatisfy({ $0.element.position == UInt64(entries.count + $0.offset + 1) }) else {
            throw BluefinError.message("Music Assistant returned an incomplete playlist.")
        }
        if collection == .favorites {
            var seen = Set(entries.map(\.uri))
            guard page.items.allSatisfy({ !$0.uri.isEmpty && seen.insert($0.uri).inserted }) else {
                throw BluefinError.message("Favorite songs changed. Refresh the list before importing.")
            }
        }
        entries.append(contentsOf: page.items)
    }

    struct Match: Decodable, Sendable {
        enum Kind: String, Decodable, Sendable { case matched, ambiguous, missing }
        let kind: Kind
        let id: String?
    }

    struct Row: Identifiable {
        let track: MusicAssistantTrack
        let result: Match
        var id: String { track.id }
    }

    let playlist: MusicAssistantPlaylist
    let rows: [Row]
    var ids: [String] { rows.compactMap { $0.result.kind == .matched ? $0.result.id : nil } }
    var ambiguous: Int { rows.filter { $0.result.kind == .ambiguous }.count }
    var missing: Int { rows.count - ids.count - ambiguous }

    func confirms(_ current: [MusicAssistantTrack]) -> Bool {
        !ids.isEmpty && !playlist.dynamic && current == rows.map(\.track)
    }
}

struct MusicAssistantPlayer: Decodable, Identifiable, Sendable {
    let id: String
    let name: String
    let available: Bool
    let state: String
    let grouped: Bool
    let volume: UInt64?
}

struct MusicAssistantQueueItem: Decodable, Identifiable, Sendable {
    let id: String
    let title: String
    let artist: String
    let current: Bool
}

struct MusicAssistantQueue: Decodable, Sendable {
    let id: String?
    let name: String
    let state: String
    let items: [MusicAssistantQueueItem]
    let total: UInt64?
    let truncated: Bool?
}

/// Offscreen slots retain only their position, not provider URIs or track data.
struct MusicAssistantTrackSlot: Identifiable {
    let offset: UInt64
    let count: Int
    var items: [MusicAssistantTrack]?
    var id: UInt64 { offset }
}

@MainActor final class MusicAssistantModel: ObservableObject {
    @Published var server = ""
    @Published var token = ""
    @Published var allowHttp = false
    @Published var searchText = ""
    @Published private(set) var info: MusicAssistantInfo?
    @Published private(set) var players: [MusicAssistantPlayer] = []
    @Published private(set) var tracks: [MusicAssistantTrack] = []
    @Published private(set) var trackPages: [MusicAssistantTrackSlot] = []
    @Published private(set) var playlists: MusicAssistantPlaylistPage?
    var browsingCollection: Bool { playlists != nil || selectedPlaylist != nil }
    @Published private(set) var playlistOffset: UInt64 = 0
    @Published private(set) var selectedPlaylist: MusicAssistantPlaylist?
    @Published private(set) var review: MusicAssistantReview?
    @Published private(set) var transferProgress: String?
    private let playlistPageSize: UInt64 = 25
    @Published private(set) var queue: MusicAssistantQueue?
    @Published private(set) var selectedPlayerId: String?
    @Published private(set) var ready = false
    @Published private(set) var busy = false
    @Published private(set) var accountAvailable = false
    @Published private(set) var problem: String?
    @Published private(set) var status: String?
    @Published private(set) var isSearch = false
    @Published private(set) var offset: UInt64 = 0
    @Published private(set) var hasMore = false
    private var nextOffset: UInt64 = 0
    private var requestedLibraryPage: UInt64?
    private var activeLibraryPage: UInt64?
    private var failedLibraryPage: UInt64?
    private var visibleLibraryPages: [UInt64: Int] = [:]
    private var libraryPageRecency: [UInt64] = []
    var libraryCursor: UInt64 { nextOffset }
    var canRetryLibrary: Bool { failedLibraryPage != nil }
    private var connection: MusicAssistantConnection?
    private weak var store: LibraryStore?
    private var owner: String?
    private var accountGeneration: UUID?
    private var requestID: UUID?
    private var pending: Task<Void, Never>?

    private struct Request {
        let id: UUID
        let owner: String
        let generation: UUID
    }

    var connected: Bool { connection != nil }
    var isCurrentAccount: Bool {
        guard let store, let owner, !store.signingOut, !store.preview,
              accountGeneration == store.accountContext else { return false }
        return store.session.map(NativeIntegrations.identity) == owner
    }
    var selectedPlayer: MusicAssistantPlayer? {
        players.first { $0.id == selectedPlayerId && $0.available }
    }
    var canPlay: Bool { ready && !busy && selectedPlayer != nil && info?.capabilities.play == true }

    #if os(iOS)
    func openWebApp(_ open: @MainActor (String, Bool) -> Void) {
        guard isCurrentAccount, ready, !busy, let connection else { return }
        open(connection.info.server, connection.allowHttp)
    }
    #endif

    func attach(to store: LibraryStore) {
        detach()
        self.store = store
        accountGeneration = store.accountContext
        guard !store.signingOut, let session = store.session, !store.preview else { return }
        let owner = NativeIntegrations.identity(session)
        self.owner = owner
        accountAvailable = true
        do {
            if let saved = try MusicAssistantVault.load(owner: owner) {
                connection = saved
                info = saved.info
                server = saved.info.server
                allowHttp = saved.allowHttp
                reconnect()
            }
        } catch { problem = error.localizedDescription }
    }

    func detach() {
        pending?.cancel()
        pending = nil
        requestID = nil
        resetLibraryWindow()
        store = nil
        accountGeneration = nil
        owner = nil
        connection = nil
        info = nil
        players = []
        tracks = []
        queue = nil
        selectedPlayerId = nil
        token = ""
        server = ""
        searchText = ""
        allowHttp = false
        ready = false
        busy = false
        accountAvailable = false
        problem = nil
        status = nil
        offset = 0
        nextOffset = 0
        hasMore = false
        isSearch = false
    }

    private func check(_ request: Request) throws {
        guard !Task.isCancelled, isCurrentAccount, requestID == request.id,
              owner == request.owner, accountGeneration == request.generation else {
            throw CancellationError()
        }
    }

    private func run(_ body: @escaping @MainActor (Request) async throws -> Void) {
        guard !busy, pending == nil, isCurrentAccount, let owner, let generation = accountGeneration else { return }
        let request = Request(id: UUID(), owner: owner, generation: generation)
        requestID = request.id
        busy = true
        problem = nil
        status = nil
        pending = Task { [weak self] in
            guard let self else { return }
            defer {
                if self.requestID == request.id {
                    self.requestID = nil
                    self.pending = nil
                    self.transferProgress = nil
                    self.busy = false
                    self.scheduleLibraryPage()
                }
            }
            do {
                try self.check(request)
                try await body(request)
            } catch is CancellationError {
                // Account changes and view closure discard all late responses.
            } catch {
                do { try self.check(request) } catch { return }
                self.problem = error.localizedDescription
            }
        }
    }

    private func call<T: Decodable & Sendable>(_ operation: String, _ request: Request,
                                               fields: [String: Any] = [:]) async throws -> T {
        try check(request)
        guard let connection, ready else {
            throw BluefinError.message("Reconnect Music Assistant before using this action.")
        }
        var input = connection.fields
        for (key, value) in fields { input[key] = value }
        // Never pass the Bluefin session: these are separate service credentials.
        let result: T = try await RustBridge.call(operation, fields: input)
        try check(request)
        return result
    }

    func connect() {
        let endpoint = server.trimmingCharacters(in: .whitespacesAndNewlines)
        let secret = token.trimmingCharacters(in: .whitespacesAndNewlines)
        let http = allowHttp
        guard !endpoint.isEmpty, !secret.isEmpty else { return }
        run { [weak self] request in
            guard let self else { return }
            defer { if self.requestID == request.id { self.token = "" } }
            let result: MusicAssistantInfo = try await RustBridge.call("musicAssistantConnect",
                fields: ["server": endpoint, "token": secret, "allowLocalHttp": http])
            try self.check(request)
            let saved = MusicAssistantConnection(owner: request.owner, info: result, token: secret, allowHttp: http)
            try MusicAssistantVault.save(saved)
            self.connection = saved
            self.info = result
            self.server = result.server
            self.resetLibraryWindow()
            self.ready = true
            try await self.loadPlayers(request)
            if result.capabilities.library { try await self.loadLibrary(request, offset: 0) }
        }
    }

    func reconnect() {
        guard !busy, let saved = connection else { return }
        ready = false
        players = []
        resetLibraryWindow()
        queue = nil
        selectedPlayerId = nil
        run { [weak self] request in
            guard let self else { return }
            let result: MusicAssistantInfo = try await RustBridge.call("musicAssistantConnect", fields: saved.fields)
            try self.check(request)
            let updated = MusicAssistantConnection(owner: request.owner, info: result, token: saved.token, allowHttp: saved.allowHttp)
            try MusicAssistantVault.save(updated)
            self.connection = updated
            self.info = result
            self.ready = true
            try await self.loadPlayers(request)
            if result.capabilities.library { try await self.loadLibrary(request, offset: 0) }
        }
    }

    func disconnect() {
        guard !busy, let owner else { return }
        ready = false
        resetLibraryWindow()
        do {
            try MusicAssistantVault.clear(owner: owner)
            connection = nil
            info = nil
            players = []
            queue = nil
            selectedPlayerId = nil
            token = ""
            problem = nil
            status = nil
            hasMore = false
        } catch { problem = error.localizedDescription }
    }

    private func loadPlayers(_ request: Request) async throws {
        let result: [MusicAssistantPlayer] = try await call("musicAssistantPlayers", request)
        players = result
        if let selectedPlayerId, !result.contains(where: { $0.id == selectedPlayerId && $0.available }) {
            self.selectedPlayerId = nil
            queue = nil
        }
        if selectedPlayerId == nil {
            let available = result.filter(\.available)
            if available.count == 1 { selectedPlayerId = available[0].id }
        }
        if selectedPlayerId != nil, info?.capabilities.queue == true { try await loadQueue(request) }
    }

    func refreshPlayers() {
        run { [weak self] request in
            guard let self else { return }
            try await self.loadPlayers(request)
        }
    }

    func selectPlayer(_ id: String?) {
        guard !busy else { return }
        selectedPlayerId = id
        queue = nil
        if selectedPlayer != nil, info?.capabilities.queue == true { refreshQueue() }
    }

    private func resetLibraryWindow() {
        playlists = nil
        playlistOffset = 0
        selectedPlaylist = nil
        review = nil
        transferProgress = nil
        tracks = []
        trackPages = []
        visibleLibraryPages = [:]
        libraryPageRecency = []
        requestedLibraryPage = nil
        activeLibraryPage = nil
        failedLibraryPage = nil
        offset = 0
        nextOffset = 0
        hasMore = false
        isSearch = false
    }

    private func loadLibrary(_ request: Request, offset: UInt64) async throws {
        activeLibraryPage = offset
        defer { if requestID == request.id, activeLibraryPage == offset { activeLibraryPage = nil } }
        do {
            let page: MusicAssistantTrackPage = try await call("musicAssistantLibrary", request,
                fields: ["limit": 25, "offset": offset])
            if let index = trackPages.firstIndex(where: { $0.offset == offset }) {
                // A changed provider page must not shift the retained scroll slots.
                trackPages[index].items = Array(page.items.prefix(trackPages[index].count))
            } else {
                trackPages.append(MusicAssistantTrackSlot(offset: offset, count: page.items.count, items: page.items))
                trackPages.sort { $0.offset < $1.offset }
            }
            self.offset = offset
            if page.nextOffset >= nextOffset {
                nextOffset = page.nextOffset
                hasMore = page.hasMore && page.nextOffset > offset
            }
            failedLibraryPage = nil
            isSearch = false
            // The upstream cursor counts inspected rows, including unavailable
            // entries omitted by projection. Advance an empty page rather than
            // leaving an unfillable loading row at the visible end.
            if page.items.isEmpty, page.hasMore, page.nextOffset == nextOffset, page.nextOffset > offset {
                requestedLibraryPage = page.nextOffset
            }
            touchLibraryPage(offset)
            trimLibraryPages()
        } catch {
            if !(error is CancellationError) {
                do { try check(request); failedLibraryPage = offset } catch {}
            }
            throw error
        }
    }

    func libraryPage(_ offset: UInt64 = 0) {
        guard !busy, pending == nil, ready, info?.capabilities.library == true else { return }
        resetLibraryWindow()
        run { [weak self] request in
            guard let self else { return }
            try await self.loadLibrary(request, offset: offset)
        }
    }

    func libraryPageAppeared(_ offset: UInt64, index: Int) {
        guard !browsingCollection, !isSearch else { return }
        visibleLibraryPages[offset, default: 0] += 1
        touchLibraryPage(offset)
        if trackPages.first(where: { $0.offset == offset })?.items == nil {
            requestedLibraryPage = offset
            scheduleLibraryPage()
        }
        trimLibraryPages()
        if let page = trackPages.last, page.offset == offset, index >= max(0, page.count - 5) {
            loadMoreTracks()
        }
    }

    func libraryPageDisappeared(_ offset: UInt64) {
        if let count = visibleLibraryPages[offset], count > 1 { visibleLibraryPages[offset] = count - 1 }
        else { visibleLibraryPages[offset] = nil }
        trimLibraryPages()
    }

    func loadMoreTracks() {
        guard !isSearch, hasMore else { return }
        requestedLibraryPage = nextOffset
        scheduleLibraryPage()
    }

    func retryLibrary() {
        guard let failedLibraryPage else { return }
        self.failedLibraryPage = nil
        requestedLibraryPage = failedLibraryPage
        scheduleLibraryPage()
    }

    private func scheduleLibraryPage() {
        guard !busy, pending == nil, ready, !browsingCollection, !isSearch, info?.capabilities.library == true else { return }
        let visibleMissing = visibleLibraryPages.keys.sorted().first { offset in
            offset != failedLibraryPage && trackPages.first(where: { $0.offset == offset })?.items == nil
        }
        guard let target = visibleMissing ?? requestedLibraryPage, target != failedLibraryPage else { return }
        requestedLibraryPage = nil
        guard trackPages.first(where: { $0.offset == target })?.items == nil else { return }
        run { [weak self] request in
            guard let self else { return }
            try await self.loadLibrary(request, offset: target)
        }
    }

    private func touchLibraryPage(_ offset: UInt64) {
        libraryPageRecency.removeAll { $0 == offset }
        libraryPageRecency.append(offset)
    }

    private func trimLibraryPages() {
        var retained = trackPages.filter { $0.items != nil }.count
        for offset in libraryPageRecency where retained > 5 {
            guard visibleLibraryPages[offset] == nil, offset != activeLibraryPage,
                  let index = trackPages.firstIndex(where: { $0.offset == offset }), trackPages[index].items != nil else { continue }
            trackPages[index].items = nil
            retained -= 1
        }
        let cached = Set(trackPages.filter { $0.items != nil }.map(\.offset))
        libraryPageRecency.removeAll { !cached.contains($0) }
        if !isSearch, !browsingCollection { tracks = trackPages.compactMap(\.items).flatMap { $0 } }
    }

    func search() {
        let query = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty, info?.capabilities.search == true else { return }
        run { [weak self] request in
            guard let self else { return }
            let page: MusicAssistantTrackPage = try await self.call("musicAssistantSearch", request,
                fields: ["query": query, "limit": 25])
            self.resetLibraryWindow()
            self.tracks = page.items
            self.offset = 0
            self.nextOffset = 0
            self.hasMore = false
            self.isSearch = true
        }
    }

    func showPlaylists(at start: UInt64 = 0) {
        guard ready, info?.capabilities.playlists == true else { return }
        run { [weak self] request in
            guard let self else { return }
            let page: MusicAssistantPlaylistPage = try await self.call("musicAssistantPlaylists", request,
                fields: ["limit": self.playlistPageSize, "offset": start])
            self.resetLibraryWindow()
            self.playlists = page
            self.playlistOffset = start
        }
    }

    var previousPlaylists: UInt64 { playlistOffset - min(playlistOffset, playlistPageSize) }
    var previousTracks: UInt64 { offset - min(offset, playlistPageSize) }

    func closePlaylists() {
        guard !busy else { return }
        resetLibraryWindow()
        if info?.capabilities.library == true { libraryPage() }
    }

    private func collectionTracks(_ list: MusicAssistantPlaylist, request: Request,
                                  capabilities: MusicAssistantCapabilities, offset: UInt64,
                                  limit: UInt64) async throws -> MusicAssistantTrackPage {
        if list == .favorites {
            guard capabilities.favorites == true else {
                throw BluefinError.message("Reconnect Music Assistant to check for favorite songs.")
            }
            return try await call("musicAssistantFavoriteTracks", request,
                                  fields: ["limit": limit, "offset": offset])
        }
        return try await call("musicAssistantPlaylistTracks", request,
            fields: ["playlistId": list.id, "wholePlaylist": capabilities.wholePlaylist == true,
                     "limit": limit, "offset": offset])
    }

    func showPlaylist(_ list: MusicAssistantPlaylist, at start: UInt64 = 0) {
        guard ready, let capabilities = info?.capabilities, list.available,
              list == .favorites || playlists?.items.contains(list) == true,
              !list.dynamic || start == 0 else { return }
        run { [weak self] request in
            guard let self else { return }
            let page = try await self.collectionTracks(list, request: request, capabilities: capabilities,
                                                       offset: start, limit: self.playlistPageSize)
            if list == .favorites { self.resetLibraryWindow() }
            self.review = nil
            self.selectedPlaylist = list
            self.tracks = page.items
            self.offset = start
            self.hasMore = page.hasMore && !list.dynamic
            self.nextOffset = page.nextOffset
        }
    }

    func backToPlaylists() {
        guard !busy else { return }
        selectedPlaylist = nil
        review = nil
        tracks = []
        offset = 0
        nextOffset = 0
        hasMore = false
        status = nil
        problem = nil
    }

    private func snapshot(_ list: MusicAssistantPlaylist, _ request: Request) async throws -> [MusicAssistantTrack] {
        // Recheck the saved server/user before matching and again before the
        // single write. No Bluefin credentials are present on these requests.
        let current: MusicAssistantInfo = try await call("musicAssistantConnect", request)
        guard !list.dynamic, selectedPlaylist == list else {
            throw BluefinError.message("Reconnect Music Assistant and choose a fixed playlist.")
        }
        if list != .favorites {
            guard current.capabilities.playlists == true else {
                throw BluefinError.message("Reconnect Music Assistant to view playlists.")
            }
            let visible: MusicAssistantPlaylistPage = try await call("musicAssistantPlaylists", request,
                fields: ["limit": playlistPageSize, "offset": playlistOffset])
            guard visible.items.contains(list) else {
                throw BluefinError.message("The playlist changed or is no longer visible. Refresh your playlists.")
            }
        }
        var entries: [MusicAssistantTrack] = []
        while true {
            let page = try await collectionTracks(list, request: request, capabilities: current.capabilities,
                                                  offset: UInt64(entries.count), limit: 50)
            try MusicAssistantReview.append(page, to: &entries, collection: list)
            // A favorite filter may be subject to a server-specific page cap.
            // Require an empty terminal page instead of saving a partial list.
            if list == .favorites ? page.items.isEmpty : !page.hasMore { break }
        }
        guard !entries.isEmpty, !tracks.isEmpty,
              entries.dropFirst(Int(offset)).prefix(Int(playlistPageSize)).elementsEqual(tracks) else {
            throw BluefinError.message("The playlist changed. Open it again before reviewing.")
        }
        return entries
    }

    func reviewPlaylist() {
        guard let list = selectedPlaylist, !list.dynamic, !tracks.isEmpty, review == nil else { return }
        run { [weak self] request in
            guard let self, let store = self.store else { return }
            self.transferProgress = "Reading playlist…"
            let entries = try await self.snapshot(list, request)
            var rows: [MusicAssistantReview.Row] = []
            for (index, track) in entries.enumerated() {
                try self.check(request)
                self.transferProgress = "Matching \(index + 1) of \(entries.count) in Bluefin…"
                let match: MusicAssistantReview.Match
                if let recording = track.match, track.available {
                    let metadata = try JSONSerialization.jsonObject(with: JSONEncoder().encode(recording))
                    match = try await store.authenticated("musicServicesLibraryMatch", fields: ["track": metadata])
                    try self.check(request)
                } else {
                    match = .init(kind: .missing, id: nil)
                }
                rows.append(.init(track: track, result: match))
            }
            try self.check(request)
            self.review = MusicAssistantReview(playlist: list, rows: rows)
        }
    }

    func cancelReview() {
        if busy {
            guard transferProgress != nil, review == nil else { return }
            pending?.cancel()
        } else {
            review = nil
        }
    }

    private func alreadySaved(_ review: MusicAssistantReview, store: LibraryStore, request: Request) async throws -> Bool {
        let name = review.playlist.title
        let page = try await store.musicItems(type: "Playlist", query: name)
        try check(request)
        func canonical(_ id: String) -> String { id.lowercased().replacingOccurrences(of: "-", with: "") }
        let ids = review.ids.map(canonical)
        for item in page.Items where item.Type == "Playlist" && item.title.caseInsensitiveCompare(name) == .orderedSame {
            let members: ItemPage = try await store.authenticated("musicItems",
                fields: ["kind": "playlistItems", "playlistId": item.Id, "limit": MusicAssistantReview.limit])
            try check(request)
            if members.TotalRecordCount == ids.count, members.Items.map({ canonical($0.Id) }) == ids { return true }
        }
        return false
    }

    func saveReviewedPlaylist() {
        guard let review, selectedPlaylist == review.playlist, !review.ids.isEmpty else { return }
        run { [weak self] request in
            guard let self, let store = self.store else { return }
            self.transferProgress = "Verifying playlist…"
            let entries = try await self.snapshot(review.playlist, request)
            try self.check(request)
            guard review.confirms(entries) else {
                self.review = nil
                throw BluefinError.message("The playlist changed. Review the new order before saving.")
            }
            let exists = try await self.alreadySaved(review, store: store, request: request)
            try self.check(request)
            if exists {
                self.review = nil
                self.status = "This playlist is already in Bluefin."
                return
            }
            self.transferProgress = "Saving private playlist…"
            struct Created: Decodable, Sendable { let Id: String }
            do {
                let _: Created = try await store.authenticated("createPlaylist",
                    fields: ["name": review.playlist.title, "itemIds": review.ids])
            } catch {
                try self.check(request)
                self.review = nil
                throw BluefinError.message("Bluefin could not confirm the save. Check your playlists before trying again.")
            }
            try self.check(request)
            self.review = nil
            self.status = "Saved \(review.ids.count) songs in a private Bluefin playlist."
        }
    }

    private func loadQueue(_ request: Request) async throws {
        guard let player = selectedPlayer else { queue = nil; return }
        let result: MusicAssistantQueue = try await call("musicAssistantQueue", request, fields: ["playerId": player.id])
        queue = result
    }

    func refreshQueue() {
        guard info?.capabilities.queue == true else { return }
        run { [weak self] request in
            guard let self else { return }
            try await self.loadQueue(request)
        }
    }

    func play(_ track: MusicAssistantTrack, mode: String) {
        guard canPlay, track.available, tracks.contains(track),
              let player = selectedPlayer, ["play", "add"].contains(mode) else { return }
        run { [weak self] request in
            guard let self else { return }
            let _: EmptyValue = try await self.call("musicAssistantPlay", request,
                fields: ["playerId": player.id, "uri": track.uri, "mode": mode])
            self.status = mode == "add" ? "Add requested on \(player.name)." : "Playback requested on \(player.name)."
            if self.info?.capabilities.queue == true { try await self.loadQueue(request) }
        }
    }

    func control(_ action: String) {
        guard ready, let queueID = queue?.id else { return }
        run { [weak self] request in
            guard let self else { return }
            let _: EmptyValue = try await self.call("musicAssistantControl", request,
                fields: ["queueId": queueID, "action": action])
            try await self.loadQueue(request)
        }
    }
}

struct MusicAssistantView: View {
    @EnvironmentObject private var store: LibraryStore
    @StateObject private var model = MusicAssistantModel()
    @ScaledMetric(relativeTo: .body) private var trackRowHeight: CGFloat = 140
    private let openWeb: (@MainActor (String, Bool) -> Void)?

    init(openWeb: (@MainActor (String, Bool) -> Void)? = nil) {
        self.openWeb = openWeb
    }

    var body: some View {
        BluefinForm {
            if !model.accountAvailable || !model.isCurrentAccount {
                Section { Text("Sign in to your bluefin account to save its Music Assistant connection.") }
            } else if !model.connected {
                Section("Connect Music Assistant") {
                    TextField("https://music.example.com", text: $model.server).bluefinAddressInput()
                    SecureField("Music Assistant access token", text: $model.token)
                    if model.server.lowercased().hasPrefix("http:") {
                        Toggle("Allow trusted local HTTP", isOn: $model.allowHttp)
                    }
                    Text("Create an access token in your Music Assistant profile. Bluefin keeps this connection in this device's Keychain for the current bluefin account.")
                        .font(.footnote).foregroundStyle(.secondary)
                    Button("Connect") { model.connect() }
                        .disabled(model.busy || model.server.isEmpty || model.token.isEmpty)
                }
            } else {
                Section("Connection") {
                    if let info = model.info {
                        LabeledContentCompat("Account", value: info.username)
                        LabeledContentCompat("Server", value: info.name)
                        #if os(iOS)
                        if model.ready, let openWeb {
                            Button("Open Music Assistant web app") { model.openWebApp(openWeb) }
                            .disabled(model.busy)
                            .accessibilityIdentifier("musicAssistantOpenWeb")
                        }
                        #endif
                    }
                    if !model.ready { Button("Reconnect") { model.reconnect() }.disabled(model.busy) }
                    Button("Disconnect Music Assistant") { model.disconnect() }.disabled(model.busy)
                }
                if model.ready {
                    players
                    if model.info?.capabilities.playlists == true || model.info?.capabilities.favorites == true { playlists }
                    if !model.browsingCollection { library }
                    if model.info?.capabilities.queue == true { queue }
                }
            }
            if !model.browsingCollection, model.isCurrentAccount { feedback }
        }
        .navigationTitle("Music Assistant")
        .task(id: store.accountContext) { model.attach(to: store) }
        .onDisappear { model.detach() }
    }

    @ViewBuilder private var feedback: some View {
        if model.busy {
            Section {
                ProgressView(model.transferProgress ?? "Contacting Music Assistant")
                if model.transferProgress != nil, model.review == nil {
                    Button("Cancel matching") { model.cancelReview() }
                }
            }
        }
        if let status = model.status { Section { Text(status).foregroundStyle(.secondary) } }
        if let problem = model.problem { Section { Text(problem).foregroundStyle(BluefinStyle.text) } }
    }

    @ViewBuilder private var playlists: some View {
        Section("Playlists") {
            if let page = model.playlists {
                if model.selectedPlaylist != nil {
                    Button("Back to playlists") { model.backToPlaylists() }.disabled(model.busy)
                } else {
                    Button("Refresh playlists") { model.showPlaylists(at: model.playlistOffset) }.disabled(model.busy)
                }
                Button("Back to music library") { model.closePlaylists() }.disabled(model.busy)
                if model.selectedPlaylist == nil {
                    if model.playlistOffset > 0 {
                        Button("Previous playlists") { model.showPlaylists(at: model.previousPlaylists) }.disabled(model.busy)
                    }
                    ForEach(page.items) { list in
                        Button { model.showPlaylist(list) } label: {
                            HStack {
                                Text(list.title)
                                if !list.available { Text("Unavailable").foregroundStyle(.secondary) }
                                else if list.dynamic { Text("Dynamic").foregroundStyle(.secondary) }
                            }
                        }.disabled(model.busy || !list.available)
                    }
                    if page.items.isEmpty {
                        Text(model.playlistOffset == 0 ? "No playlists are visible to this account." : "End of playlists.")
                            .foregroundStyle(.secondary)
                    }
                    if page.hasMore {
                        Button("Next playlists") { model.showPlaylists(at: page.nextOffset) }.disabled(model.busy)
                    }
                }
            } else if model.selectedPlaylist == .favorites {
                Button("Back to music library") { model.closePlaylists() }.disabled(model.busy)
            } else {
                if model.info?.capabilities.favorites == true {
                    Button { model.showPlaylist(.favorites) } label: {
                        Label("Favorite Songs", systemImage: "star")
                    }.disabled(model.busy).accessibilityIdentifier("musicAssistantFavorites")
                }
                if model.info?.capabilities.playlists == true {
                    Button("Browse playlists") { model.showPlaylists() }
                        .disabled(model.busy).accessibilityIdentifier("musicAssistantPlaylists")
                }
            }
        }
        if model.browsingCollection { feedback }
        if let review = model.review {
            transferReview(review)
        } else if let list = model.selectedPlaylist {
            playlistTracks(list)
        }
    }

    private func playlistTracks(_ list: MusicAssistantPlaylist) -> some View {
        Section(list.title) {
            if list.dynamic {
                Text("This dynamic playlist changes on each request. Showing one sample for playback only.")
                    .font(.footnote).foregroundStyle(.secondary)
            } else if !model.tracks.isEmpty {
                Text("Review up to 200 entries. Bluefin searches your signed-in library by song title. Only matched library items can be saved. No audio is copied.")
                    .font(.footnote).foregroundStyle(.secondary)
                Button("Review matches in Bluefin") { model.reviewPlaylist() }
                    .disabled(model.busy).accessibilityIdentifier("musicAssistantReview")
            }
            if model.offset > 0 {
                Button("Previous tracks") { model.showPlaylist(list, at: model.previousTracks) }.disabled(model.busy)
            }
            ForEach(model.tracks) { track in trackRow(track) }
            if model.tracks.isEmpty {
                Text(model.offset == 0 ? "No tracks in this playlist." : "End of playlist.").foregroundStyle(.secondary)
            }
            if model.hasMore {
                Button("Next tracks") { model.showPlaylist(list, at: model.libraryCursor) }.disabled(model.busy)
            }
        }
    }

    private func transferReview(_ review: MusicAssistantReview) -> some View {
        Section("Review \(review.playlist.title)") {
            Text("\(review.ids.count) matched · \(review.missing) unavailable · \(review.ambiguous) ambiguous")
            Text("Only the matched songs below will be saved in Bluefin, in playlist order, including repeats.")
                .font(.footnote).foregroundStyle(.secondary)
            Button("Create private playlist in Bluefin") { model.saveReviewedPlaylist() }
                .disabled(model.busy || review.ids.isEmpty).accessibilityIdentifier("musicAssistantSave")
            Button("Cancel review") { model.cancelReview() }.disabled(model.busy)
            ForEach(review.rows) { row in
                VStack(alignment: .leading) {
                    Text("\(row.track.position ?? 0). \(row.track.title)")
                    if !row.track.artist.isEmpty { Text(row.track.artist).font(.subheadline) }
                    if let edition = row.track.match?.version { Text(edition).font(.caption) }
                    if let album = row.track.match?.album { Text(album).font(.caption).foregroundStyle(.secondary) }
                    switch row.result.kind {
                    case .matched: Text("Matched")
                    case .ambiguous: Text("Skipped · Ambiguous match")
                    case .missing: Text("Skipped · No available match")
                    }
                }
            }
        }
    }

    private var players: some View {
        Section("Play on") {
            Picker("Player", selection: Binding(get: { model.selectedPlayerId }, set: { model.selectPlayer($0) })) {
                Text("Select a player").tag(nil as String?)
                ForEach(model.players.filter(\.available)) { player in
                    Text(player.name).tag(Optional(player.id))
                }
            }.disabled(model.busy)
            if model.players.filter(\.available).isEmpty {
                Text("No available players are visible to this Music Assistant account.").foregroundStyle(.secondary)
            }
            if model.selectedPlayer?.grouped == true {
                Text("This player belongs to a Music Assistant group. Playback may use its grouped speakers.")
                    .font(.footnote).foregroundStyle(.secondary)
            }
            Button("Refresh players") { model.refreshPlayers() }.disabled(model.busy)
        }
    }

    private var library: some View {
        Section(model.isSearch ? "Search results" : "Music Assistant library") {
            if model.info?.capabilities.search == true {
                TextField("Search your Music Assistant library", text: $model.searchText)
                    .onSubmit { model.search() }
                HStack {
                    Button("Search") { model.search() }
                        .disabled(model.busy || model.searchText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    if model.info?.capabilities.library == true {
                        Button("Show library") { model.libraryPage() }.disabled(model.busy)
                    }
                }
            }
            if model.isSearch {
                ForEach(model.tracks) { track in trackRow(track) }
            } else {
                ForEach(model.trackPages) { page in
                    ForEach(0..<page.count, id: \.self) { index in
                        Group {
                            if let tracks = page.items, tracks.indices.contains(index) {
                                trackRow(tracks[index])
                            } else if page.items != nil {
                                Text("This track is no longer available.").foregroundStyle(.secondary).frame(height: trackRowHeight)
                            } else {
                                ProgressView("Loading track…").frame(height: trackRowHeight)
                            }
                        }
                        .onAppear { model.libraryPageAppeared(page.offset, index: index) }
                        .onDisappear { model.libraryPageDisappeared(page.offset) }
                    }
                }
                if model.hasMore {
                    ProgressView("Loading more tracks…")
                        .onAppear { model.loadMoreTracks() }
                }
                if model.canRetryLibrary {
                    Button("Retry loading tracks") { model.retryLibrary() }.disabled(model.busy)
                }
            }
            if model.tracks.isEmpty && model.trackPages.isEmpty && !model.busy {
                Text(model.isSearch ? "No matching tracks in this account's library." : "No tracks are available in this library.")
                    .foregroundStyle(.secondary)
            }
            Text("Music Assistant checks this account's sources and plays on the selected player. This connection does not download or share streaming-service audio.")
                .font(.footnote).foregroundStyle(.secondary)
        }
    }

    private func trackRow(_ track: MusicAssistantTrack) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text((track.position.map { "\($0). " } ?? "") + track.title).font(.headline).lineLimit(2)
            if !track.artist.isEmpty { Text(track.artist).font(.subheadline).foregroundStyle(.secondary).lineLimit(1) }
            HStack {
                Button("Play") { model.play(track, mode: "play") }
                Button("Add to queue") { model.play(track, mode: "add") }
            }
            #if !os(tvOS)
            .buttonStyle(.borderless)
            #endif
            .disabled(!model.canPlay || !track.available)
            if !track.available { Text("Unavailable in Music Assistant").font(.caption).foregroundStyle(.secondary) }
        }.padding(.vertical, 4).frame(height: trackRowHeight)
    }

    private var queue: some View {
        Section("Queue") {
            if let queue = model.queue, queue.id != nil {
                HStack(spacing: 20) {
                    if model.info?.capabilities.previous == true {
                        Button { model.control("previous") } label: { Image(systemName: "backward.end.fill") }
                            .accessibilityLabel("Previous track")
                    }
                    if queue.state == "playing", model.info?.capabilities.pause == true {
                        Button { model.control("pause") } label: { Image(systemName: "pause.fill") }.accessibilityLabel("Pause")
                    } else if model.info?.capabilities.resume == true {
                        Button { model.control("play") } label: { Image(systemName: "play.fill") }.accessibilityLabel("Resume")
                    }
                    if model.info?.capabilities.next == true {
                        Button { model.control("next") } label: { Image(systemName: "forward.end.fill") }.accessibilityLabel("Next track")
                    }
                    if model.info?.capabilities.stop == true {
                        Button { model.control("stop") } label: { Image(systemName: "stop.fill") }.accessibilityLabel("Stop")
                    }
                }
                #if os(tvOS)
                .buttonStyle(.automatic)
                #else
                .buttonStyle(.borderless)
                #endif
                .disabled(model.busy)
                ForEach(queue.items) { item in
                    HStack {
                        if item.current { Image(systemName: "speaker.wave.2.fill").accessibilityLabel("Current track") }
                        VStack(alignment: .leading) {
                            Text(item.title)
                            if !item.artist.isEmpty { Text(item.artist).font(.caption).foregroundStyle(.secondary) }
                        }
                    }
                }
                if queue.truncated == true { Text("Showing the first 50 queued items.").font(.footnote).foregroundStyle(.secondary) }
            } else {
                Text(model.selectedPlayer == nil ? "Select a player to see its queue." : "This player has no active Music Assistant queue.")
                    .foregroundStyle(.secondary)
            }
            Button("Refresh queue") { model.refreshQueue() }.disabled(model.busy || model.selectedPlayer == nil)
        }
    }
}

private enum MusicAssistantVault {
    private static let service = BluefinKeychainServices.service("music-assistant")
    private static func query(owner: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service,
         kSecAttrAccount as String: owner, kSecAttrSynchronizable as String: false]
    }

    static func load(owner: String) throws -> MusicAssistantConnection? {
        var request = query(owner: owner)
        request[kSecReturnData as String] = true
        request[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(request as CFDictionary, &result)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = result as? Data else {
            throw BluefinError.message("Unlock this device to read its saved Music Assistant connection.")
        }
        let connection = try JSONDecoder().decode(MusicAssistantConnection.self, from: data)
        guard connection.owner == owner else { throw BluefinError.message("The saved Music Assistant connection belongs to another account.") }
        return connection
    }

    static func save(_ connection: MusicAssistantConnection) throws {
        let data = try JSONEncoder().encode(connection)
        let key = query(owner: connection.owner)
        let attributes = [kSecValueData as String: data,
                          kSecAttrAccessible as String: kSecAttrAccessibleWhenUnlockedThisDeviceOnly] as [String: Any]
        let status = SecItemUpdate(key as CFDictionary, attributes as CFDictionary)
        if status == errSecItemNotFound {
            var request = key
            for (key, value) in attributes { request[key] = value }
            guard SecItemAdd(request as CFDictionary, nil) == errSecSuccess else {
                throw BluefinError.message("Music Assistant could not be saved in this device's Keychain.")
            }
        } else if status != errSecSuccess {
            throw BluefinError.message("Keychain could not update this Music Assistant connection.")
        }
    }

    static func clear(owner: String) throws {
        let status = SecItemDelete(query(owner: owner) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw BluefinError.message("The saved Music Assistant connection could not be removed. Unlock and retry.")
        }
    }
}
