#if os(iOS) || (os(tvOS) && BLUEFIN_GPUI_TV)
import Foundation
import UIKit

/// An app presentation, never a session export. Only this object can turn
/// the short-lived handles sent to the renderer back into native selections.
@MainActor final class GPUILibrary {
    #if DEBUG && os(tvOS)
    // Observe the resolved opaque handle, before any request or progress write.
    var resumeCheck: ((MediaItem) -> Bool)?
    #endif

    // These are external handoffs only. Match the entire destination so a
    // title search cannot append credentials or a second query parameter.
    private static let sportsDestinations: Set<String> = [
        "https://www.nfl.com/ways-to-watch",
        "https://www.nfl.com/network/watch/how-to-watch",
        "https://www.foxsports.com/live",
        "https://www.paramountplus.com/shows/nfl-on-cbs/",
        "https://www.nbcsports.com/watch",
        "https://www.espn.com/watch/",
        "https://www.netflix.com/",
        "https://www.primevideo.com/",
        "https://www.peacocktv.com/sports",
        "https://www.paramountplus.com/live-tv/",
        "https://tv.apple.com/",
    ]
    private static let availabilityLinks = [
        #"\Ahttps://www\.espn\.com/[A-Za-z0-9._/-]+/(?:gameId|eventId|id)/[0-9]{1,20}(?:/[A-Za-z0-9._/-]*)?\z"#,
        #"\Ahttps://www\.espn\.com/golf/leaderboard\?tournamentId=[0-9]{1,20}\z"#,
        #"\Ahttps://www\.themoviedb\.org/(?:movie|tv)/[1-9][0-9]{0,11}/watch(?:\?locale=[A-Z]{2})?\z"#,
        #"\Ahttps://tv\.apple\.com/(?:[a-z]{2}/)?(?:movie|show)/umc\.cmc\.[a-z0-9]{22,25}\z"#,
        #"\Ahttps://itunes\.apple\.com/[a-z]{2}/movie/id[1-9][0-9]{0,15}\z"#,
        #"\Ahttps://(?:music|itunes)\.apple\.com/(?:[a-z]{2}/)?(?:song|artist)/(?:id)?[1-9][0-9]{0,15}\z"#,
        #"\Ahttps://(?:music|itunes)\.apple\.com/(?:[a-z]{2}/)?album/(?:id)?[1-9][0-9]{0,15}(?:\?i=[1-9][0-9]{0,15})?\z"#,
        #"\Ahttps://open\.spotify\.com/(?:track|artist|album)/[A-Za-z0-9]{22}\z"#,
        #"\Ahttps://(?:listen\.)?tidal\.com/(?:browse/)?(?:track|artist|album)/[1-9][0-9]{0,15}\z"#,
        #"\Ahttps://musicbrainz\.org/(?:artist|release|release-group|recording|work)/[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}\z"#,
        #"\Ahttps://(?:tv|music)\.apple\.com/(?:[a-z]{2}/)?search\?term=[A-Za-z0-9._*%+-]+\z"#,
        #"\Ahttps://(?:www\.justwatch\.com/[a-z]{2}|bandcamp\.com|search\.worldcat\.org)/search\?q=[A-Za-z0-9._*%+-]+\z"#,
        #"\Ahttps://play\.google\.com/store/search\?c=books&q=[A-Za-z0-9._*%+-]+\z"#,
        #"\Ahttps://www\.youtube\.com/results\?search_query=[A-Za-z0-9._*%+-]+\z"#,
        #"\Ahttps://open\.spotify\.com/search/[A-Za-z0-9._*%-]+\z"#
    ]

    static func publisherAllowed(_ url: URL) -> Bool {
        guard url.absoluteString.utf8.count <= 2048, url.scheme == "https", url.user == nil,
              url.password == nil, url.port == nil, url.fragment == nil,
              !url.path.contains(".."), !url.path.contains("\\") else { return false }
        if sportsDestinations.contains(url.absoluteString) || url.absoluteString == SportsPrimeLinks.channel
            || SportsPrimeLinks.detailURL(url.absoluteString) != nil { return true }
        if availabilityLinks.contains(where: { url.absoluteString.range(of: $0, options: .regularExpression) != nil }) {
            return true
        }
        guard url.query == nil else { return false }
        if url.absoluteString.range(of: #"^https://(?:books\.apple\.com/[a-z]{2}/(?:audio)?book|podcasts\.apple\.com/[a-z]{2}/podcast)/id[1-9][0-9]{0,15}\z"#, options:.regularExpression) != nil { return true }
        guard let host = url.host, ProviderDestination.validated(name:host, rawURL:url.absoluteString) != nil else { return false }
        let paths: [String: [String]] = [
            "www.netflix.com":["/title/","/watch/"], "www.disneyplus.com":["/browse/","/movies/","/series/"],
            "www.hulu.com":["/movie/","/series/","/watch/"], "play.max.com":["/movie/","/show/"],
            "www.paramountplus.com":["/movies/","/shows/"], "www.peacocktv.com":["/watch/"],
            "tv.youtube.com":["/browse/","/watch/"]
        ]
        if host == "tv.apple.com" {
            return url.path.range(of: #"^/[a-z]{2}/(movie|show)/[^/]+/umc\.[A-Za-z0-9.]+$"#, options:.regularExpression) != nil
        }
        return paths[host]?.contains(where: { url.path.hasPrefix($0) && url.path.count > $0.count }) == true
    }
    private weak var store: LibraryStore?
    private let generation: UUID
    #if DEBUG
    var projectedItemCount: Int { issued.count }
    #endif
    private var ids: [String: UUID] = [:]
    private var issued: [UUID: MediaItem] = [:]
    private var programs: [UUID: LiveProgram] = [:]
    private var programKeys: [String: UUID] = [:]
    private var programSignalStates: [UUID: String] = [:]
    private var scheduled = Set<UUID>()
    private var scheduling = Set<UUID>()
    private struct ProgressReport: Codable, Sendable {
        let stage: String
        let percent: Double?
        let bytesPerSecond, secondsRemaining, bytesTotal, bytesRemaining: UInt64?
        let estimatedCompletionTime: String?
        let queueAhead, sources, activeDownloads, queuedDownloads, episodesReady, episodesTotal: UInt32?
    }
    private var tickets: [UUID:String] = [:]
    private var forms: [UUID:ServerActionForm] = [:]
    private var discoveryGeneration = UUID()
    private var discoveryQuery = ""
    private var discoveryScope = "all"
    private var nextDiscoveryPage: Int?
    private var active = true
    private var inFlight = 0
    private var playRequest: Task<Void, Never>?
    private var loadingHome = false

    init(_ store: LibraryStore) {
        self.store = store
        generation = store.accountContext
    }

    func close() {
        active = false
        playRequest?.cancel()
        ids.removeAll()
        issued.removeAll()
        programs.removeAll()
        programKeys.removeAll()
        programSignalStates.removeAll()
        scheduled.removeAll()
        scheduling.removeAll()
        tickets.removeAll()
        forms.removeAll()
    }

    var current: Bool {
        active && generation == store?.accountContext && store?.signingOut == false
    }

    private func key(_ item: MediaItem, occurrence: String? = nil) -> String {
        if item.playsVideoOnSelection, item.Type != "TvChannel" {
            VideoDeviceCapabilities.prepareDecoders()
        }
        let identity = occurrence.map { item.Id + "\u{0}playlist:" + $0 } ?? item.Id
        let id = ids[identity] ?? UUID()
        ids[identity] = id
        issued[id] = item
        return id.uuidString.lowercased()
    }

    private func item(_ input: [String: Any]) throws -> MediaItem {
        guard let raw = input["key"] as? String, let id = UUID(uuidString: raw),
              let item = issued[id] else { throw CancellationError() }
        return item
    }

    // Only this presentation can resolve these opaque keys. Never enqueue a
    // partial selection if the account changes or a track is no longer issued.
    static func shuffleQueue(_ input: [String: Any], issued: [UUID: MediaItem]) throws -> [MediaItem]? {
        guard let selection = input["shuffle"] else { return nil }
        guard let keys = selection as? [String], (1...160).contains(keys.count),
              let first = input["key"] as? String, keys.first == first else { throw CancellationError() }
        var seen = Set<UUID>()
        return try keys.map { key in
            guard let id = UUID(uuidString: key), seen.insert(id).inserted,
                  let track = issued[id], track.Type == "Audio", !track.isContainer else {
                throw CancellationError()
            }
            return track
        }
    }

    private func page(_ input: [String: Any], _ store: LibraryStore) async throws -> Data {
        guard store.signedIn else { return Data(#"{"connected":false,"items":[]}"#.utf8) }
        guard let shelf = input["shelf"] as? String,
              let start = input["start"] as? Int, (0...100_000).contains(start),
              let query = input["query"] as? String, query.utf8.count <= 1024 else { throw CancellationError() }
        let parent = input["parent"] as? String
        var items: [[String: String]] = []
        var seen = Set<String>()
        var next: Int?
        var preserveAudioOccurrences = false
        func add(_ rows: [MediaItem], label: String?) {
            for (offset, row) in rows.enumerated() where items.count < 160 {
                let occurrence = preserveAudioOccurrences && row.Type == "Audio"
                    ? (parent ?? "") + "/" + (row.PlaylistItemId ?? String(start + offset)) : nil
                guard occurrence != nil || seen.insert(row.Id).inserted else { continue }
                guard row.isContainer || row.playsVideoOnSelection || row.Type == "Audio" || row.Type == "TvChannel" else { continue }
                let section = label ?? row.Genres?.first ?? (row.Type == "MusicAlbum" ? "Albums" :
                    row.Type == "MusicArtist" ? "Artists" : shelf)
                let subtitle = ["Movie","Series"].contains(row.Type ?? "") ? row.Genres?.prefix(2).joined(separator: " · ") ?? "" : row.displaySubtitle
                items.append(["key":key(row, occurrence: occurrence), "title":String(row.displayTitle.prefix(300)),
                              "kind":row.Type ?? "", "section":String(section.prefix(80)),
                              "progress":String(Int(row.progress * 1000)),
                              "subtitle":String(subtitle.prefix(240)), "summary":String((row.Overview ?? "").prefix(1500))])
                let i = items.count - 1
                if row.Type == "Audio" {
                    let metadata = MusicAudioProjection(account: store.session.map(OfflineLibrary.identity) ?? "preview",
                        itemID: MediaItem.identityKey(row.Id), favorite: row.UserData?.IsFavorite == true,
                        lastPlayed: row.UserData?.LastPlayedDate, providerIDs: row.ProviderIds ?? [:])
                    items[i].merge(metadata.fields) { _, value in value }
                    items[i]["download"] = "audio"
                    items[i]["album"] = String((row.Album ?? "").prefix(200))
                    items[i]["genres"] = String((row.Genres ?? []).prefix(10).joined(separator:"|").prefix(300))
                }
                if let year = row.ProductionYear { items[i]["year"] = String(year) }
                if let ref = CatalogOfferReference(item:row) {
                    items[i]["provider"] = ref.source
                    items[i]["providerId"] = ref.id
                    items[i]["providerKind"] = ref.kind
                }
            }
        }
        func addBroadcasts(_ term: String) async throws {
            var fields: [String:Any] = ["minEndDate":Date().ISO8601Format(), "limit":200, "isSports":true]
            let gameWindow = shelf == "Sports" && input["sportsAt"] != nil
            if gameWindow {
                guard let seconds = input["sportsAt"] as? Int else { throw CancellationError() }
                // A local station may put the team names only in its episode title.
                // GPUI checks the matchup and kickoff before offering any action.
                fields.removeValue(forKey: "isSports")
                fields["sportsWindow"] = true
                guard (0...4_102_444_800).contains(seconds) else { throw CancellationError() }
                let kickoff = Date(timeIntervalSince1970: Double(seconds))
                fields["minStartDate"] = kickoff.addingTimeInterval(-3600).ISO8601Format()
                fields["maxStartDate"] = kickoff.addingTimeInterval(1).ISO8601Format()
                fields["minEndDate"] = max(Date(), kickoff).ISO8601Format()
            }
            if !term.isEmpty { fields["searchTerm"] = String(term.prefix(64)) }
            let first = gameWindow ? start : 0
            for offset in [first, first + 200] {
                fields["startIndex"] = offset
                let page: Listings = try await store.authenticated("livePrograms", fields:fields)
                guard current, !Task.isCancelled else { throw CancellationError() }
                for row in page.Items where items.count < (shelf == "Sports" ? 400 : 160) {
                    guard gameWindow || row.IsSports == true, let channel = row.ChannelId, !channel.isEmpty,
                          let from = row.StartDate, let until = row.EndDate,
                          let start = row.start, let end = row.end, start < end, end > Date(),
                          seen.insert(row.Id).inserted else { continue }
                    let episode = row.EpisodeTitle?.trimmingCharacters(in:.whitespacesAndNewlines) ?? ""
                    let title = episode.isEmpty || row.title.contains(episode) ? row.title : row.title + " · " + episode
                    let handle = programKey(row)
                    items.append(["key":handle,"title":String(title.prefix(512)),"kind":"Program",
                                  "summary":String((row.Overview ?? "").prefix(512)),
                                  "scheduled":UUID(uuidString:handle).map { scheduled.contains($0) } == true ? "true" : "false",
                                  "section":"Sports broadcasts","subtitle":row.ChannelName ?? "Live TV",
                                  "start":from,"end":until,"canRecord":page.canRecord == true ? "true" : "false",
                                  "signalState":UUID(uuidString:handle).flatMap { programSignalStates[$0] } ?? "",
                                  "verifiedUntil":String(row.BluefinVerifiedUntil ?? 0)])
                }
                let end = offset + page.Items.count
                if page.Items.count < 200 || end >= (page.TotalRecordCount ?? Int.max) { break }
                if gameWindow && offset > first && end < 3200 { next = end }
            }
        }
        if ["Live TV","Explore live"].contains(shelf) && parent == nil {
            var fields: [String:Any] = ["startIndex":start, "limit":48]
            if !query.isEmpty { fields["searchTerm"] = String(query.prefix(64)) }
            let channels: ItemPage = try await store.authenticated("liveChannels",fields:fields)
            guard current else { throw CancellationError() }
            add(channels.Items,label:"Your channels")
            let end = start + channels.Items.count
            if end > start && end < (channels.TotalRecordCount ?? (channels.Items.count == 48 ? end + 1 : end)) { next = end }
            for index in items.indices {
                if let id = UUID(uuidString:items[index]["key"] ?? ""), issued[id]?.UserData?.IsFavorite == true {
                    items[index]["favorite"] = "true"
                }
            }
        } else if shelf == "Sports" && parent == nil {
            do {
                try await addBroadcasts("")
            } catch {
                guard current, !Task.isCancelled else { throw CancellationError() }
                guard start == 0 else { throw error }
                // Older libraries may only expose the sports home feed.
                let feed: SportsFeed = try await store.authenticated("sportsHome")
                guard current else { throw CancellationError() }
                for sport in (feed.games + feed.local_broadcasts).prefix(400) where sport.canOpenChannel {
                    guard let channel = sport.channel_id, seen.insert(sport.item_id).inserted,
                          let start = sport.native_start ?? sport.start, let end = sport.native_end ?? sport.end,
                          let a = LiveProgram.date(start), let b = LiveProgram.date(end), b > Date(), a < b else { continue }
                    let program = LiveProgram(Id:sport.item_id,Name:sport.displayTitle,ChannelId:channel,
                                              StartDate:start,EndDate:end,IsSports:true)
                    let key = programKey(program)
                    if let handle = UUID(uuidString: key) {
                        programSignalStates[handle] = sport.channelSignalState
                    }
                    items.append(["key":key, "title":sport.displayTitle, "kind":"Program",
                                  "signalState":sport.channelSignalState ?? "",
                                  "verifiedUntil":String(sport.playback_verified == true ? (sport.verified_until ?? 0) : 0),
                                  "section":"Sports broadcasts","subtitle":sport.channel_name ?? "Live TV",
                                  "start":start,"end":end])
                }
            }
        } else if shelf == "Home" && parent == nil {
            // The five Home requests finish independently. Show the first
            // useful shelf immediately, then service one completion request.
            if input["settled"] as? Bool == true {
                for _ in 0..<300 {
                    guard current else { throw CancellationError() }
                    if !store.loading { break }
                    try await Task.sleep(nanoseconds: 100_000_000)
                }
            } else if !store.preview && store.home.featured == nil {
                if !store.loading && !loadingHome {
                    loadingHome = true
                    await store.refresh()
                    loadingHome = false
                } else {
                    for _ in 0..<120 {
                        guard current else { throw CancellationError() }
                        if store.home.featured != nil || !store.loading { break }
                        try await Task.sleep(nanoseconds: 50_000_000)
                    }
                }
            }
            guard current else { throw CancellationError() }
            let home = store.home
            add(home.resume, label:"Continue Watching")
            add(home.nextUp, label:"Up Next")
            for row in home.recommendations.prefix(5) { add(Array(row.items.prefix(12)), label:row.title) }
            for (type, label) in [("Movie","Recently added movies"),("Series","New TV shows"),
                                  ("Episode","New episodes"),("MusicAlbum","Recently added albums")] {
                add(home.latest.filter { $0.Type == type }, label:label)
            }
        } else {
            var folder: MediaItem?
            var kinds: String?
            if let parent {
                let value = try item(["key":parent])
                guard value.isContainer else { throw CancellationError() }
                folder = value
                preserveAudioOccurrences = shelf == "Music" && value.Type == "Playlist"
                switch value.Type {
                case "Series": kinds = "Season"
                case "Season": kinds = "Episode"
                case "MusicArtist": kinds = "MusicAlbum"
                case "MusicAlbum", "Playlist": kinds = "Audio"
                default: break
                }
            } else {
                switch shelf {
                case "Movies": kinds = "Movie"
                case "TV Shows": kinds = "Series"
                case "Music": kinds = "MusicAlbum"
                case "Collections": kinds = "BoxSet"
                case "Search" where !query.isEmpty:
                    kinds = "BoxSet,Series,Movie,MusicArtist,MusicAlbum,Audio,Episode,MusicVideo"
                default: throw CancellationError()
                }
            }
            var term = folder == nil ? query : ""
            var filters = UnifiedSearchFilters()
            if shelf == "Search", folder == nil, let split = term.firstIndex(of: ":"),
               ["year","genre","studio"].contains(String(term[..<split])) {
                let value = String(term[term.index(after:split)...])
                guard !value.isEmpty, value.utf8.count <= 96, !value.contains("|"), !value.contains(",") else { throw CancellationError() }
                switch term[..<split] {
                case "year":
                    guard value.count == 4, let year = Int(value), (1000...9999).contains(year) else { throw CancellationError() }
                    filters.year = year
                case "genre": filters.genre = value
                default:
                    let facets: UnifiedSearchFacets = try await store.authenticated("searchFilters")
                    guard current else { throw CancellationError() }
                    let exact = facets.studios.first { $0.name.localizedCaseInsensitiveCompare(value) == .orderedSame }
                    let matches = facets.studios.filter { $0.name.localizedCaseInsensitiveContains(value) }
                    guard let studio = exact ?? (matches.count == 1 ? matches.first : nil) else {
                        return Data(#"{"connected":true,"items":[]}"#.utf8)
                    }
                    filters.studioID = studio.id
                }
                term = ""
            }
            let page: ItemPage
            if shelf == "Music" {
                var lane = "Albums"
                if folder == nil, term.hasPrefix("music:"), let split = term.firstIndex(of: "|") {
                    lane = String(term[term.index(term.startIndex, offsetBy: 6)..<split])
                    term = String(term[term.index(after: split)...])
                }
                let type = folder == nil ? (["Albums":"MusicAlbum", "Artists":"MusicArtist", "Playlists":"Playlist"][lane] ?? "Audio") : (folder?.Type == "MusicArtist" ? "MusicAlbum" : "Audio")
                page = try await store.musicItems(type:type, parent:folder, start:start, query:term,
                    sort:lane == "Recently played" ? "DatePlayed,SortName" : "SortName",
                    descending:lane == "Recently played", favorites:lane == "Favorites", limit:60)
            } else {
                page = try await store.items(parent:folder, query:term, start:start,
                                             includeItemTypes:kinds, limit:64, filters:filters, includeProviderIDs:shelf == "Search")
            }
            guard current else { throw CancellationError() }
            let end = start + page.Items.count
            if end > start && end < (page.TotalRecordCount ?? (page.Items.count == (shelf == "Music" ? 60 : 64) ? end + 1 : end)) { next = end }
            if shelf == "Search" && folder == nil {
                if start == 0, !term.isEmpty, let channels: ItemPage = try? await store.authenticated("liveChannels",
                    fields:["searchTerm":String(query.prefix(64)), "startIndex":0, "limit":32]) {
                    guard current else { throw CancellationError() }
                    add(channels.Items, label:"Your channels")
                }
                let parents = Set(page.Items.filter { $0.isContainer }.map { MediaItem.identityKey($0.Id) })
                let rows = page.Items.filter { item in
                    let parent = item.Type == "Episode" ? item.SeriesId : (item.Type == "Audio" ? item.AlbumId : nil)
                    return parent.map { !parents.contains(MediaItem.identityKey($0)) } ?? true
                }
                for kind in ["BoxSet","Series","MusicArtist","MusicAlbum","Movie","MusicVideo","Episode","Audio"] {
                    add(rows.filter { $0.Type == kind }, label:"In your library")
                }
                if start == 0, !term.isEmpty {
                    try? await addBroadcasts(term)
                    guard current, !Task.isCancelled else { throw CancellationError() }
                }
            } else {
                add(page.Items, label:folder?.displayTitle)
            }
        }
        #if DEBUG
        // Confirm a signed update restored live library content. Do not log
        // names, identifiers, credentials, titles or playback information.
        if shelf == "Home", parent == nil, !store.preview, store.session?.meshSessionId != nil,
           ProcessInfo.processInfo.arguments.contains("--bluefin-library-check") {
            let ready = !items.isEmpty && !store.libraries.isEmpty
            let result = "Bluefin library check: signed in, content ready=\(ready), refreshing=\(store.loading)\n"
            try? FileHandle.standardOutput.write(contentsOf: Data(result.utf8))
        }
        #endif
        var output: [String:Any] = ["connected":true,"items":items]
        if shelf == "Home", parent == nil, store.loading, input["settled"] as? Bool != true {
            output["refreshing"] = true
        }
        if let next { output["next"] = next }
        return try JSONSerialization.data(withJSONObject: output)
    }

    // The native library retains the real request tickets. A renderer handle
    // is valid only for one result set, account and choice list.
    private func discover(_ input: [String:Any], _ store: LibraryStore) async throws -> Data {
        guard let query = input["query"] as? String, (2...160).contains(query.count),
              !query.unicodeScalars.contains(where:CharacterSet.controlCharacters.contains),
              store.session != nil else { throw CancellationError() }
        let number = input["page"] as? Int ?? 1
        let scope = input["scope"] as? String ?? "all"
        guard ["all","movies","tvShows","music"].contains(scope), (1...100).contains(number) else { throw CancellationError() }
        if number == 1 {
            discoveryScope = scope
            discoveryQuery = query
            tickets.removeAll()
            forms.removeAll()
        } else if discoveryQuery != query || scope != discoveryScope || nextDiscoveryPage != number {
            throw CancellationError()
        }
        nextDiscoveryPage = nil
        let generation = UUID()
        discoveryGeneration = generation
        let empty = Data(#"{"page":1,"totalPages":1,"results":[]}"#.utf8)
        guard let caps: BluefinCapabilities = try? await store.authenticated("bluefinCapabilities"),
              current, generation == discoveryGeneration, caps.protocolVersion == 1,
              caps.discovery?.search == true else { return empty }
        let page: ServerDiscoveryPage = try await store.authenticated("serverDiscoverySearch",fields:["query":query,"page":number,"scope":scope])
        guard current, generation == discoveryGeneration, page.page == number else { throw CancellationError() }
        nextDiscoveryPage = number < min(100, page.totalPages) ? number + 1 : nil
        var results: [[String:Any]] = []
        for item in page.results.prefix(100) {
            var actions: [[String:String]] = []
            if caps.discovery?.requests == true, ["movie","series"].contains(item.kind), item.availability != "requested", item.availability != "available",
               let action = item.actions.first, UUID(uuidString:action.id) != nil {
                let handle = UUID()
                tickets[handle] = action.id
                actions.append(["id":handle.uuidString.lowercased(),"label":"Request"])
            }
            results.append(["id":item.id, "title":item.title, "overview":item.overview,
                            "kind":item.kind,"availability":item.availability,"actions":actions])
            if let id = item.tmdbId { results[results.count-1]["tmdbId"] = id }
            if let year = item.year { results[results.count-1]["year"] = year }
        }
        return try JSONSerialization.data(withJSONObject:["results":results,"page":number,"totalPages":page.totalPages])
    }

    private func requestAction(_ input: [String:Any], _ store: LibraryStore, submit: Bool) async throws -> Data {
        guard let raw = input["key"] as? String, let key = UUID(uuidString:raw),
              let ticket = tickets[key] else { throw CancellationError() }
        if !submit {
            let form: ServerActionForm = try await store.authenticated("serverDiscoveryAction",fields:["actionId":ticket])
            guard current, tickets[key] == ticket, form.id == ticket, form.choices.count <= 256 else { throw CancellationError() }
            forms[key] = form
            return try JSONSerialization.data(withJSONObject:["id":raw,"title":form.title,"notice":form.notice,
                "requiresSelection":form.requiresSelection,"choices":form.choices.map { ["id":$0.id,"label":$0.label] }])
        }
        guard input["confirmed"] as? Bool == true, let form = forms[key],
              let selections = input["selections"] as? [String], selections.count <= 256,
              !form.requiresSelection || !selections.isEmpty, Set(selections).count == selections.count,
              Set(selections).isSubset(of:Set(form.choices.map(\.id))) else { throw CancellationError() }
        // Consume before crossing an await. A failed reply may still have
        // submitted the request, so a retry must retrieve fresh availability.
        tickets.removeValue(forKey:key)
        forms.removeValue(forKey:key)
        let receipt: ServerActionReceipt = try await store.authenticated("submitServerAction",
            fields:["actionId":ticket,"selections":selections,"authorizedUseConfirmed":true])
        return try JSONSerialization.data(withJSONObject:["status":receipt.status,"message":receipt.message])
    }

    private func programKey(_ program: LiveProgram) -> String {
        let identity = MediaItem.identityKey(program.Id) + "/" + MediaItem.identityKey(program.ChannelId ?? "")
        let handle = programKeys[identity] ?? UUID()
        programKeys[identity] = handle
        programs[handle] = program
        programSignalStates[handle] = [program.title, program.ChannelName ?? ""]
            .contains(where: SportsOption.isSignalPlaceholder) ? "pending" : nil
        if program.TimerId?.isEmpty == false { scheduled.insert(handle) }
        return handle.uuidString.lowercased()
    }

    private struct Listings: Decodable, Sendable { let Items: [LiveProgram]; let TotalRecordCount: Int?; let canRecord: Bool? }
    private struct TimerReply: Decodable, Sendable { let scheduled: Bool }

    private func schedule(_ input: [String:Any], _ store: LibraryStore) async throws -> Data {
        guard let raw = input["channels"] as? [String], (1...48).contains(raw.count),
              let seconds = input["start"] as? Int, (0...4_102_444_800).contains(seconds) else { throw CancellationError() }
        // Retire listings outside the new guide window. A stale handle
        // must never turn into permission to play or record a different airing.
        if programs.count > 3200 {
            let lower = Date(timeIntervalSince1970:Double(seconds - 1800))
            let upper = lower.addingTimeInterval(4 * 3600)
            programs = programs.filter { handle, listing in
                scheduling.contains(handle) || (listing.end ?? .distantPast) > lower &&
                    (listing.start ?? .distantFuture) < upper
            }
            programKeys = programKeys.filter { programs[$0.value] != nil }
            programSignalStates = programSignalStates.filter { programs[$0.key] != nil }
            scheduled = scheduled.intersection(programs.keys)
        }
        let channels = try raw.map { try item(["key":$0]) }
        guard channels.allSatisfy({ $0.Type == "TvChannel" }) else { throw CancellationError() }
        let start = Date(timeIntervalSince1970:Double(seconds))
        let end = start.addingTimeInterval(3 * 3600)
        var offset = 0
        var seen = Set<String>()
        var rows: [String:[LiveProgram]] = [:]
        while offset < 1600 {
            let reply: Listings = try await store.authenticated("livePrograms", fields:[
                "channelIds":channels.map(\.Id),"startIndex":offset,"limit":200,
                "minEndDate":start.ISO8601Format(),"maxStartDate":end.ISO8601Format()])
            guard current else { throw CancellationError() }
            let before = seen.count
            for listing in reply.Items {
                guard let channel = listing.ChannelId, seen.insert(listing.Id).inserted else { continue }
                rows[MediaItem.identityKey(channel),default:[]].append(listing)
            }
            offset += reply.Items.count
            if before == seen.count || offset >= (reply.TotalRecordCount ?? Int.max) { break }
        }
        var results: [[String:Any]] = []
        for (handle,channel) in zip(raw,channels) {
            for var listing in LiveProgram.schedule(for:channel,listings:rows[MediaItem.identityKey(channel.Id)] ?? []) {
                guard let a = listing.start, let b = listing.end, a < b, a < end, b > start else { continue }
                listing.ChannelId = channel.Id
                let id = programKey(listing)
                results.append(["channel":handle,"key":id,"title":String(listing.title.prefix(240)),
                                "summary":String((listing.Overview ?? "").prefix(500)), "start":a.ISO8601Format(),
                                "end":b.ISO8601Format(),"scheduled":scheduled.contains(UUID(uuidString:id)!),
                                "signalState":UUID(uuidString:id).flatMap { programSignalStates[$0] } ?? ""])
            }
        }
        return try JSONSerialization.data(withJSONObject:["programs":results])
    }

    /// Explicitly enumerate public operations. No free-form bridge commands,
    /// arbitrary request URLs or account fields cross the WebKit boundary.
    private func publicRead(_ input: [String:Any]) async throws -> Data {
        guard var fields = input["input"] as? [String:Any],
              let op = fields.removeValue(forKey:"operation") as? String,
              Set(fields.keys).isDisjoint(with:["session","deviceId","userId","server","token","meshSession","requestId","allowLocalHttp"]) else {
            throw CancellationError()
        }
        let value: MeshJSON
        switch op {
        case "freeLibraryCover":
            return try await GPUIPublisherCover.read(fields)
        case "publicSportsDirectory","publicSportsCompetitionInfo","publicSportsCompetition",
             "publicSportsEventContests","publicSportsContest","publicSportsEvent","publicSportsScoreboard":
            value = try await RustBridge.call(op, fields:fields)
        case "publicLiveGuide","publicLiveDirectoryBrowse","publicLiveDirectoryPlan","freeLibraryBrowse","freeLibraryPlan","freeLibraryResource":
            value = try await FreeLibraryAPI.request(op,fields:fields)
        default: throw CancellationError()
        }
        return try JSONEncoder().encode(value)
    }

    func respond(_ data: Data) async throws -> (data: Data, image: Bool) {
        // Give explicit Play its own slot even if every read slot is serving
        // covers or pages. Only one such request may own a preparation.
        guard current, let store, (1...16384).contains(data.count),
              let input = try JSONSerialization.jsonObject(with:data) as? [String:Any],
              let operation = input["op"] as? String,
              operation == "play" ? playRequest == nil : inFlight < 16 else { throw CancellationError() }
        inFlight += 1
        defer { inFlight -= 1 }
        let response: Data
        switch operation {
        case "jacket":
            guard input.count == 2, let fields = input["input"] as? [String:Any] else { throw CancellationError() }
            response = try await GPUIPublisherCover.read(fields, jacket:true)
        case "musicAssistant":
            guard input.count == 1, store.session != nil, !store.preview else { throw CancellationError() }
            #if os(iOS)
            NotificationCenter.default.post(name: Notification.Name("BluefinOpenMusicAssistant"), object: store)
            #elseif os(tvOS) && BLUEFIN_GPUI_TV
            guard GPUITelevision.shared.present(fullScreen: true, {
                BluefinNavigation { MusicAssistantHostView() }
            }) else { throw CancellationError() }
            #else
            throw CancellationError()
            #endif
            response = try JSONSerialization.data(withJSONObject: ["opened":true])
        case "musicServices":
            guard input.count == 1 else { throw CancellationError() }
            #if os(iOS)
            NotificationCenter.default.post(name: Notification.Name("BluefinOpenMusicLibrary"), object: store)
            #elseif os(tvOS) && BLUEFIN_GPUI_TV
            guard GPUITelevision.shared.present(fullScreen: true, {
                BluefinNavigation { MusicHubView(startInLibrary: true, startInServices: true) }
            }) else { throw CancellationError() }
            #endif
            response = try JSONSerialization.data(withJSONObject: ["opened":true])
        case "page": response = try await page(input,store)
        case "discoveryAccess":
            let caps: BluefinCapabilities = try await store.authenticated("bluefinCapabilities")
            guard current, caps.protocolVersion == 1 else { throw CancellationError() }
            let search = caps.discovery?.search == true
            response = try JSONSerialization.data(withJSONObject:["search":search,
                "requests":search && caps.discovery?.requests == true])
        case "catalogMatch":
            guard store.signedIn, let kind = input["kind"] as? String, let id = input["id"] as? String,
                  let source = input["source"] as? String, id.count <= 64,
                  let ref = CatalogOfferReference(identity: .init(kind:kind,ids:[.init(source:source,id:id)])) else {
                throw CancellationError()
            }
            let matches = try await store.catalogMatches(identity:ref.identity, limit:12)
            guard current, let row = matches.Items.first(where: { CatalogOfferReference(item:$0) == ref }) else {
                throw CancellationError()
            }
            response = try JSONSerialization.data(withJSONObject:["key":key(row),"title":String(row.displayTitle.prefix(300)),
                "kind":row.Type ?? "", "provider":ref.source,"providerId":ref.id,"providerKind":ref.kind,
                "section":"In your library","progress":String(Int(row.progress * 1000))])
        case "catalogSearch", "catalogDetail", "catalogOffers":
            guard store.signedIn else { throw CancellationError() }
            let method: String
            let keys: Set<String>
            switch operation {
            case "catalogSearch":
                method = "publicHostedCatalogSearch"
                keys = ["kind","query","page"]
            case "catalogDetail":
                method = "publicHostedCatalogDetail"
                keys = ["identity"]
            default:
                method = "publicHostedCatalogOffers"
                keys = ["kind","id","country","source"]
            }
            let value: MeshJSON = try await store.authenticated(method, fields:input.filter { keys.contains($0.key) })
            guard current else { throw CancellationError() }
            response = try JSONEncoder().encode(value)
        case "discover": response = try await discover(input,store)
        case "requestProgress":
            guard let kind = input["kind"] as? String, ["movie", "tv"].contains(kind),
                  let id = input["tmdbId"] as? Int, (1...Int(Int32.max)).contains(id) else { throw CancellationError() }
            let progress: ProgressReport = try await store.authenticated("serverDiscoveryProgress",
                fields: ["kind": kind, "tmdbId": id])
            guard current else { throw CancellationError() }
            response = try JSONEncoder().encode(progress)
        case "requestForm", "sendRequest":
            response = try await requestAction(input,store,submit:operation == "sendRequest")
        case "public": response = try await publicRead(input)
        case "youtubeSearch": response = try await GPUIYouTube.search(input, store: store)
        case "guide": response = try await schedule(input,store)
        case "favorite":
            var media = try item(input)
            guard ["TvChannel", "Audio"].contains(media.Type ?? ""), !media.isContainer, let value = input["value"] as? Bool else { throw CancellationError() }
            try await store.setFavorite(media,value:value)
            guard current else { throw CancellationError() }
            if media.UserData == nil { media.UserData = UserData() }
            media.UserData?.IsFavorite = value
            for (handle, previous) in issued where MediaItem.matchesID(previous.Id, media.Id) {
                var updated = previous
                if updated.UserData == nil { updated.UserData = UserData() }
                updated.UserData?.IsFavorite = value
                issued[handle] = updated
            }
            response = try JSONSerialization.data(withJSONObject:["favorite":value])
        #if os(tvOS) && BLUEFIN_GPUI_TV
        case "recordings":
            guard input.count == 1, store.signedIn,
                  GPUITelevision.shared.present(fullScreen: true, { DVRRecordingsView(fromGPUI: true) }) else {
                throw CancellationError()
            }
            response = try JSONSerialization.data(withJSONObject: ["opened":true])
        #endif
        case "record":
            guard let raw = input["key"] as? String, let id = UUID(uuidString:raw),
                  let program = programs[id], let channel = program.ChannelId,
                  let start = program.start, start > Date(), !scheduled.contains(id),
                  scheduling.insert(id).inserted else { throw CancellationError() }
            defer { scheduling.remove(id) }
            let reply: TimerReply = try await store.authenticated("recordProgram",fields:["programId":program.Id,"channelId":channel])
            guard reply.scheduled, current else { throw CancellationError() }
            scheduled.insert(id)
            response = Data(#"{"scheduled":true}"#.utf8)
        case "art":
            let media: MediaItem
            if let raw = input["key"] as? String, let id = UUID(uuidString:raw), let p = programs[id], let channel = p.ChannelId {
                media = p.artwork ?? MediaItem(Id:channel,Name:p.title,Type:"TvChannel")
            } else { media = try item(input) }
            let wide = input["variant"] as? String == "wide" && ["Movie","Series"].contains(media.Type ?? "")
            let hero = input["variant"] as? String == "backdrop" && ["Movie", "Video", "Series", "Episode", "Season"].contains(media.Type ?? "")
            let logo = input["variant"] as? String == "logo"
            let landscape = hero || wide || ["Episode", "Video", "Season", "BoxSet", "Trailer"].contains(media.Type ?? "")
            guard let session = store.session,
                  let bytes = await Artwork.rendererData(for: media, session: session, backdrop: landscape,
                    thumbnailWidth: logo ? 800 : (hero ? 1920 : 512), titleLogo: logo) else { throw CancellationError() }
            response = bytes
        case "download":
            let media = try item(input)
            guard media.Type == "Audio", let session = store.session, let local = input["local"] as? Bool,
                  input.count == 3 else { throw CancellationError() }
            await store.offline.refresh(session)
            guard current else { throw CancellationError() }
            let record = store.offline.records.first { $0.itemId == media.Id }
            if record == nil || record?.state == "linked" && local {
                await store.offline.download(media, session: session, local: local)
            }
            guard current else { throw CancellationError() }
            #if os(tvOS) && BLUEFIN_GPUI_TV
            guard GPUITelevision.shared.present({ DownloadsView(offline: store.offline) }) else { throw CancellationError() }
            #endif
            response = try JSONSerialization.data(withJSONObject: ["started": store.offline.failure == nil])
        case "play":
            if let raw = input["key"] as? String, let id = UUID(uuidString: raw),
               programSignalStates[id] != nil { throw CancellationError() }
            let media: MediaItem
            if input["tuneChannel"] as? Bool == true {
                guard input.count == 3, let raw = input["key"] as? String, let id = UUID(uuidString:raw),
                      let p = programs[id], let channel = p.ChannelId, !channel.isEmpty,
                      !MediaItem.matchesID(channel, p.Id), let a = p.start, let b = p.end,
                      Date() < a, a < b else { throw CancellationError() }
                media = MediaItem(Id:channel,Name:p.ChannelName ?? "Live TV",Type:"TvChannel")
            } else if let raw = input["key"] as? String, let id = UUID(uuidString:raw), let p = programs[id],
               let channel = p.ChannelId, let a = p.start, let b = p.end, a <= Date(), Date() < b {
                media = MediaItem(Id:channel,Name:p.title,Type:"TvChannel")
            } else { media = try item(input) }
            if media.Type == "TvChannel", [media.title, media.CurrentProgram?.title ?? ""]
                .contains(where: SportsOption.isSignalPlaceholder) { throw CancellationError() }
            guard store.signedIn, !media.isContainer, media.playsVideoOnSelection || media.Type == "Audio",
                  !store.startingPlayback else { throw CancellationError() }
            let queue = try Self.shuffleQueue(input, issued: issued)
            #if DEBUG && os(tvOS)
            if let resumeCheck, queue != nil || !resumeCheck(media) { throw CancellationError() }
            #endif
            let previous = store.playback?.id
            let request = Task { @MainActor in
                guard current, !Task.isCancelled else { return }
                if let queue {
                    await store.playMusic(queue, shuffled: true)
                } else {
                    await store.play(media, fromGPUI: true)
                }
            }
            playRequest = request
            defer { playRequest = nil }
            await withTaskCancellationHandler { await request.value } onCancel: { request.cancel() }
            let ok = store.playback.map { playback in
                playback.id != previous && !playback.isStopped &&
                (queue ?? [media]).contains { MediaItem.matchesID($0.Id, playback.item.Id) }
            } ?? false
            if ok && media.Type == "Audio" { store.musicExpanded = true }
            // Only send a bounded failure class to the renderer. Server
            // messages can contain private endpoints or item identifiers.
            var outcome: [String: Any] = ["playing": ok]
            if !ok { outcome["reason"] = store.startFailure?.rawValue }
            response = try JSONSerialization.data(withJSONObject:outcome)
        default: throw CancellationError()
        }
        try Task.checkCancellation()
        // A verified text may be 4 MiB before JSON escaping. Keep artwork,
        // library pages and every other operation on the smaller budget.
        let fields = input["input"] as? [String:Any]
        let book = operation == "public" && fields?["operation"] as? String == "freeLibraryResource"
            && fields?["action"] as? String == "read"
        guard current, response.count <= (book ? 12_582_912 : 3_145_728) else { throw CancellationError() }
        return (response,operation == "art" || operation == "jacket")
    }
}

/// Both publishers serve JPEGs without cross-origin browser access. Accept
/// catalog identities only. Never forward the paired library's URL or session.
enum GPUIPublisherCover {
    static func url(_ fields: [String: Any], jacket: Bool = false) -> URL? {
        guard fields.count == 4, let source = fields["sourceId"] as? String,
              let id = fields["itemId"] as? String,
              ["enabled", "freeLibrariesEnabled"].allSatisfy({ name in
                  guard let flag = fields[name] as? NSNumber else { return false }
                  return CFGetTypeID(flag) == CFBooleanGetTypeID() && flag.boolValue
              }) else { return nil }
        switch source {
        case "internet-archive":
            guard id.hasPrefix("archive-") else { return nil }
            let slug = String(id.dropFirst(8))
            guard (1...100).contains(slug.utf8.count), slug != ".", !slug.contains(".."),
                  slug.utf8.allSatisfy({ (48...57).contains($0) || (65...90).contains($0)
                      || (97...122).contains($0) || [45,46,95].contains($0) }) else { return nil }
            return URL(string:"https://archive.org/services/img/\(slug)")
        case "gutenberg":
            guard id.hasPrefix("ebook-") else { return nil }
            let n = id.dropFirst(6)
            guard (1...9).contains(n.utf8.count), n.first != "0",
                  n.utf8.allSatisfy({ (48...57).contains($0) }) else { return nil }
            if jacket { return URL(string:"https://www.gutenberg.org/files/\(n)/\(n)-h/images/cover.jpg") }
            return URL(string:"https://www.gutenberg.org/cache/epub/\(n)/pg\(n).cover.medium.jpg")
        default: return nil
        }
    }

    private final class NoRedirects: NSObject, URLSessionTaskDelegate {
        func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                        newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
            completionHandler(nil)
        }
    }
    private static let client: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.httpCookieStorage = nil
        c.urlCredentialStorage = nil
        c.urlCache = nil
        c.timeoutIntervalForResource = 7
        c.httpMaximumConnectionsPerHost = 4
        return URLSession(configuration:c,delegate:NoRedirects(),delegateQueue:nil)
    }()
    static func read(_ fields: [String: Any], jacket: Bool = false) async throws -> Data {
        let limit = jacket ? 1024 * 1024 : 256 * 1024
        guard let url = url(fields, jacket:jacket), let id = fields["itemId"] as? String else { throw CancellationError() }
        let (stream, response) = try await client.bytes(from:url)
        guard let http = response as? HTTPURLResponse, http.statusCode == 200,
              http.url == url, http.mimeType == "image/jpeg",
              http.expectedContentLength <= limit else { throw CancellationError() }
        var bytes = Data()
        for try await byte in stream {
            guard bytes.count < limit else { throw CancellationError() }
            bytes.append(byte)
        }
        guard bytes.starts(with:[0xff,0xd8,0xff]) else { throw CancellationError() }
        if jacket { return bytes }
        return try JSONSerialization.data(withJSONObject:["schema":1, "itemId":id, "jpeg":bytes.base64EncodedString()])
    }
}
#endif
