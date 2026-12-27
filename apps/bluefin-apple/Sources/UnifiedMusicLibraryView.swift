import SwiftUI
import MusicKit
import UniformTypeIdentifiers

enum UnifiedMusicSection: String, CaseIterable, Identifiable {
    case songs = "Songs", albums = "Albums", artists = "Artists", playlists = "Playlists"
    var id: String { rawValue }
    var kind: String { switch self { case .songs: return "track"; case .albums: return "album"; case .artists: return "artist"; case .playlists: return "playlist" } }
    var mediaType: String { switch self { case .songs: return "Audio"; case .albums: return "MusicAlbum"; case .artists: return "MusicArtist"; case .playlists: return "Playlist" } }
}

struct ConnectAppleMusicButton: View {
    @EnvironmentObject private var store: LibraryStore
    @ObservedObject var apple: AppleMusicConnection
    var body: some View {
        if apple.connected {
            NavigationLink(destination: AppleMusicView(preferredSource: .catalog)) {
                Label("Explore Apple Music", systemImage: "music.note")
            }
        } else {
            Button {
                apple.bind(to: store)
                apple.connect()
            } label: {
                Label(apple.checking ? "Connecting Apple Music…" : "Connect Apple Music", systemImage: "music.note")
            }.disabled(apple.checking || apple.changingPlayback || store.signingOut)
             .accessibilityIdentifier("musicConnectApple")
        }
    }
}

struct UnifiedMusicLibraryHomeView: View {
    @EnvironmentObject private var store: LibraryStore
    var body: some View {
        MusicLibraryContents(apple: store.appleMusic)
            .id(store.accountContext)
    }
}

/// A single library root on phone, tablet and television. Songs stay inside Songs.
private struct MusicLibraryContents: View {
    @EnvironmentObject private var store: LibraryStore
    @Environment(\.colorScheme) private var scheme
    @ObservedObject var apple: AppleMusicConnection
    @StateObject private var recent = MusicLibraryModel()
    @StateObject private var native = MusicNativeAppleShelf()

    private let categories: [(UnifiedMusicSection, String)] = [
        (.playlists, "music.note.list"), (.artists, "music.mic"),
        (.albums, "square.stack"), (.songs, "music.note")
    ]
    private var additions: [MusicNativeEntry] {
        MusicNativeEntry.merged(native.current(apple).filter { $0.kind == "album" }
            + recent.items.filter { $0.Type == "MusicAlbum" }.map(MusicNativeEntry.library))
            .sorted { ($0.addedAt ?? .distantPast) > ($1.addedAt ?? .distantPast) }
    }
    private var inset: CGFloat {
        #if os(tvOS)
        return BluefinTVLayout.contentInset
        #else
        return 20
        #endif
    }
    var body: some View {
        GeometryReader { viewport in
            let layout = MusicAlbumGridLayout(width: viewport.size.width, inset: inset)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 30) {
                    VStack(spacing: 0) {
                        ForEach(categories, id: \.0.id) { section, symbol in
                            NavigationLink(destination: MusicCategoryView(section: section)) {
                                categoryRow(section.rawValue, symbol: symbol)
                            }.modifier(MusicContentLinkStyle())
                                .accessibilityIdentifier("musicLibrary_" + section.id)
                        }
                        if store.signedIn {
                            NavigationLink(destination: MusicCollection(title: "Favorite Songs", initialFavorites: true)) {
                                categoryRow("Favorite Songs", symbol: "star")
                            }.modifier(MusicContentLinkStyle())
                            NavigationLink(destination: DownloadsView(offline: store.offline)) {
                                categoryRow("Downloaded", symbol: "arrow.down.circle")
                            }.modifier(MusicContentLinkStyle())
                        }
                    }
                    if !additions.isEmpty {
                        VStack(alignment: .leading, spacing: 18) {
                            Text("Recently Added").font(.title2.bold()).accessibilityAddTraits(.isHeader)
                            LazyVGrid(columns: Array(repeating: GridItem(.fixed(layout.artworkWidth), spacing: layout.gap), count: layout.columns),
                                      alignment: .leading, spacing: 24) {
                                ForEach(additions) { entry in
                                    MusicLibraryAlbumCard(apple: apple, entry: entry, width: layout.artworkWidth)
                                }
                            }.accessibilityIdentifier("musicRecentlyAddedAlbums")
                        }
                    } else if recent.loading {
                        ProgressView("Loading albums").padding(.vertical, 24)
                    } else {
                        MusicEmptyState(title: "Your music, in one place", message: "Albums from your connected libraries appear here. Browse Songs for individual tracks, or connect a music source.")
                        if !store.preview { ConnectAppleMusicButton(apple: apple) }
                        NavigationLink(destination: MusicServicesView()) { Label("Connect & Import Music", systemImage: "plus.circle") }
                    }
                    if recent.problem != nil {
                        Button("Try loading albums again") { Task { await load() } }
                    }
                }.padding(.horizontal, inset).padding(.top, 8).padding(.bottom, 32)
            }
        }
        .background((scheme == .dark ? Color.black : BluefinStyle.background).ignoresSafeArea())
        #if !os(tvOS)
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Menu {
                    NavigationLink(destination: MusicServicesView()) { Label("Connect & Import Music", systemImage: "link") }
                    NavigationLink(destination: MusicGenreBrowser()) { Label("Genres", systemImage: "guitars") }
                    NavigationLink(destination: ItemGrid(title: "Music Videos", parent: nil, includeItemTypes: "MusicVideo")) { Label("Music Videos", systemImage: "music.note.tv") }
                    NavigationLink(destination: MusicAssistantHostView()) { Label("Music Assistant", systemImage: "hifispeaker.2") }
                    Button("Refresh Albums") { Task { await load(); await native.load(apple, force: true) } }
                } label: { Label("Library options", systemImage: "ellipsis") }
            }
        }
        #endif
        .task(id: store.accountContext) { await load() }
        .task(id: apple.contentEpoch) { await native.load(apple) }
        .onChange(of: apple.connected) { connected in Task { await native.load(apple, force: connected) } }
        .bluefinRefresh { await load(); await native.load(apple, force: true) }
    }
    private func categoryRow(_ title: String, symbol: String) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 18) {
                Image(systemName: symbol).font(.system(size: 25, weight: .regular))
                    .foregroundStyle(BluefinStyle.accent).frame(width: 32)
                Text(title).font(.title3).foregroundStyle(.primary)
                Spacer(minLength: 12)
                Image(systemName: "chevron.right").font(.subheadline.weight(.semibold)).foregroundStyle(.tertiary)
            }.frame(maxWidth: .infinity, minHeight: 58).contentShape(Rectangle())
            Divider().padding(.leading, 50)
        }
    }
    private func load() async {
        guard store.signedIn else { return }
        await recent.load(store: store, type: "MusicAlbum", parent: nil, sort: .added, limit: 24)
    }
}

/// The actual viewport determines columns; a phone always gets two square covers.
struct MusicAlbumGridLayout {
    let width: CGFloat
    var inset: CGFloat = 20
    var gap: CGFloat {
        #if os(tvOS)
        return 28
        #else
        return 16
        #endif
    }
    var columns: Int {
        #if os(tvOS)
        return max(2, Int((max(0, width - 2 * inset) + gap) / 320))
        #else
        return max(2, Int((max(0, width - 2 * inset) + gap) / 230))
        #endif
    }
    var artworkWidth: CGFloat { max(1, floor((width - 2 * inset - CGFloat(columns - 1) * gap) / CGFloat(columns))) }
}

private struct MusicLibraryAlbumCard: View {
    @ObservedObject var apple: AppleMusicConnection
    @Environment(\.displayScale) private var scale
    let entry: MusicNativeEntry
    let width: CGFloat
    @ViewBuilder var body: some View {
        switch entry.action {
        case .library(let album):
            NavigationLink(destination: MusicCollection(title: album.title, type: "Audio", parent: album)) {
                card { Artwork(item: album, thumbnailWidth: min(1920, Int(width * scale))) }
            }.modifier(MusicContentLinkStyle())
        case .album:
            NavigationLink(destination: AppleMusicUnifiedDestination(model: apple, item: entry.action, epoch: apple.contentEpoch)) {
                card {
                    if let art = entry.officialArtwork { ArtworkImage(art, width: width, height: width) }
                    else { Rectangle().fill(.secondary.opacity(0.12)).overlay(Image(systemName: "music.note").foregroundStyle(.secondary)) }
                }
            }.modifier(MusicContentLinkStyle())
        default: EmptyView()
        }
    }
    private func card<Cover: View>(@ViewBuilder cover: () -> Cover) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            cover().frame(width: width, height: width).clipped()
                .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
            Text(entry.title).font(.subheadline.weight(.medium)).foregroundStyle(.primary).lineLimit(1).padding(.top, 4)
            Text(entry.subtitle).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
        }.frame(width: width, alignment: .leading).contentShape(Rectangle()).accessibilityElement(children: .combine)
    }
}

struct MusicCategoryView: View {
    let section: UnifiedMusicSection
    @State private var query = ""
    var body: some View {
        UnifiedMusicLibraryView(query: $query, initialSection: section)
            .navigationTitle(section.rawValue)
            .modifier(MusicSearch(text: $query, enabled: true, prompt: "Search " + section.rawValue.lowercased()))
    }
}

struct UnifiedMusicLibraryView: View {
    @EnvironmentObject private var store: LibraryStore
    @Environment(\.scenePhase) private var scenePhase
    @StateObject private var model = UnifiedMusicLibraryModel.shared
    @StateObject private var assistance = LocalAssistanceModel()
    @Binding var query: String
    @State private var section = UnifiedMusicSection.songs
    @State private var lastIntentQuery: String?
    @State private var literalQuery: String?
    @State private var boundAccount: UUID?

    init(query: Binding<String>, initialSection: UnifiedMusicSection = .songs) {
        _query = query
        _section = State(initialValue: initialSection)
    }

    // The combined index is bounded; it must never be the only way to browse
    // a server catalog. Server-backed entries are rendered by the paged section
    // below, while Apple Music and device-only entries remain in this same list.
    private var indexedItems: [UnifiedMusicEntity] {
        guard store.signedIn, let session = store.session else { return model.items }
        let account = OfflineLibrary.identity(session)
        return model.items.filter { entity in
            !entity.sources.contains { $0.provider == "personalLibrary" && $0.account == account }
        }
    }

    var body: some View {
        List {
            #if !os(iOS)
            if query.isEmpty {
                NavigationLink(destination: MusicServicesView()) {
                    Label("Connect & Import Music", systemImage: "person.crop.circle.badge.plus")
                }
                .accessibilityIdentifier("musicLibraryConnectServices")
            }
            #endif
            Section {
                if query.isEmpty {
                    #if !os(iOS)
                    Picker("Browse your music", selection: $section) {
                        ForEach(UnifiedMusicSection.allCases) { Text($0.rawValue).tag($0) }
                    }.pickerStyle(.segmented)
                    #endif
                    if model.loading && model.items.isEmpty {
                        ProgressView("Loading your music")
                    }
                } else {
                    Text("\(model.total) \(model.total == 1 ? "result" : "results") in your library")
                        .font(.subheadline).foregroundStyle(.secondary)
                }
            }
            if query.isEmpty, model.personalize, !model.recommendations.isEmpty {
                Section("For You") {
                    ForEach(model.recommendations) { entity in
                        NavigationLink(destination: UnifiedMusicEntityView(model: model, entity: entity)) {
                            VStack(alignment: .leading, spacing: 4) {
                                UnifiedMusicRow(model: model, entity: entity)
                                if let reason = model.recommendationReasons[entity.id] {
                                    Text(reason).font(.caption).foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                }
            }
            if let intent = model.appliedIntent, !query.isEmpty {
                Section {
                    Text("Searching for \(intent.summary)").font(.subheadline)
                    Button("Search literal words") {
                        literalQuery = query
                        assistance.cancel()
                        Task { await model.search(query, kind: section.kind) }
                    }
                }
            }
            if assistance.busy {
                Section {
                    HStack {
                        ProgressView("Understanding your search on this device")
                        Button("Cancel") { assistance.cancel(); literalQuery = query }
                    }
                    Text("Your local search results stay available.").font(.footnote).foregroundStyle(.secondary)
                }
            }
            if store.signedIn {
                PersonalMusicCatalogSection(section: section, query: query, model: model, indexed: indexedItems)
                    .id(store.accountContext.uuidString + "|" + section.kind + "|" + query)
            }
            if !store.signedIn {
                Section(query.isEmpty ? section.rawValue : "Results") {
                    ForEach(indexedItems) { entity in
                        IndexedMusicLink(model: model, entity: entity)
                    }
                    if model.searching { ProgressView("Searching your music") }
                    if model.items.isEmpty && !model.searching && !store.signedIn {
                        if model.loading { Text("Your music is loading.").foregroundStyle(.secondary) }
                        else if model.counts.tracks + model.counts.albums + model.counts.artists + model.counts.playlists == 0 {
                            Text(store.signedIn
                                ? "Choose a music service to add its artists, albums, songs and playlists."
                                : "Your imported audio and music services appear here.")
                                .foregroundStyle(.secondary)
                            NavigationLink(destination: MusicServicesView()) { Label("Connect music", systemImage: "plus.circle") }
                        } else {
                            Text(query.isEmpty ? "No \(section.rawValue.lowercased()) in your library." : "No matching music in the loaded library. Try another name or refresh.")
                                .foregroundStyle(.secondary)
                        }
                    }
                    if model.hasMore {
                        Button("Load more") { if let last = model.items.last { Task { await model.loadMore(after: last) } } }
                            .disabled(model.searching)
                    }
                }
            }
            #if !os(iOS)
            if query.isEmpty {
                Section("Music sources") {
                    if !store.preview { ConnectAppleMusicButton(apple: store.appleMusic) }
                    if store.signedIn {
                        NavigationLink(destination: DownloadsView(offline: store.offline)) {
                            Label("Downloads", systemImage: "arrow.down.circle")
                        }
                    }
                }
                Section {
                    Button { model.refresh() } label: {
                        Label("Refresh music", systemImage: "arrow.clockwise")
                    }.disabled(model.loading)
                    NavigationLink(destination: UnifiedMusicPreferencesView(model: model)) {
                        Label("Music privacy", systemImage: "hand.raised")
                    }
                }
            }
            #endif
            if !model.notices.isEmpty {
                Section("Library status") {
                    ForEach(Array(model.notices.enumerated()), id: \.offset) { _, notice in Text(notice).font(.footnote).foregroundStyle(.secondary) }
                }
            }
            if let problem = model.problem {
                Section { Text(problem).foregroundStyle(.secondary); Button("Refresh library") { model.refresh() }.disabled(model.loading) }
            }
            if let message = assistance.message, !query.isEmpty { Section { Text(message).font(.footnote).foregroundStyle(.secondary) } }
        }
        .bluefinScreenSurface()
        #if os(iOS)
        .listStyle(.plain)
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Menu {
                    NavigationLink(destination: MusicServicesView()) { Label("Connect & Import Music", systemImage: "person.crop.circle.badge.plus") }
                    Button { model.refresh() } label: { Label("Refresh music", systemImage: "arrow.clockwise") }.disabled(model.loading)
                    NavigationLink(destination: UnifiedMusicPreferencesView(model: model)) { Label("Music privacy", systemImage: "hand.raised") }
                } label: { Label("Music options", systemImage: "ellipsis") }
            }
        }
        #endif
        .task(id: store.accountContext) {
            if boundAccount != store.accountContext {
                assistance.cancel(); lastIntentQuery = nil; literalQuery = nil
                boundAccount = store.accountContext
            }
            model.bind(to: store)
            #if !os(tvOS)
            if store.deviceMusic.catalog == nil { store.deviceMusic.refresh() }
            #endif
        }
        .task(id: query + "\u{0}" + section.kind + "\u{0}" + (model.revision ?? "")) {
            await model.search(query, kind: section.kind, intent: lastIntentQuery == query ? model.appliedIntent : nil)
            guard !Task.isCancelled, model.needsInterpretation, model.understandQueries,
                  LocalAssistanceAvailability.isAvailable, !query.isEmpty, query.utf8.count <= 1024,
                  lastIntentQuery != query, literalQuery != query else { return }
            lastIntentQuery = query
            let requested = query, epoch = store.accountContext
            assistance.start(input: LocalAssistanceInput.musicIntent(query: requested), context: epoch,
                isCurrent: { store.accountContext == epoch && query == requested && model.understandQueries && scenePhase == .active })
        }
        .onChange(of: assistance.result?.music_intent) { intent in
            guard let intent, lastIntentQuery == query, literalQuery != query, model.understandQueries else { return }
            Task { await model.search(query, kind: section.kind, intent: intent) }
        }
        .onChange(of: query) { _ in assistance.cancel(); lastIntentQuery = nil; literalQuery = nil }
        .onChange(of: model.understandQueries) { enabled in if !enabled { assistance.cancel() } }
        .onChange(of: store.signingOut) { signingOut in if signingOut { assistance.cancel(); model.retire() } }
        .onChange(of: scenePhase) {
            if $0 != .active { assistance.cancel() }
            if $0 == .background { model.pauseRefresh() }
            if $0 == .active { model.bind(to: store); model.resumeRefresh(); store.appleMusic.refreshIfConnected() }
        }
        .onDisappear { assistance.cancel() }
    }
}

private struct IndexedMusicLink: View {
    @EnvironmentObject private var store: LibraryStore
    @ObservedObject var model: UnifiedMusicLibraryModel
    let entity: UnifiedMusicEntity

    var body: some View {
        HStack {
            NavigationLink(destination: UnifiedMusicEntityView(model: model, entity: entity)) {
                UnifiedMusicRow(model: model, entity: entity)
            }
            if let source = model.preferredTrack(entity) {
                Button {
                    if let current = model.preferredTrack(entity) { model.play(entity, source: current) }
                } label: {
                    Image(systemName: "play.circle.fill").font(.title2).frame(minWidth: 44, minHeight: 44)
                }
                #if os(iOS)
                .buttonStyle(.borderless)
                #endif
                .disabled(store.startingPlayback)
                .accessibilityLabel("Play from \(source.label)")
            }
        }
        .onAppear { Task { await model.loadMore(after: entity) } }
    }
}

/// Shares the category's list and native playback, retaining only nearby
/// metadata while preserving every catalog position, including beyond 10,000.
private struct PersonalMusicCatalogSection: View {
    let section: UnifiedMusicSection
    let query: String
    @ObservedObject var model: UnifiedMusicLibraryModel
    let indexed: [UnifiedMusicEntity]
    @EnvironmentObject private var store: LibraryStore
    @StateObject private var pages = PagedMediaModel()
    @State private var playlistTrack: MediaItem?
    @State private var favoriteChanges: [String: Bool] = [:]
    @State private var pendingFavorites = Set<String>()

    var body: some View {
        Section {
            if section == .songs, !pages.items.isEmpty {
                let songs = pages.items.map(displayed)
                MusicPlayActions(pageOnly: pages.window.cachedItemCount < pages.window.total,
                                 songCount: songs.count, disabled: store.startingPlayback) { shuffle in
                    let context = store.accountContext
                    Task {
                        guard context == store.accountContext, !store.signingOut else { return }
                        await store.playMusic(songs, shuffled: shuffle)
                    }
                }
            }
            // Both cursors advance in one list. Preserve each server slot's
            // identity when its page is evicted, and keep other sources visible
            // even when the connected library has thousands of tracks.
            ForEach(pages.window.pages) { page in
                ForEach(page.range, id: \.self) { index in
                    if indexed.indices.contains(index) {
                        IndexedMusicLink(model: model, entity: indexed[index]).id(indexed[index].id)
                    }
                    slot(index, page: page)
                        .onAppear { pages.appear(index) }
                        .onDisappear { pages.disappear(index) }
                }
            }
            ForEach(indexed.dropFirst(pages.window.nextIndex)) { entity in
                IndexedMusicLink(model: model, entity: entity)
            }
            if model.hasMore, let last = model.items.last, indexed.last?.id != last.id {
                Button("Load more results") { Task { await model.loadMore(after: last) } }
                    .disabled(model.searching)
            }
            if pages.loading { ProgressView("Loading \(section.rawValue.lowercased())") }
            if let problem = pages.problem, pages.window.pages.isEmpty {
                MediaLoadingRow(message: problem, retry: { pages.retry(0) })
            } else if !pages.loading, !model.loading, !model.searching, pages.window.pages.isEmpty, indexed.isEmpty {
                Text(query.isEmpty ? "No \(section.rawValue.lowercased()) in this library." : "No matching \(section.rawValue.lowercased()) in this library.")
                    .foregroundStyle(.secondary)
            }
            if pages.window.hasMore {
                Button("Load more \(section.rawValue.lowercased())") { pages.loadNext() }
                    .disabled(pages.loading)
                    .accessibilityIdentifier("musicCatalogLoadMore")
            }
        } header: {
            HStack {
                Text(section.rawValue)
                Spacer()
                if pages.window.total > 0 && !model.hasMore && !model.loading { Text((pages.window.total + indexed.count).formatted()).monospacedDigit() }
            }
        }
        .listRowBackground(Color.clear)
        .sheet(item: $playlistTrack) { track in
            MusicPlaylistPicker(items: [track]).environmentObject(store)
        }
        .task {
            let context = store.accountContext
            await pages.start(identity: context.uuidString + "|" + section.kind + "|" + query) { start, limit in
                guard store.accountContext == context, !store.signingOut else { throw CancellationError() }
                let result = try await store.musicItems(type: section.mediaType, start: start, query: query, limit: limit)
                guard store.accountContext == context, !store.signingOut else { throw CancellationError() }
                return result
            }
        }
        .onDisappear { pages.cancel() }
    }

    // Resolve a merged track only at selection time, against the current
    // account and playback permissions. Paging must work before indexing ends.
    private func playPreferredCopy(of item: MediaItem) -> Bool {
        guard let session = store.session else { return false }
        let source = UnifiedMusicSource(provider: "personalLibrary",
                                        account: OfflineLibrary.identity(session), id: item.Id)
        let library = UnifiedMusicLibraryModel.shared
        guard let entity = library.items.first(where: { $0.sources.contains(source) }),
              let preferred = library.preferredTrack(entity), preferred.provider != source.provider else { return false }
        library.play(entity, source: preferred)
        return true
    }

    private func displayed(_ item: MediaItem) -> MediaItem {
        guard let value = favoriteChanges[item.Id] else { return item }
        var track = item
        if track.UserData == nil { track.UserData = UserData() }
        track.UserData?.IsFavorite = value
        return track
    }

    private func toggleFavorite(_ item: MediaItem, to value: Bool) {
        guard pendingFavorites.insert(item.Id).inserted else { return }
        let context = store.accountContext
        Task {
            defer { pendingFavorites.remove(item.Id) }
            guard store.accountContext == context, !store.signingOut else { return }
            do {
                try await store.setFavorite(item, value: value)
                if store.accountContext == context { favoriteChanges[item.Id] = value }
            } catch is CancellationError {
            } catch {
                if store.accountContext == context { store.error = error.localizedDescription }
            }
        }
    }

    @ViewBuilder private func slot(_ index: Int, page: MediaPageWindow.Page) -> some View {
        if pages.window.isDuplicate(at: index) {
            Color.clear.accessibilityHidden(true)
        } else if let item = pages.window.item(at: index) {
            if item.Type == "Audio" {
                let track = displayed(item)
                Button {
                    if playPreferredCopy(of: track) { return }
                    let context = store.accountContext
                    let queue = (page.items ?? [track]).map(displayed)
                    let position = max(0, index - page.start)
                    Task {
                        guard store.accountContext == context, !store.signingOut else { return }
                        await store.playMusic(queue, at: position)
                    }
                } label: { MusicRow(item: track) }
                .modifier(MusicContentLinkStyle())
                .disabled(store.startingPlayback)
                .contextMenu {
                    if !store.preview {
                        let favorite = track.UserData?.IsFavorite == true
                        Button { toggleFavorite(track, to: !favorite) } label: {
                            Label(favorite ? "Remove from Favorites" : "Favorite", systemImage: favorite ? "star.slash" : "star")
                        }.disabled(pendingFavorites.contains(item.Id))
                        Button { playlistTrack = track } label: { Label("Add to Playlist", systemImage: "music.note.list") }
                    }
                    Button { store.enqueueMusic([item], next: true) } label: { Label("Play Next", systemImage: "text.line.first.and.arrowtriangle.forward") }
                    Button { store.enqueueMusic([item], next: false) } label: { Label("Add to Queue", systemImage: "text.badge.plus") }
                }
            } else {
                NavigationLink(destination: MusicCollection(title: item.title,
                    type: item.Type == "MusicArtist" ? "MusicAlbum" : "Audio", parent: item)) {
                    MusicRow(item: item)
                }
            }
        } else if let problem = pages.failures[page.start] {
            MediaLoadingRow(message: problem, retry: { pages.retry(page.start) })
        } else if page.items != nil {
            Text("This music is no longer available.").font(.caption).foregroundStyle(.secondary)
        } else { MediaLoadingRow() }
    }
}

private struct UnifiedMusicPreferencesView: View {
    @ObservedObject var model: UnifiedMusicLibraryModel
    var body: some View {
        List {
            Section {
                Toggle("Suggestions from my selections", isOn: Binding(get: { model.personalize }, set: { model.setPersonalize($0) }))
                Text("Uses the music you choose here and observed library favorites. Selection counts stay in this device's private storage. Turning this off clears that history.")
                    .font(.footnote).foregroundStyle(.secondary)
            } header: { Text("Personalization") }
            Section {
                if LocalAssistanceAvailability.isAvailable {
                    Toggle("Understand music requests on this device", isOn: Binding(get: { model.understandQueries }, set: { model.setUnderstandQueries($0) }))
                    Text("Local search runs first. For a descriptive request, Apple's on-device model can suggest search filters using only the words you type. Your libraries, service metadata and selection history are never sent to the model.")
                        .font(.footnote).foregroundStyle(.secondary)
                } else {
                    Text("On-device search understanding is unavailable on this device. Library search and local suggestions still work.")
                        .foregroundStyle(.secondary)
                }
            } header: { Text("Search") }
            Section {
                Text("These options start off. No remote model, paid fallback or shared listening profile is used.")
                    .font(.footnote).foregroundStyle(.secondary)
            }
        }.navigationTitle("Music Privacy")
    }
}

struct UnifiedMusicRow: View {
    @ObservedObject var model: UnifiedMusicLibraryModel
    let entity: UnifiedMusicEntity
    var body: some View {
        HStack(spacing: 14) {
            UnifiedMusicArtwork(model: model, entity: entity)
                .frame(width: 54, height: 54)
                .clipShape(RoundedRectangle(cornerRadius: entity.kind == "artist" ? 27 : 8))
            VStack(alignment: .leading, spacing: 4) {
                Text(entity.title).font(.body.weight(.medium)).foregroundStyle(.primary)
                if !entity.artists.isEmpty { Text(entity.artists.joined(separator: ", ")).font(.subheadline).foregroundStyle(.secondary).lineLimit(2) }
                if let variant = entity.variant, !variant.isEmpty { Text(variant).font(.caption).foregroundStyle(.secondary) }
                Text(Array(Set(entity.sources.map(\.label))).sorted().joined(separator: " · "))
                    .font(.caption).foregroundStyle(.secondary)
                if !entity.available { Text("Currently unavailable").font(.caption).foregroundStyle(.secondary) }
            }
        }.padding(.vertical, 5).frame(minHeight: 64).accessibilityElement(children: .combine)
    }
}

private struct UnifiedMusicArtwork: View {
    @ObservedObject var model: UnifiedMusicLibraryModel
    let entity: UnifiedMusicEntity
    var dimension = 160
    private var artworkActions: [UnifiedMusicAction] {
        entity.sources.compactMap { model.action(for: $0, kind: entity.kind) }
    }
    private var officialArtwork: MusicKit.Artwork? {
        artworkActions.lazy.compactMap { action in
            switch action {
            case .song(let value): return value.artwork
            case .album(let value): return value.artwork
            case .artist(let value): return value.artwork
            case .playlist(let value): return value.artwork
            default: return nil
            }
        }.first
    }
    @ViewBuilder var body: some View {
        if let officialArtwork {
            UnifiedMusicOfficialArtwork(artwork: officialArtwork)
        } else if let item = artworkActions.lazy.compactMap({ action -> MediaItem? in
            if case .library(let item) = action { return item }
            return nil
        }).first {
            Artwork(item: item, thumbnailWidth: dimension)
        } else {
            RoundedRectangle(cornerRadius: 8).fill(.secondary.opacity(0.12))
                .overlay(Image(systemName: entity.kind == "artist" ? "person.2" : "music.note").foregroundStyle(.secondary))
        }
    }
}
private struct UnifiedMusicOfficialArtwork: View {
    let artwork: MusicKit.Artwork
    var body: some View {
        GeometryReader { proxy in
            ArtworkImage(artwork, width: proxy.size.width, height: proxy.size.height)
        }.clipped()
    }
}

struct UnifiedMusicEntityView: View {
    @ObservedObject var model: UnifiedMusicLibraryModel
    let entity: UnifiedMusicEntity
    @EnvironmentObject private var store: LibraryStore
    @State private var selectedCollection: UnifiedMusicSource?

    var body: some View {
        List {
            Section {
                HStack(spacing: 18) {
                    UnifiedMusicArtwork(model: model, entity: entity, dimension: 320)
                        .frame(width: 104, height: 104).clipShape(RoundedRectangle(cornerRadius: entity.kind == "artist" ? 52 : 12))
                    VStack(alignment: .leading, spacing: 6) {
                        Text(entity.title).font(.title2.bold())
                        if !entity.artists.isEmpty { Text(entity.artists.joined(separator: ", ")).foregroundStyle(.secondary) }
                        if let year = entity.year { Text(String(year)).font(.subheadline).foregroundStyle(.secondary) }
                        if let variant = entity.variant { Text(variant).font(.subheadline).foregroundStyle(.secondary) }
                    }
                }.padding(.vertical, 10)
            }
            Section(entity.sources.count == 1 ? "In your library" : "Choose a source") {
                ForEach(entity.sources, id: \.self) { source in
                    if let action = model.action(for: source, kind: entity.kind) {
                        sourceRow(source, action: action)
                    } else {
                        Text("\(source.label) is no longer connected.").foregroundStyle(.secondary)
                    }
                }
            }
            if entity.sources.count > 1 {
                Section { Text("These sources share verified recording or catalog identity. Different editions remain separate when their metadata conflicts.").font(.footnote).foregroundStyle(.secondary) }
            }
        }
        .bluefinScreenSurface()
        .navigationTitle(entity.title)
        .bluefinBackNavigation()
    }

    // A navigation activation also covers remote and keyboard selection on older systems.
    private func collectionSelection(_ source: UnifiedMusicSource) -> Binding<Bool> {
        Binding(get: { selectedCollection == source }, set: { active in
            if active {
                guard selectedCollection != source else { return }
                selectedCollection = source
                model.recordSelection(entity)
            } else if selectedCollection == source {
                selectedCollection = nil
            }
        })
    }

    @ViewBuilder private func sourceRow(_ source: UnifiedMusicSource, action: UnifiedMusicAction) -> some View {
        switch action {
        case .song(let song):
            Button { model.play(entity, source: source) } label: { Label("Play from \(source.label)", systemImage: "play.fill") }
                .disabled(song.playParameters == nil || !store.appleMusic.canPlay(from: .library) || store.startingPlayback)
        case .device:
            Button { model.play(entity, source: source) } label: { Label("Play from \(source.label)", systemImage: "play.fill") }
                .disabled(store.startingPlayback)
        case .album, .artist, .playlist:
            NavigationLink(destination: AppleMusicUnifiedDestination(model: store.appleMusic, item: action, epoch: store.appleMusic.contentEpoch),
                           isActive: collectionSelection(source)) {
                Label(source.label, systemImage: "music.note")
            }
        case .library(let item):
            if item.Type == "Audio" {
                Button { model.play(entity, source: source) } label: { Label("Play from your library", systemImage: "play.fill") }
                    .disabled(store.startingPlayback)
            } else {
                NavigationLink(destination: MusicCollection(title: item.title, type: item.Type == "MusicArtist" ? "MusicAlbum" : "Audio", parent: item),
                               isActive: collectionSelection(source)) {
                    Label("Your library", systemImage: "music.note.house")
                }
            }
        }
    }
}

#if !os(tvOS)
// Only the compact, matched entries are retained. The account export never
// leaves this device, and no third-party account is needed to play the list.
struct PersonalMusicLists: View {
    struct Song: Codable, Identifiable {
        let id, title: String
        let artists: [String]
        var item: MediaItem { MediaItem(Id: id, Name: title, Type: "Audio", Artists: artists) }
    }
    struct Saved: Codable, Identifiable {
        let id: UUID
        let name: String
        let songs: [Song]
    }
    struct Export: Decodable {
        let name: String
        let tracks: [MusicServiceTrack]
    }
    @EnvironmentObject private var store: LibraryStore
    @State private var scope: String?
    @State private var saved: [Saved] = []
    @State private var drafts: [Export] = []
    @State private var selected = 0
    @State private var preview: Saved?
    @State private var selecting = false
    @State private var message = ""
    @State private var job: Task<Void, Never>?
    @State private var generation = UUID()

    var body: some View {
        List {
            Section {
                Button { selecting = true } label: { Label("Choose playlist file", systemImage: "doc.badge.plus") }
                    .disabled(scope == nil || job != nil)
                if drafts.count > 1 {
                    Picker("Playlist", selection: $selected) {
                        ForEach(drafts.indices, id: \.self) { i in Text(drafts[i].name).tag(i) }
                    }.disabled(job != nil).onChange(of: selected) { _, _ in preview = nil; message = "" }
                }
                if drafts.indices.contains(selected), job == nil, preview == nil {
                    let list = drafts[selected]
                    Button("Match \(list.tracks.count) songs in \(list.name)") { start { try await match(list) } }
                }
                if let job {
                    HStack { ProgressView(); Button("Cancel") { job.cancel() } }
                }
                if !message.isEmpty { Text(message).foregroundStyle(.secondary) }
                if let preview {
                    Button("Save on this device") { save(preview) }
                    Button("Cancel import", role: .cancel) { reset() }
                }
            } footer: {
                Text("Choose Spotify playlist JSON, Apple Music XML or text, or a CSV with Title and Artist. Only song titles are searched in your connected library.")
            }
            if let preview {
                Section("Matched songs") { ForEach(preview.songs) { song in songRow(song) } }
            }
            Section("On this device") {
                ForEach(saved) { list in
                    NavigationLink {
                        List {
                            Button { play(list, shuffle: true) } label: { Label("Shuffle", systemImage: "shuffle") }
                            ForEach(list.songs) { song in
                                Button { play(list, starting: song.id) } label: { songRow(song) }
                            }
                        }.navigationTitle(list.name)
                    } label: {
                        VStack(alignment: .leading) {
                            Text(list.name)
                            Text("\(list.songs.count) songs").font(.caption).foregroundStyle(.secondary)
                        }
                    }
                }.onDelete { offsets in
                    var copy = saved
                    copy.remove(atOffsets: offsets)
                    persist(copy)
                }
            }
        }
        .navigationTitle("Personal playlists")
        .task(id: store.accountContext) {
            reset()
            scope = nil
            saved = []
            guard let key = store.session.map(OfflineLibrary.identity), !store.signingOut else { return }
            do {
                saved = try MusicServicesVault.load([Saved].self, namespace: key, item: "personal-lists") ?? []
                scope = key
            } catch { message = "Unlock your device to open personal playlists." }
        }
        .onDisappear { job?.cancel() }
        .fileImporter(isPresented: $selecting, allowedContentTypes: [.json, .xml, .commaSeparatedText, .plainText]) { result in
            guard case .success(let url) = result else { return }
            reset()
            start {
                let granted = url.startAccessingSecurityScopedResource()
                defer { if granted { url.stopAccessingSecurityScopedResource() } }
                let lists = try await Self.read(url)
                try Task.checkCancellation()
                guard !lists.isEmpty else { throw MusicServicesFailure.message("No songs with a title and artist were found.") }
                drafts = lists
            }
        }
    }

    private func songRow(_ song: Song) -> some View {
        VStack(alignment: .leading) {
            Text(song.title)
            Text(song.artists.joined(separator: ", ")).font(.caption).foregroundStyle(.secondary)
        }
    }
    private var active: Bool {
        scope != nil && scope == store.session.map(OfflineLibrary.identity) && !store.signingOut
    }
    private func play(_ list: Saved, starting id: String? = nil, shuffle: Bool = false) {
        Task {
            guard active else { return }
            let start = list.songs.firstIndex { $0.id == id } ?? 0
            // Respect the native music queue limit while keeping any song reachable.
            let offset = max(0, min(start, list.songs.count - 500))
            let songs = shuffle && list.songs.count > 500 ? list.songs.shuffled() : list.songs
            await store.playMusic(songs.dropFirst(offset).prefix(500).map(\.item), at: start - offset, shuffled: shuffle)
        }
    }
    private func reset() {
        generation = UUID()
        job?.cancel(); job = nil
        selected = 0; preview = nil; message = ""; drafts = []
    }
    private func start(_ work: @escaping @MainActor () async throws -> Void) {
        guard active, job == nil else { return }
        let token = generation
        job = Task { @MainActor in
            defer { if generation == token { job = nil } }
            do { try await work() }
            catch {
                guard token == generation else { return }
                message = Task.isCancelled ? "Import canceled." : error.localizedDescription
            }
        }
    }
    private func persist(_ lists: [Saved]) {
        guard let scope, active else { return }
        do {
            try MusicServicesVault.save(lists, namespace: scope, item: "personal-lists")
            saved = lists
            reset()
        } catch { message = error.localizedDescription }
    }
    private func save(_ list: Saved) {
        if saved.contains(where: { $0.songs.map(\.id) == list.songs.map(\.id) }) {
            reset()
            message = "This playlist is already saved."
        } else { persist([list] + saved) }
    }
    private func match(_ list: Export) async throws {
        func key(_ s: String) -> String { s.lowercased().split(whereSeparator: \.isWhitespace).joined(separator: " ") }
        guard (1...3000).contains(list.tracks.count) else { throw MusicServicesFailure.message("Choose up to 3,000 songs.") }
        var seen = Set<String>(), songs = [Song](), duplicates = 0, missing = 0
        for (i, track) in list.tracks.enumerated() {
            try Task.checkCancellation()
            guard active else { throw CancellationError() }
            message = "Matching \(i + 1) of \(list.tracks.count)"
            guard track.canMatch else { missing += 1; continue }
            let page = try await store.musicItems(type: "Audio", query: track.title)
            try Task.checkCancellation()
            let choices = page.Items.filter { row in
                guard row.Type == "Audio", key(row.title) == key(track.title) else { return false }
                let names = Set((row.Artists ?? []).map(key))
                return track.artists.allSatisfy { names.contains(key($0)) }
            }
            guard choices.count == 1, let item = choices.first else { missing += 1; continue }
            guard seen.insert(item.Id).inserted else { duplicates += 1; continue }
            songs.append(Song(id: item.Id, title: item.title, artists: track.artists))
        }
        guard active else { throw CancellationError() }
        message = "Matched \(songs.count) · Unmatched or ambiguous \(missing) · Duplicates \(duplicates)"
        if !songs.isEmpty { preview = Saved(id: UUID(), name: list.name, songs: songs) }
    }

    nonisolated static func read(_ url: URL) async throws -> [Export] {
        let limit = 8 * 1024 * 1024
        guard try url.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile == true else {
            throw MusicServicesFailure.message("Choose a playlist file.")
        }
        let file = try FileHandle(forReadingFrom: url)
        defer { try? file.close() }
        guard let data = try file.read(upToCount: limit + 1), data.count <= limit else {
            throw MusicServicesFailure.message("Choose a playlist export up to 8 MB.")
        }
        let fallback = String(url.deletingPathExtension().lastPathComponent.prefix(200))
        typealias Row = [String: Any]
        func song(_ row: Row, _ n: Int) -> MusicServiceTrack? {
            let item = row["track"] as? Row ?? row
            let name = (item["trackName"] ?? item["name"] ?? item["Name"] ?? item["title"]) as? String
            let artist = (item["artistName"] ?? item["Artist"] ?? item["artist"]) as? String
            let people = (item["artists"] as? [Row])?.compactMap { $0["name"] as? String }
            let artists = (item["artists"] as? [String]) ?? people ?? [artist].compactMap { $0 }
            let track = MusicServiceTrack(id: String(n), title: name ?? "", artists: artists)
            return track.canMatch ? track : nil
        }
        func export(_ name: String?, _ tracks: [MusicServiceTrack]) -> Export? {
            guard !tracks.isEmpty else { return nil }
            let title = name?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            return Export(name: String((title.isEmpty ? fallback : title).prefix(200)), tracks: tracks)
        }
        switch url.pathExtension.lowercased() {
        case "json":
            let root = try JSONSerialization.jsonObject(with: data)
            let obj = root as? Row ?? ["tracks":root]
            let lists = obj["playlists"] as? [Row] ?? [obj]
            return lists.compactMap { list in
                let nested = list["tracks"] as? Row
                let rows = (list["items"] ?? nested?["items"] ?? list["tracks"]) as? [Row] ?? []
                return export(list["name"] as? String, rows.enumerated().compactMap { song($0.element, $0.offset) })
            }
        case "xml":
            guard let text = String(data: data, encoding: .utf8), !text.localizedCaseInsensitiveContains("<!ENTITY"),
                  let root = try PropertyListSerialization.propertyList(from: data, format: nil) as? Row,
                  let tracks = root["Tracks"] as? [String: Row], let lists = root["Playlists"] as? [Row] else {
                throw MusicServicesFailure.message("Choose an Apple Music XML playlist export.")
            }
            return lists.compactMap { list in
                let rows = list["Playlist Items"] as? [Row] ?? []
                let items = rows.enumerated().compactMap { i, ref -> MusicServiceTrack? in
                    guard let id = ref["Track ID"] as? Int, let row = tracks[String(id)] else { return nil }
                    return song(row, i)
                }
                return export(list["Name"] as? String, items)
            }
        default:
            let utf16 = data.starts(with: [0xff, 0xfe]) || data.starts(with: [0xfe, 0xff])
            guard let text = String(data: data, encoding: utf16 ? .utf16 : .utf8) else {
                throw MusicServicesFailure.message("Choose a Unicode playlist export.")
            }
            if text.prefix(4096).contains("\t") {
                let lines = text.split(whereSeparator: \.isNewline)
                let header = lines.first?.split(separator: "\t", omittingEmptySubsequences: false).map { $0.lowercased() } ?? []
                guard let t = header.firstIndex(where: { ["name", "track name", "title"].contains($0) }),
                      let a = header.firstIndex(of: "artist") else { return [] }
                let tracks = lines.dropFirst().enumerated().compactMap { i, line -> MusicServiceTrack? in
                    let cells = line.split(separator: "\t", omittingEmptySubsequences: false)
                    guard cells.indices.contains(t), cells.indices.contains(a) else { return nil }
                    return song(["Name":String(cells[t]), "Artist":String(cells[a])], i)
                }
                return [export(fallback, tracks)].compactMap { $0 }
            }
            let parsed: Export = try await RustBridge.call("musicServicesImport", fields: ["format":"csv", "text":text])
            return [Export(name: fallback, tracks: parsed.tracks)]
        }
    }
}
#endif
