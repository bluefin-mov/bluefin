import SwiftUI
import MusicKit
#if os(iOS)
import UIKit
#endif

enum MusicDestination: String, CaseIterable, Identifiable {
    case listen = "Home", discover = "New", radio = "Radio", library = "Library", search = "Search"
    var id: String { rawValue }

    var symbol: String {
        switch self {
        case .listen: return "house"
        case .discover: return "square.grid.2x2"
        case .radio: return "dot.radiowaves.left.and.right"
        case .library: return "music.note.house"
        case .search: return "magnifyingglass"
        }
    }

    static let initial: Self = .library
}

struct MusicHubView: View {
    static var tabBarHeight: Int {
        if #available(iOS 26, *) { return 78 }
        return 60
    }
    @Environment(\.bluefinConnect) private var connect
    @Environment(\.bluefinCategoryIsActive) private var active
    @EnvironmentObject private var store: LibraryStore
    @State private var destination = MusicDestination.initial
    @State private var query = ""
    @State private var searching = false
    @State private var showingServices = false
    #if os(iOS)
    @FocusState private var searchFocused: Bool
    #endif
    var openSearch: (() -> Void)? = nil
    var openSettings: (() -> Void)? = nil
    var bottomAccessoryHeight: CGFloat
    private let catalog: CatalogActions?
    private let closeLibrary: (() -> Void)?

    init(catalog: CatalogActions? = nil, openSearch: (() -> Void)? = nil, openSettings: (() -> Void)? = nil, startInLibrary: Bool = false, startInServices: Bool = false, bottomAccessoryHeight: CGFloat = 0, closeLibrary: (() -> Void)? = nil) {
        self.catalog = catalog
        self.closeLibrary = closeLibrary
        self.openSearch = openSearch
        self.openSettings = openSettings
        self.bottomAccessoryHeight = max(0, bottomAccessoryHeight)
        _destination = State(initialValue: startInLibrary ? .library : .initial)
        _showingServices = State(initialValue: startInServices)
    }

    var body: some View {
        #if os(iOS)
        musicNavigation
            .safeAreaInset(edge: .bottom, spacing: 0) {
                if catalog == nil {
                    VStack(spacing: 0) {
                        Color.clear.frame(height: bottomAccessoryHeight).allowsHitTesting(false)
                        MusicSectionBar(selection: Binding(get: { destination }, set: select))
                            .frame(height: CGFloat(Self.tabBarHeight))
                            .accessibilityIdentifier("musicSource")
                    }
                }
            }
        #else
        musicContent
        #endif
    }

    #if os(iOS)
    // Keep tabs and the measured player inset outside pushed destinations.
    // Selecting another tab starts at its root even from an album or playlist.
    @ViewBuilder private var musicNavigation: some View {
        if let closeLibrary {
            BluefinNavigation {
                musicContent.toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Done", action: closeLibrary)
                    }
                }
            }.id(destination)
        } else if let catalog {
            musicContent.safeAreaInset(edge: .top, spacing: 0) {
                CatalogHeader(actions: catalog) {
                    Menu {
                        ForEach(MusicDestination.allCases) { option in
                            Button { select(option) } label: {
                                Label(option.rawValue, systemImage: destination == option && !showingServices ? "checkmark" : option.symbol)
                            }.accessibilityIdentifier("musicTab_" + option.id)
                        }
                        Divider()
                        Button {
                            searching = false
                            showingServices.toggle()
                        } label: {
                            Label(showingServices ? "Back to Music" : "Music services",
                                  systemImage: showingServices ? "chevron.left" : "person.crop.circle")
                        }.accessibilityIdentifier("musicServices")
                    } label: {
                        ViewThatFits(in: .horizontal) {
                            HStack(spacing: 5) {
                                Text(showingServices ? "Services" : destination.rawValue)
                                    .font(.headline).lineLimit(1)
                                Image(systemName: "chevron.down").font(.caption.bold())
                            }.padding(.horizontal, 12)
                            Image(systemName: "music.note.list").dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                        }.frame(minWidth: 44, minHeight: 44)
                    }
                    .accessibilityLabel("Music sections")
                    .accessibilityValue(showingServices ? "Music services" : destination.rawValue)
                    .accessibilityIdentifier("musicSource")
                    .modifier(BluefinGlassSurface(overArtwork: true))
                }
            }
        } else { musicContent }
    }
    #endif

    private var musicContent: some View {
        pageContent
        .modifier(MusicSearchPull(enabled: !searching && !showingServices, reveal: { searching = true }))
        .safeAreaInset(edge: .top, spacing: 0) {
            #if os(tvOS)
            HStack(spacing: BluefinTVLayout.controlSpacing) {
                musicSectionPicker
                Spacer()
                Button { showingServices.toggle() } label: {
                    Label(showingServices ? "Back to Music" : "Music services", systemImage: showingServices ? "chevron.left" : "person.crop.circle")
                }
                .bluefinActionStyle()
                .accessibilityIdentifier("musicServices")
            }
            .padding(.horizontal, BluefinTVLayout.contentInset)
            .padding(.vertical, 8)
            .background(BluefinStyle.background)
            .focusSection()
            #else
            #if os(iOS)
            if searching {
                HStack(spacing: 10) {
                    Label {
                        TextField("Search music", text: $query)
                            .focused($searchFocused)
                            .submitLabel(.search)
                            .accessibilityIdentifier("musicSearchField")
                    } icon: { Image(systemName: "magnifyingglass").accessibilityHidden(true) }
                    .padding(10)
                    .modifier(BluefinGlassSurface())
                    Button("Done") { closeSearch() }
                        .accessibilityIdentifier("dismissMusicSearch")
                }
                .onAppear { searchFocused = destination == .search }
                .padding(.horizontal, 16).padding(.vertical, 6)
            }
            #else
            musicSectionPicker.frame(maxWidth: 560)
                .frame(maxWidth: .infinity)
                .padding(.horizontal, 20).padding(.vertical, 8)
            #endif
            #endif
        }
        #if os(iOS)
        .navigationTitle(showingServices ? "Music Services" : destination.rawValue)
        #elseif !os(tvOS)
        .navigationTitle("Music")
        #endif
        .modifier(MusicNavigationTitle(large: false))
        #if !os(tvOS)
        .toolbar {
            if catalog == nil {
                ToolbarItem(placement: .primaryAction) {
                    Button { showingServices.toggle() } label: {
                        Label(showingServices ? "Back to Music" : "Music services", systemImage: showingServices ? "chevron.left" : "person.crop.circle")
                    }.accessibilityIdentifier("musicServices")
                }
                if connect != nil || openSearch != nil || openSettings != nil {
                    ToolbarItem(placement: .automatic) {
                        Menu {
                            if let connect {
                                Button(action: connect) { Label("bluefin Connect", systemImage: "qrcode") }
                                    .accessibilityIdentifier("musicBluefinConnect")
                            }
                            if let openSearch {
                                Button(action: openSearch) { Label("Search all media", systemImage: "magnifyingglass") }
                            }
                            if let openSettings {
                                Button(action: openSettings) { Label("Settings", systemImage: "gearshape") }
                            }
                        } label: { Label("More music options", systemImage: "ellipsis") }
                    }
                }
            }
        }
        #endif
        .onChange(of: active) { if !$0 { showingServices = false } }
        .onChange(of: store.accountContext) { _ in
            query = ""
            select(.initial)
        }
        #if !os(iOS) && !os(tvOS)
        .searchable(text: $query, prompt: "Search music")
        #endif
    }

    @ViewBuilder private var pageContent: some View {
        #if os(tvOS)
        if destination == .listen { content }
        else { content.searchable(text: $query, prompt: "Search music") }
        #else
        content
        #endif
    }

    @ViewBuilder private var musicSectionPicker: some View {
        #if os(tvOS)
        HStack(spacing: 12) {
            ForEach(MusicDestination.allCases) { option in
                Button {
                    select(option)
                } label: {
                    Text(option.rawValue).lineLimit(1).fixedSize(horizontal: true, vertical: false)
                }
                .bluefinTVChoice(selected: destination == option)
            }
        }
        .accessibilityIdentifier("musicSource")
        #else
        Picker("Music section", selection: Binding(get: { destination }, set: select)) {
            ForEach(MusicDestination.allCases) { destination in
                Text(destination.rawValue).tag(destination)
            }
        }
        .pickerStyle(.segmented)
        .accessibilityIdentifier("musicSource")
        #endif
    }

    @ViewBuilder private var content: some View {
        if showingServices {
            MusicServicesView()
        } else {
            switch destination {
            case .listen:
                if query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    MusicHomeView(showLibrary: { select(.library) },
                                  showSearch: { select(.search) })
                        .id(store.accountContext)
                } else {
                    MusicSearchView(query: query)
                }
            case .discover:
                #if os(iOS)
                if query.isEmpty { MusicNewView() } else { MusicSearchView(query: query) }
                #else
                AppleMusicView(preferredSource: .catalog, hubQuery: query)
                #endif
            case .radio:
                if query.isEmpty { MusicRadioView() } else { MusicSearchView(query: query) }
            case .library:
                if query.isEmpty { UnifiedMusicLibraryHomeView() }
                else { UnifiedMusicLibraryView(query: $query) }
            case .search: MusicSearchView(query: query)
            }
        }
    }


    private func select(_ selection: MusicDestination) {
        showingServices = false
        if destination != selection { query = "" }
        destination = selection
        searching = selection == .search
        #if os(iOS)
        searchFocused = searching
        #endif
    }

    #if os(iOS)
    private func closeSearch() {
        searchFocused = false
        searching = false
        query = ""
    }
    #endif
}

#if os(iOS)
/// A native tab bar keeps familiar Music navigation, selection semantics and
/// accessibility behavior while the existing navigation stack owns playback.
private struct MusicSectionBar: UIViewRepresentable {
    @Binding var selection: MusicDestination

    func makeUIView(context: Context) -> UITabBar {
        let bar = UITabBar()
        bar.items = MusicDestination.allCases.enumerated().map { index, destination in
            let item = UITabBarItem(title: destination.rawValue, image: UIImage(systemName: destination.symbol), tag: index)
            item.accessibilityIdentifier = "musicTab_" + destination.id
            return item
        }
        bar.delegate = context.coordinator
        bar.tintColor = UIColor(BluefinStyle.accent)
        return bar
    }

    func updateUIView(_ bar: UITabBar, context: Context) {
        context.coordinator.selection = $selection
        let index = MusicDestination.allCases.firstIndex(of: selection) ?? 0
        bar.selectedItem = bar.items?[index]
    }

    func makeCoordinator() -> Coordinator { Coordinator(selection: $selection) }

    final class Coordinator: NSObject, UITabBarDelegate {
        var selection: Binding<MusicDestination>
        init(selection: Binding<MusicDestination>) { self.selection = selection }
        func tabBar(_ tabBar: UITabBar, didSelect item: UITabBarItem) {
            guard MusicDestination.allCases.indices.contains(item.tag) else { return }
            selection.wrappedValue = MusicDestination.allCases[item.tag]
        }
    }
}
#endif

private struct MusicSearchPull: ViewModifier {
    let enabled: Bool
    let reveal: () -> Void

    @ViewBuilder func body(content: Content) -> some View {
        #if os(iOS)
        if #available(iOS 18.0, *) {
            content
                .scrollBounceBehavior(.always, axes: .vertical)
                .onScrollGeometryChange(for: Bool.self) { geometry in
                    geometry.contentOffset.y + geometry.contentInsets.top < -48
                } action: { _, pulled in
                    if enabled && pulled { reveal() }
                }
        } else {
            content.simultaneousGesture(DragGesture(minimumDistance: 48).onEnded { drag in
                if enabled && drag.translation.height > max(48, abs(drag.translation.width)) { reveal() }
            })
        }
        #else
        content
        #endif
    }
}

/// Display adapters keep authorized native MusicKit items in memory only.
struct MusicNativeEntry: Identifiable {
    let id: String
    let kind: String
    let title: String
    let subtitle: String
    let action: UnifiedMusicAction
    var addedAt: Date?
    var playedAt: Date?
    var played = false
    var favorite = false
    var year: Int?
    var genres: [String] = []
    var officialArtwork: MusicKit.Artwork? {
        switch action {
        case .song(let song): return song.artwork
        case .album(let album): return album.artwork
        case .playlist(let playlist): return playlist.artwork
        case .artist(let artist): return artist.artwork
        default: return nil
        }
    }
    static func library(_ item: MediaItem) -> Self {
        let kind = ["Audio": "track", "MusicAlbum": "album", "Playlist": "playlist", "MusicArtist": "artist"][item.Type ?? ""] ?? "track"
        let catalog = (item.ProviderIds ?? [:]).first {
            ["applemusic", "applemusiccatalog"].contains($0.key.lowercased()) && UnifiedMusicLibraryModel.numericID($0.value)
        }?.value
        return Self(id: kind + ":" + (catalog.map { "apple:\($0)" } ?? "library:\(item.Id)"), kind: kind,
                    title: item.title, subtitle: item.subtitle, action: .library(item),
                    addedAt: date(item.DateCreated), playedAt: date(item.UserData?.LastPlayedDate),
                    played: item.UserData?.Played == true || item.UserData?.LastPlayedDate != nil,
                    favorite: item.UserData?.IsFavorite == true, year: item.ProductionYear, genres: item.Genres ?? [])
    }
    static func date(_ value: String?) -> Date? {
        guard let value else { return nil }
        return (try? Date.ISO8601FormatStyle().parse(value)) ??
            (try? Date.ISO8601FormatStyle(includingFractionalSeconds: true).parse(value))
    }
    @MainActor static func deviceItems(_ device: DeviceMusicLibrary) -> [Self] {
        (device.catalog?.items ?? []).prefix(12).map {
            Self(id: "track:file:" + $0.id, kind: "track", title: $0.title, subtitle: "On this device",
                action: .device($0), addedAt: Date(timeIntervalSince1970: Double($0.importedAtUnixMs) / 1000))
        }
    }
    static func merged(_ rows: [Self]) -> [Self] {
        var result: [MusicNativeEntry] = [], positions: [String: Int] = [:]
        for row in rows {
            if let index = positions[row.id] {
                result[index].favorite = result[index].favorite || row.favorite
                result[index].played = result[index].played || row.played
                if let date = row.playedAt, date > (result[index].playedAt ?? .distantPast) { result[index].playedAt = date }
                if let date = row.addedAt, date > (result[index].addedAt ?? .distantPast) { result[index].addedAt = date }
            } else { positions[row.id] = result.count; result.append(row) }
        }
        return result
    }
    static func appleID(_ url: URL?, kind: String, fallback: MusicItemID) -> String {
        let catalog = UnifiedMusicLibraryModel.appleIdentity(url, kind: kind).first?.id
        return kind + ":apple:" + (catalog ?? "library:" + fallback.rawValue)
    }
}

@MainActor final class MusicNativeAppleShelf: ObservableObject {
    @Published private(set) var entries: [MusicNativeEntry] = []
    private var loadedEpoch: UUID?
    private var loadingEpoch: UUID?
    func current(_ model: AppleMusicConnection) -> [MusicNativeEntry] {
        guard let loadedEpoch, model.contentIsCurrent(loadedEpoch) else { return [] }
        return entries
    }
    func load(_ model: AppleMusicConnection, force: Bool = false) async {
        let epoch = model.contentEpoch
        guard model.contentIsCurrent(epoch), MusicAuthorization.currentStatus == .authorized else {
            entries = []; loadedEpoch = nil; return
        }
        guard loadingEpoch != epoch, force || loadedEpoch != epoch else { return }
        loadingEpoch = epoch
        defer { if loadingEpoch == epoch { loadingEpoch = nil } }
        do {
            var albums = MusicLibraryRequest<MusicKit.Album>(); albums.limit = 16
            albums.sort(by: \.libraryAddedDate, ascending: false)
            var songs = MusicLibraryRequest<MusicKit.Song>(); songs.limit = 12
            songs.sort(by: \.lastPlayedDate, ascending: false)
            var playlists = MusicLibraryRequest<MusicKit.Playlist>(); playlists.limit = 12
            let albumPage = try await albums.response().items
            let songPage = try await songs.response().items
            let playlistPage = try await playlists.response().items
            try Task.checkCancellation()
            guard model.contentIsCurrent(epoch), MusicAuthorization.currentStatus == .authorized else { return }
            var next = albumPage.map { album in
                MusicNativeEntry(id: MusicNativeEntry.appleID(album.url, kind: "album", fallback: album.id), kind: "album",
                    title: album.title, subtitle: album.artistName, action: .album(album),
                    addedAt: album.libraryAddedDate, playedAt: album.lastPlayedDate, played: album.lastPlayedDate != nil,
                    year: album.releaseDate.map { Calendar.current.component(.year, from: $0) }, genres: album.genreNames)
            }
            next += songPage.map { song in
                MusicNativeEntry(id: MusicNativeEntry.appleID(song.url, kind: "track", fallback: song.id), kind: "track",
                    title: song.title, subtitle: song.artistName, action: .song(song),
                    addedAt: song.libraryAddedDate, playedAt: song.lastPlayedDate, played: song.lastPlayedDate != nil,
                    year: song.releaseDate.map { Calendar.current.component(.year, from: $0) }, genres: song.genreNames)
            }
            next += playlistPage.map { playlist in
                MusicNativeEntry(id: "playlist:apple:" + playlist.id.rawValue, kind: "playlist",
                    title: playlist.name, subtitle: playlist.curatorName ?? "Playlist", action: .playlist(playlist),
                    addedAt: playlist.libraryAddedDate)
            }
            entries = next; loadedEpoch = epoch
        } catch { /* Retain this account's already displayed native items on a transient failure. */ }
    }
}

#if os(iOS)
struct MusicHomeView: View {
    let showLibrary: () -> Void
    let showSearch: () -> Void
    var body: some View { MusicNativeFeed(isNew: false, showLibrary: showLibrary, showSearch: showSearch) }
}
struct MusicNewView: View {
    var body: some View { MusicNativeFeed(isNew: true) }
}

private struct MusicNativeFeed: View {
    @EnvironmentObject private var store: LibraryStore
    let isNew: Bool
    var showLibrary: (() -> Void)? = nil
    var showSearch: (() -> Void)? = nil
    var body: some View {
        MusicNativeFeedContent(apple: store.appleMusic, device: store.deviceMusic,
            isNew: isNew, showLibrary: showLibrary, showSearch: showSearch)
            .id(store.accountContext)
    }
}

private struct MusicNativeFeedContent: View {
    @EnvironmentObject private var store: LibraryStore
    @ObservedObject var apple: AppleMusicConnection
    @ObservedObject var device: DeviceMusicLibrary
    @StateObject private var native = MusicNativeAppleShelf()
    @StateObject private var added = MusicLibraryModel()
    @StateObject private var played = MusicLibraryModel()
    @StateObject private var favorites = MusicLibraryModel()
    @StateObject private var playlists = MusicLibraryModel()
    @StateObject private var releases = MusicLibraryModel()
    @State private var loadedAccount: UUID?
    let isNew: Bool
    var showLibrary: (() -> Void)? = nil
    var showSearch: (() -> Void)? = nil

    private var recommended: [MusicNativeEntry] {
        store.home.recommendations.flatMap(\.items).filter {
            ["Audio", "MusicAlbum", "MusicArtist", "Playlist"].contains($0.Type ?? "")
        }.map(MusicNativeEntry.library)
    }
    var body: some View {
        let recommended = self.recommended
        let rows = (added.items + releases.items + played.items + favorites.items + playlists.items).map(MusicNativeEntry.library)
        let entries = MusicNativeEntry.merged(native.current(apple) + rows + MusicNativeEntry.deviceItems(device) + recommended)
        let ids = Set(recommended.map(\.id))
        let picks = entries.filter { ids.contains($0.id) }
        let hero = Array((picks.isEmpty ? entries.filter { $0.kind != "artist" } : picks).prefix(6))
        let heroIDs = Set(hero.map(\.id))
        let recent = entries.filter { $0.addedAt != nil && !heroIDs.contains($0.id) }
            .sorted { ($0.addedAt ?? .distantPast) > ($1.addedAt ?? .distantPast) }
        let history = entries.filter(\.played).sorted { ($0.playedAt ?? .distantPast) > ($1.playedAt ?? .distantPast) }
        let year = Calendar.current.component(.year, from: Date())
        let newReleases = entries.filter { $0.kind == "album" && $0.year == year }
        let genres = Array(Set(entries.flatMap(\.genres)).sorted().prefix(6))
        GeometryReader { viewport in
            List {
                if !hero.isEmpty {
                    rail(isNew ? "Explore Your Music" : recommended.isEmpty ? "Your Music" : "Top Picks for You",
                         items: hero, width: viewport.size.width, style: isNew ? .editorial : .portrait)
                }
                if !history.isEmpty && !isNew { rail("Recently Played", items: history, width: viewport.size.width) }
                if !newReleases.isEmpty { rail("New Releases in Your Library", items: newReleases, width: viewport.size.width) }
                if !recent.isEmpty { rail("Recently Added", items: recent, width: viewport.size.width) }
                let starred = entries.filter(\.favorite)
                if !starred.isEmpty { rail("Your Favorites", items: starred, width: viewport.size.width) }
                if !genres.isEmpty { genreShelf(width: viewport.size.width, genres: genres, entries: entries) }
                let lists = entries.filter { $0.kind == "playlist" }
                if !lists.isEmpty { rail("Your Playlists", items: lists, width: viewport.size.width) }
                if !store.preview && isNew {
                    Section { FreeLibraryShelves(scope: .music) }
                        .listRowInsets(EdgeInsets()).listRowBackground(Color.clear)
                }
                if store.preview { PreloadedSampleShelf(scope: .music) }
                sourceLinks
                if added.loading && entries.isEmpty {
                    ProgressView("Loading music").frame(maxWidth: .infinity).padding(24)
                        .listRowBackground(Color.clear).listRowSeparator(.hidden)
                }
                if added.problem != nil {
                    Button { Task { await load(force: true) } } label: {
                        Label("Try loading your music again", systemImage: "arrow.clockwise")
                    }.listRowBackground(Color.clear)
                }
            }
            .listStyle(.plain).scrollContentBackground(.hidden)
            .environment(\.defaultMinListRowHeight, 0)
            .background(Color(uiColor: .systemBackground))
        }
        .background(Color(uiColor: .systemBackground))
        .task(id: store.accountContext) { await load() }
        .task(id: apple.contentEpoch) { await native.load(apple) }
        .onChange(of: apple.connected) { connected in
            Task { await native.load(apple, force: connected) }
        }
        .bluefinRefresh { await load(force: true); await native.load(apple, force: true) }
    }
    private func rail(_ title: String, items: [MusicNativeEntry], width: CGFloat,
                      style: MusicNativeRail.Style = .square) -> some View {
        MusicNativeRail(apple: apple, title: title, items: items, viewportWidth: width, style: style)
            .listRowInsets(EdgeInsets(top: 8, leading: 0, bottom: 20, trailing: 0))
            .listRowSeparator(.hidden).listRowBackground(Color.clear)
    }
    private var sourceLinks: some View {
        Section {
            if let showLibrary { Button(action: showLibrary) { Label("Your library", systemImage: "music.note.list") } }
            if let showSearch { Button(action: showSearch) { Label("Search music", systemImage: "magnifyingglass") } }
            if !store.preview {
                ConnectAppleMusicButton(apple: apple)
                NavigationLink(destination: MusicServicesView()) {
                    Label("Connect & Import Music", systemImage: "person.crop.circle.badge.plus")
                }
                NavigationLink(destination: DeviceVideoLibraryView(kind: .musicVideo)) {
                    Label("Music videos in Files", systemImage: "music.note.tv")
                }
            }
        }.listRowBackground(Color.clear)
    }
    private func genreShelf(width: CGFloat, genres: [String], entries: [MusicNativeEntry]) -> some View {
        VStack(alignment: .leading, spacing: 13) {
            Text("Explore Your Genres").font(.title2.bold()).padding(.horizontal, 20).accessibilityAddTraits(.isHeader)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: 12) {
                    ForEach(genres, id: \.self) { genre in
                        NavigationLink(destination: MusicNativeGenreView(apple: apple, genre: genre,
                            items: entries.filter { $0.genres.contains(genre) })) {
                            Text(genre).font(.title3.bold()).frame(width: min(280, width * 0.60), height: 110)
                                .background(.secondary.opacity(0.12), in: RoundedRectangle(cornerRadius: 12))
                        }.buttonStyle(.plain)
                    }
                }.padding(.horizontal, 20)
            }
        }.listRowInsets(EdgeInsets(top: 8, leading: 0, bottom: 20, trailing: 0))
            .listRowSeparator(.hidden).listRowBackground(Color.clear)
    }
    private func load(force: Bool = false) async {
        guard force || loadedAccount != store.accountContext else { return }
        let account = store.accountContext
        guard store.signedIn || store.preview else { return }
        async let recent: Void = added.load(store: store, type: "MusicAlbum", parent: nil, sort: .added, limit: 16)
        async let newest: Void = releases.load(store: store, type: "MusicAlbum", parent: nil, sort: .year, limit: 12)
        async let lists: Void = playlists.load(store: store, type: "Playlist", parent: nil, limit: 12)
        async let listened: Void = played.load(store: store, type: "Audio", parent: nil, sort: .played, limit: 12)
        async let starred: Void = favorites.load(store: store, type: "MusicAlbum", parent: nil, favorites: true, limit: 12)
        _ = await (recent, newest, lists, listened, starred)
        if !Task.isCancelled && store.accountContext == account { loadedAccount = account }
    }
}

private struct MusicNativeGenreView: View {
    @ObservedObject var apple: AppleMusicConnection
    let genre: String
    let items: [MusicNativeEntry]
    var body: some View {
        GeometryReader { viewport in
            ScrollView { MusicNativeRail(apple: apple, title: genre, items: items, viewportWidth: viewport.size.width).padding(.vertical) }
        }.navigationTitle(genre).background(Color(uiColor: .systemBackground))
    }
}

struct MusicNativeRail: View {
    enum Style: Equatable { case square, portrait, editorial }
    @EnvironmentObject private var store: LibraryStore
    @ObservedObject var apple: AppleMusicConnection
    let title: String
    let items: [MusicNativeEntry]
    let viewportWidth: CGFloat
    var style: Style = .square
    private var width: CGFloat {
        min(style == .square ? 230 : 440, viewportWidth * (style == .square ? 0.395 : style == .portrait ? 0.60 : 0.82))
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 13) {
            Text(title).font(.title2.bold()).padding(.horizontal, 20).accessibilityAddTraits(.isHeader)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: 12) {
                    ForEach(Array(items.prefix(12))) { item in MusicNativeCard(apple: apple, item: item, width: width, style: style) }
                }.padding(.horizontal, 20).modifier(MusicNativeSnap())
            }.modifier(MusicNativePaging())
        }
    }
}

struct MusicNativeCard: View {
    @EnvironmentObject private var store: LibraryStore
    @ObservedObject var apple: AppleMusicConnection
    let item: MusicNativeEntry
    let width: CGFloat
    var style: MusicNativeRail.Style = .square
    @ViewBuilder var body: some View {
        switch item.action {
        case .song(let song):
            Button { apple.play(song, source: .library) } label: { card(item) }
                .buttonStyle(.plain).disabled(!apple.canPlay(from: .library) || song.playParameters == nil || apple.changingPlayback)
        case .device(let track):
            Button { store.deviceMusic.play(track.id, store: store) } label: { card(item) }
                .buttonStyle(.plain).disabled(store.startingPlayback)
        case .library(let media):
            if media.Type == "Audio" {
                Button { Task { await store.playMusic([media]) } } label: { card(item) }
                    .buttonStyle(.plain).disabled(store.startingPlayback)
            } else {
                NavigationLink(destination: MusicCollection(title: media.title,
                    type: media.Type == "MusicArtist" ? "MusicAlbum" : "Audio", parent: media)) { card(item) }.buttonStyle(.plain)
            }
        case .album, .artist, .playlist:
            NavigationLink(destination: AppleMusicUnifiedDestination(model: apple, item: item.action, epoch: apple.contentEpoch)) {
                card(item)
            }.buttonStyle(.plain)
        }
    }
    @ViewBuilder private func artwork(_ item: MusicNativeEntry) -> some View {
        if let artwork = item.officialArtwork {
            ArtworkImage(artwork, width: width, height: width * (style == .portrait ? 4.0 / 3 : style == .editorial ? 2.0 / 3 : 1))
        } else if case .library(let media) = item.action { Artwork(item: media) }
        else { Rectangle().fill(.secondary.opacity(0.12)).overlay(Image(systemName: "music.note").font(.largeTitle).foregroundStyle(.secondary)) }
    }
    private func card(_ item: MusicNativeEntry) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            if style == .editorial {
                Text("IN YOUR LIBRARY").font(.caption2.weight(.semibold)).foregroundStyle(.secondary).tracking(0.7)
                Text(item.title).font(.title3.weight(.semibold)).lineLimit(1)
                Text(item.subtitle).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
            }
            ZStack(alignment: .bottomLeading) {
                artwork(item)
                if style == .portrait {
                    LinearGradient(colors: [.clear, .black.opacity(0.2), .black.opacity(0.85)], startPoint: .center, endPoint: .bottom)
                    VStack(alignment: .leading, spacing: 5) {
                        Text(item.kind == "playlist" ? "PLAYLIST" : item.kind == "artist" ? "ARTIST" : "IN YOUR LIBRARY")
                            .font(.caption2.weight(.semibold)).tracking(0.7)
                        Text(item.title).font(.title2.bold()).lineLimit(2)
                        if !item.subtitle.isEmpty { Text(item.subtitle).font(.subheadline).lineLimit(1) }
                    }.foregroundStyle(.white).padding(16)
                }
            }.frame(width: width, height: width * (style == .portrait ? 4.0 / 3 : style == .editorial ? 2.0 / 3 : 1))
                .clipShape(RoundedRectangle(cornerRadius: style == .portrait ? 12 : 8, style: .continuous))
            if style == .square {
                Text(item.title).font(.subheadline.weight(.medium)).lineLimit(1).padding(.top, 3)
                Text(item.subtitle).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
            }
        }.frame(width: width, alignment: .leading).contentShape(Rectangle()).accessibilityElement(children: .combine)
    }
}
private struct MusicNativeSnap: ViewModifier {
    @ViewBuilder func body(content: Content) -> some View {
        if #available(iOS 17, *) { content.scrollTargetLayout() } else { content }
    }
}
private struct MusicNativePaging: ViewModifier {
    @ViewBuilder func body(content: Content) -> some View {
        if #available(iOS 17, *) { content.scrollTargetBehavior(.viewAligned) } else { content }
    }
}
#else
struct MusicHomeView: View {
    @EnvironmentObject private var store: LibraryStore
    @StateObject private var recent = MusicLibraryModel()
    let showLibrary: () -> Void
    let showSearch: () -> Void

    private var recommendations: [MediaItem] {
        var ids = Set<String>()
        return store.home.recommendations.flatMap(\.items).filter {
            ["Audio", "MusicAlbum", "MusicArtist", "Playlist"].contains($0.Type ?? "") && ids.insert($0.Id).inserted
        }
    }
    var body: some View {
        Group {
            #if os(tvOS)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: BluefinTVLayout.sectionSpacing) {
                    listenContent()
                }
                .padding(.horizontal, BluefinTVLayout.contentInset)
                .padding(.vertical, BluefinTVLayout.controlSpacing)
            }
            #else
            List { listenContent() }.listStyle(.plain)
            #endif
        }
        .bluefinScreenSurface()
        .task(id: store.accountContext) { await load() }
        .bluefinRefresh { await load() }
    }

    @ViewBuilder private func listenContent() -> some View {
        let personalMusic = !recommendations.isEmpty || !recent.items.isEmpty || !store.musicQueue.isEmpty ||
            store.deviceMusic.catalog?.items.isEmpty == false
        if store.musicQueue.indices.contains(store.musicIndex), store.playback?.item.Type != "Audio" {
            let index = store.musicIndex
            let song = store.musicQueue[index]
            Button {
                Task { await store.play(song, fromBeginning: true, queueIndex: index) }
            } label: {
                Label {
                    VStack(alignment: .leading, spacing: 3) {
                        Text("Resume queue").font(.headline)
                        Text(song.title).foregroundStyle(.secondary).lineLimit(1)
                    }
                } icon: { Image(systemName: "play.fill") }
            }
            .disabled(store.startingPlayback)
            .listRowBackground(BluefinStyle.listSurface)
        }
        if !store.preview { AppleMusicListenShelf(model: store.appleMusic) }
        if !personalMusic { freeMusic() }
        #if !os(tvOS)
        Section {
            Button(action: showLibrary) { Label("Your library", systemImage: "music.note.list") }
            if !store.preview {
                Button { store.deviceMusicVisible = true } label: {
                    Label("Music on this device", systemImage: "internaldrive")
                }
                NavigationLink(destination: DeviceVideoLibraryView(kind: .musicVideo)) {
                    Label("Music videos in Files", systemImage: "music.note.tv")
                }
            }
            Button(action: showSearch) { Label("Search music", systemImage: "magnifyingglass") }
        }.listRowBackground(BluefinStyle.listSurface)
        #endif
        let featured = recommendations.first ?? recent.items.first
        if let featured {
            Section {
                MusicFeaturedCard(item: featured, personalized: !recommendations.isEmpty)
            }.listRowBackground(BluefinStyle.listSurface)
        }
        let picks = recommendations.filter { $0.Id != featured?.Id }
        let albums = recent.items.filter { $0.Id != featured?.Id }
        if !picks.isEmpty { shelf("Picked for you", items: picks) }
        if !albums.isEmpty { shelf("Recently added", items: albums) }
        if personalMusic { freeMusic() }
        if recent.problem != nil {
            Button {
                Task { await load() }
            } label: {
                Label("Retry recently added albums", systemImage: "arrow.clockwise")
                    .font(.subheadline)
            }
            .listRowBackground(BluefinStyle.listSurface)
        }
    }

    @ViewBuilder private func freeMusic() -> some View {
        if !store.preview {
            Section { FreeLibraryShelves(scope: .music) }
                .listRowInsets(EdgeInsets()).listRowBackground(BluefinStyle.listSurface)
        }
        PreloadedSampleShelf(scope: .music)
    }

    private func shelf(_ title: String, items: [MediaItem]) -> some View {
        Section {
            MusicBrowseShelf(title: title, items: items)
                .listRowInsets(EdgeInsets())
        }.listRowBackground(BluefinStyle.listSurface)
    }

    private func load() async {
        guard store.signedIn else { return }
        await recent.load(store: store, type: "MusicAlbum", parent: nil, sort: .added, limit: 12)
    }
}

#endif

private struct MusicFeaturedCard: View {
    @EnvironmentObject private var store: LibraryStore
    let item: MediaItem
    let personalized: Bool
    var body: some View {
        Group {
            if item.Type == "Audio" {
                Button { Task { await store.playMusic([item]) } } label: { label }
                    .disabled(store.startingPlayback)
            } else {
                NavigationLink(destination: MusicCollection(title: item.title,
                    type: item.Type == "MusicArtist" ? "MusicAlbum" : "Audio", parent: item)) { label }
            }
        }.modifier(MusicContentLinkStyle())
    }
    private var label: some View {
        HStack(alignment: .center, spacing: 24) {
            MusicCover(item: item, radius: 16).frame(maxWidth: 250)
            VStack(alignment: .leading, spacing: 10) {
                Text(personalized ? "PICKED FOR YOU" : "RECENTLY ADDED")
                    .font(.caption.weight(.semibold)).tracking(1)
                Text(item.title).font(.title2.bold()).lineLimit(3)
                if !item.subtitle.isEmpty {
                    Text(item.subtitle).font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
                }
                Label(item.Type == "Audio" ? "Play" : "Listen", systemImage: "play.fill")
                    .font(.headline).padding(.top, 10)
            }.frame(maxWidth: .infinity, alignment: .leading)
        }.padding(20).background(BluefinStyle.secondaryBackground,
            in: RoundedRectangle(cornerRadius: 26, style: .continuous))
    }
}

struct MusicBrowseShelf: View {
    let title: String
    let items: [MediaItem]
    var circular = false
    private var shelfInset: CGFloat {
        #if os(tvOS)
        BluefinTVLayout.contentInset
        #else
        20
        #endif
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(title).font(.title2.bold()).padding(.horizontal, shelfInset).accessibilityAddTraits(.isHeader)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: 18) {
                    ForEach(Array(items.prefix(16))) { item in
                        if item.Type == "Audio" {
                            MusicShelfTrack(item: item, items: items).frame(width: cardWidth)
                        } else {
                            NavigationLink(destination: MusicCollection(title: item.title,
                                type: item.Type == "MusicArtist" ? "MusicAlbum" : "Audio", parent: item)) {
                                VStack(alignment: .leading, spacing: 10) {
                                    MusicCover(item: item, radius: circular ? cardWidth / 2 : 12)
                                    Text(item.title).font(.body.weight(.medium)).lineLimit(2)
                                    if !item.subtitle.isEmpty { Text(item.subtitle).font(.caption).foregroundStyle(.secondary).lineLimit(1) }
                                }.frame(width: cardWidth).accessibilityElement(children: .combine)
                            }.modifier(MusicContentLinkStyle())
                        }
                    }
                }.padding(.horizontal, shelfInset)
                #if os(tvOS)
                .padding(.vertical, 18).focusSection()
                #else
                .padding(.vertical, 8)
                #endif
            }
        }
    }
    private var cardWidth: CGFloat {
        #if os(tvOS)
        260
        #else
        168
        #endif
    }
}

private struct MusicShelfTrack: View {
    @EnvironmentObject private var store: LibraryStore
    let item: MediaItem
    let items: [MediaItem]
    var body: some View {
        Button {
            let tracks = items.filter { $0.Type == "Audio" }
            Task { await store.playMusic(tracks, at: tracks.firstIndex(where: { $0.Id == item.Id }) ?? 0) }
        } label: { MusicShelfCard(item: item) }
        .modifier(MusicContentLinkStyle()).disabled(store.startingPlayback)
    }
}

struct MusicSearchView: View {
    @EnvironmentObject private var store: LibraryStore
    let query: String
    var body: some View {
        Group {
            if !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                UnifiedSearchResults(query: query, initialScope: .music)
            } else if store.signedIn || store.preview {
                MusicGenreBrowser(showKinds: true)
            } else {
                List {
                    Label("Search for an artist, album or song", systemImage: "magnifyingglass")
                        .foregroundStyle(.secondary)
                }.bluefinScreenSurface()
            }
        }
    }
}

struct MusicGenreBrowser: View {
    var showKinds = false
    @EnvironmentObject private var store: LibraryStore
    @StateObject private var albums = MusicLibraryModel()
    private var genres: [String] {
        Array(Set(albums.items.flatMap { $0.Genres ?? [] }.filter { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty })).sorted {
            $0.localizedStandardCompare($1) == .orderedAscending
        }
    }
    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 20) {
                Text(showKinds ? "Browse your music" : "Genres").font(.title2.bold())
                    .accessibilityAddTraits(.isHeader)
                LazyVGrid(columns: columns, spacing: 16) {
                    ForEach(Array(genres.enumerated()), id: \.element) { index, genre in
                        NavigationLink(destination: MusicCollection(title: genre, type: "MusicAlbum", genre: genre)) {
                            MusicBrowseTile(title: genre, symbol: "music.note",
                                item: albums.items.first { $0.Genres?.contains(genre) == true }, tint: index)
                        }.modifier(MusicContentLinkStyle())
                    }
                    if showKinds {
                        kind("Songs", type: "Audio", symbol: "music.note", tint: 0)
                        kind("Albums", type: "MusicAlbum", symbol: "square.stack", tint: 1)
                        kind("Artists", type: "MusicArtist", symbol: "music.mic", tint: 2)
                        kind("Playlists", type: "Playlist", symbol: "music.note.list", tint: 3)
                        NavigationLink(destination: MusicCollection(title: "Favorite songs", initialFavorites: true)) {
                            MusicBrowseTile(title: "Favorites", symbol: "star.fill", tint: 4)
                        }.modifier(MusicContentLinkStyle())
                        NavigationLink(destination: MusicCollection(title: "Recently added", type: "MusicAlbum", initialSort: .added)) {
                            MusicBrowseTile(title: "Recently added", symbol: "clock", tint: 5)
                        }.modifier(MusicContentLinkStyle())
                    }

                }
                if albums.loading { ProgressView("Loading genres") }
                if let failure = albums.problem {
                    Text(failure).foregroundStyle(.secondary)
                    Button("Try again") { Task { await load() } }
                } else if genres.isEmpty && !albums.loading && !showKinds {
                    MusicEmptyState(title: "No genres yet", message: "Genre names from your album metadata appear here.")
                }
            }.padding(20).frame(maxWidth: BluefinStyle.contentWidth).frame(maxWidth: .infinity)
        }
        .background(BluefinBackground())
        .task(id: store.accountContext) { await load() }
    }
    private var columns: [GridItem] {
        #if os(tvOS)
        [GridItem(.adaptive(minimum: 320), spacing: 20)]
        #else
        [GridItem(.adaptive(minimum: 145), spacing: 16)]
        #endif
    }
    private func load() async { await albums.load(store: store, type: "MusicAlbum", parent: nil, sort: .added) }
    private func kind(_ title: String, type: String, symbol: String, tint: Int) -> some View {
        NavigationLink(destination: MusicCollection(title: title, type: type)) {
            MusicBrowseTile(title: title, symbol: symbol, tint: tint)
        }.modifier(MusicContentLinkStyle())
    }
}

private struct MusicBrowseTile: View {
    let title: String
    let symbol: String
    var item: MediaItem?
    let tint: Int
    var body: some View {
        ZStack(alignment: .bottomLeading) {
            BluefinStyle.deepNavy
            BluefinStyle.brand.opacity(0.16 + Double(tint % 6) * 0.065)
            HStack {
                Spacer(minLength: 34)
                if let item {
                    MusicCover(item: item, radius: 8).frame(width: 104, height: 104)
                        .rotationEffect(.degrees(12)).offset(x: 16, y: 12).opacity(0.72)
                } else {
                    Image(systemName: symbol).font(.system(size: 70, weight: .light))
                        .foregroundStyle(BluefinStyle.moonSilver.opacity(0.24)).padding(.trailing, 12)
                }
            }
            LinearGradient(colors: [.clear, BluefinStyle.deepNavy.opacity(0.38)], startPoint: .top, endPoint: .bottom)
            Text(title).font(.title3.bold()).foregroundStyle(BluefinStyle.moonSilver).lineLimit(2).padding(16)
        }
        .frame(height: 140).clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
        .accessibilityElement(children: .ignore).accessibilityLabel(title)
    }
}

#if os(iOS)
import MusicKit

/// The Music tab owns its navigation title; search keeps the input below it.
struct MusicSearchTab: View {
    @EnvironmentObject private var store: LibraryStore
    @StateObject private var albums = MusicLibraryModel()
    @State private var query = ""
    @State private var editing = false
    @State private var source = SearchSource.library
    @State private var recentQueries: [String] = []
    @FocusState private var focused: Bool

    private enum SearchSource: String, CaseIterable, Identifiable {
        case library = "Your Library", appleMusic = "Apple Music"
        var id: String { rawValue }
    }
    private let fallbackGenres = ["Pop", "Hip-Hop", "Rock", "Dance", "R&B", "Jazz", "Classical", "Country", "Alternative", "Electronic"]
    private var term: String { query.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var genres: [String] {
        let available = Set(albums.items.flatMap { $0.Genres ?? [] }.filter { !$0.isEmpty })
        return available.isEmpty ? fallbackGenres : available.sorted { $0.localizedStandardCompare($1) == .orderedAscending }
    }

    var body: some View {
        Group {
            if !term.isEmpty {
                if source == .appleMusic {
                    AppleMusicView(preferredSource: .catalog, hubQuery: term)
                } else {
                    MusicSearchLibraryResults(query: term, selected: remember)
                }
            } else if editing {
                recentSearches
            } else {
                categories
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) { searchInput }
        .background(Color(uiColor: .systemBackground))
        .onChange(of: focused) { if $0 { editing = true } }
        .onChange(of: source) { _ in remember() }
        .onChange(of: store.accountContext) { _ in
            query = ""; recentQueries = []; editing = false; focused = false
        }
        .onDisappear { remember(); focused = false }
        .task(id: store.accountContext) {
            if store.signedIn || store.preview {
                await albums.load(store: store, type: "MusicAlbum", parent: nil, sort: .added)
            }
        }
        .accessibilityIdentifier("musicSearchTab")
    }

    private var searchInput: some View {
        VStack(spacing: 12) {
            HStack(spacing: 12) {
                HStack(spacing: 7) {
                    Image(systemName: "magnifyingglass").foregroundStyle(.secondary).accessibilityHidden(true)
                    TextField("Artists, Songs, Albums, and More", text: $query)
                        .focused($focused)
                        .submitLabel(.search)
                        .autocorrectionDisabled()
                        .onSubmit { remember(); focused = false }
                        .accessibilityIdentifier("musicSearchField")
                    if !query.isEmpty {
                        Button { query = ""; focused = true } label: {
                            Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary)
                        }
                        .accessibilityLabel("Clear search")
                        .accessibilityIdentifier("musicSearchClear")
                    }
                }
                .padding(.horizontal, 10).frame(minHeight: 38)
                .background(Color(uiColor: .tertiarySystemFill), in: RoundedRectangle(cornerRadius: 10))
                if editing {
                    Button("Cancel") {
                        remember(); query = ""; editing = false; focused = false
                    }
                    .accessibilityIdentifier("dismissMusicSearch")
                }
            }
            if editing || !term.isEmpty {
                Picker("Search in", selection: $source) {
                    ForEach(SearchSource.allCases) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.segmented)
                .accessibilityIdentifier("musicSearchScope")
            }
        }
        .padding(.horizontal, 20).padding(.top, 5).padding(.bottom, 12)
        .background(Color(uiColor: .systemBackground))
    }

    private var categories: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 16) {
                Text("Browse Categories").font(.title2.bold()).accessibilityAddTraits(.isHeader)
                LazyVGrid(columns: [GridItem(.flexible(), spacing: 12), GridItem(.flexible(), spacing: 12)], spacing: 12) {
                    ForEach(Array(genres.enumerated()), id: \.element) { index, genre in
                        if store.signedIn || store.preview {
                            NavigationLink(destination: MusicCollection(title: genre, type: "MusicAlbum", genre: genre)) {
                                categoryTile(genre, index: index)
                            }.buttonStyle(.plain)
                        } else {
                            Button {
                                source = .appleMusic; query = genre; editing = true
                            } label: { categoryTile(genre, index: index) }.buttonStyle(.plain)
                        }
                    }
                    NavigationLink(destination: MusicCategoryView(section: .songs)) {
                        MusicSearchCategoryTile(title: "Songs", symbol: "music.note", tint: 1)
                    }.buttonStyle(.plain)
                    NavigationLink(destination: MusicCategoryView(section: .albums)) {
                        MusicSearchCategoryTile(title: "Albums", symbol: "square.stack.fill", tint: 3)
                    }.buttonStyle(.plain)
                    NavigationLink(destination: MusicCategoryView(section: .artists)) {
                        MusicSearchCategoryTile(title: "Artists", symbol: "music.mic", tint: 5)
                    }.buttonStyle(.plain)
                    NavigationLink(destination: MusicCategoryView(section: .playlists)) {
                        MusicSearchCategoryTile(title: "Playlists", symbol: "music.note.list", tint: 0)
                    }.buttonStyle(.plain)
                }
            }.padding(.horizontal, 20).padding(.top, 7).padding(.bottom, 24)
        }
        .scrollDismissesKeyboard(.interactively)
        .accessibilityIdentifier("musicSearchCategories")
    }

    private func categoryTile(_ genre: String, index: Int) -> some View {
        MusicSearchCategoryTile(title: genre, symbol: "music.note", item: albums.items.first { $0.Genres?.contains(genre) == true }, tint: index)
            .accessibilityIdentifier("musicSearchCategory_" + genre)
    }

    private var recentSearches: some View {
        List {
            if !recentQueries.isEmpty {
                Section {
                    ForEach(recentQueries, id: \.self) { previous in
                        Button {
                            query = previous; focused = false
                        } label: {
                            Label(previous, systemImage: "clock").foregroundStyle(.primary)
                        }
                    }
                } header: {
                    HStack {
                        Text("Recent Searches").font(.title2.bold()).foregroundStyle(.primary)
                        Spacer()
                        Button("Clear") { recentQueries = [] }.font(.body)
                            .accessibilityIdentifier("musicSearchClearRecents")
                    }.textCase(nil)
                }
            } else {
                Text("Search for an artist, album, song, or playlist.")
                    .foregroundStyle(.secondary).listRowSeparator(.hidden)
            }
        }
        .listStyle(.plain)
        .scrollDismissesKeyboard(.interactively)
        .accessibilityIdentifier("musicSearchRecents")
    }

    private func remember() {
        guard !term.isEmpty else { return }
        recentQueries.removeAll { $0.localizedCaseInsensitiveCompare(term) == .orderedSame }
        recentQueries.insert(term, at: 0)
        recentQueries = Array(recentQueries.prefix(12))
    }
}

private struct MusicSearchCategoryTile: View {
    let title: String
    let symbol: String
    var item: MediaItem? = nil
    let tint: Int
    private let colors: [Color] = [Color(red: 0.83, green: 0.18, blue: 0.28), Color(red: 0.53, green: 0.25, blue: 0.72), Color(red: 0.15, green: 0.40, blue: 0.72), Color(red: 0.12, green: 0.54, blue: 0.50), Color(red: 0.78, green: 0.37, blue: 0.14), Color(red: 0.67, green: 0.25, blue: 0.49)]
    var body: some View {
        ZStack(alignment: .bottomLeading) {
            colors[tint % colors.count]
            if let item {
                GeometryReader { proxy in
                    Artwork(item: item).scaledToFill().frame(width: proxy.size.width, height: proxy.size.height).clipped()
                }
                .opacity(0.6)
                colors[tint % colors.count].opacity(0.32)
            } else {
                Image(systemName: symbol).font(.system(size: 78, weight: .bold))
                    .foregroundStyle(.white.opacity(0.15)).rotationEffect(.degrees(-12))
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .trailing).padding(.trailing, -10)
            }
            LinearGradient(colors: [.black.opacity(0.02), .black.opacity(0.45)], startPoint: .top, endPoint: .bottom)
            Text(title).font(.system(.title3, design: .default, weight: .bold))
                .foregroundStyle(.white).lineLimit(2).padding(12)
        }
        .frame(height: 112).clipShape(RoundedRectangle(cornerRadius: 9))
        .accessibilityElement(children: .ignore).accessibilityLabel(title)
    }
}

/// Search restores its query on appearance and pages the full connected catalog.
private struct MusicSearchLibraryResults: View {
    let query: String
    let selected: () -> Void
    @EnvironmentObject private var store: LibraryStore
    @StateObject private var model = UnifiedMusicLibraryModel.shared
    @StateObject private var server = UnifiedSearchModel()
    @State private var resultQuery = ""
    private var filters: UnifiedSearchFilters { .init(scope: .music, source: .library) }
    private var localItems: [UnifiedMusicEntity] {
        model.items.filter { entity in
            !store.canSearchLibrary || !entity.sources.contains { $0.provider == "personalLibrary" }
        }
    }
    private var serverIsCurrent: Bool {
        server.loadedQuery == query && server.loadedContext == store.accountContext
    }

    var body: some View {
        List {
            if model.searching || model.loading || resultQuery != query {
                ProgressView("Searching your library")
            }
            if resultQuery == query {
                if !localItems.isEmpty {
                    Group {
                        ForEach(localItems) { entity in
                            NavigationLink {
                                UnifiedMusicEntityView(model: model, entity: entity)
                            } label: { UnifiedMusicRow(model: model, entity: entity) }
                            .simultaneousGesture(TapGesture().onEnded { selected() })
                            .onAppear { Task { await model.loadMore(after: entity) } }
                        }
                    }
                }
                if model.hasMore {
                    Button("More library results") {
                        if let last = model.items.last { Task { await model.loadMore(after: last) } }
                    }
                }
            }
            if store.canSearchLibrary {
                if serverIsCurrent {
                    ForEach(server.orderedLanes, id: \.self) { lane in
                        if let page = server.laneModels[lane] {
                            SearchLaneRows(title: lane.title, model: page) { item in
                                serverRow(item)
                            }
                        }
                    }
                } else { ProgressView("Finding matches") }
            }
            if resultQuery == query && !model.loading && !model.searching && localItems.isEmpty &&
                (!store.canSearchLibrary || serverIsCurrent && !server.loading && server.isEmpty) {
                Text("No results in your library").foregroundStyle(.secondary)
                Text("Try another artist, album, song, or playlist.").font(.subheadline).foregroundStyle(.secondary)
            }
            if let problem = model.problem {
                Text(problem).foregroundStyle(.secondary)
                Button("Try again") { model.refresh() }
            }
        }
        .listStyle(.plain)
        .scrollDismissesKeyboard(.interactively)
        .task(id: store.accountContext) { model.bind(to: store); model.resumeRefresh() }
        .task(id: query + "\u{0}" + (model.revision ?? "")) {
            resultQuery = ""
            do {
                try await Task.sleep(nanoseconds: 250_000_000)
                try Task.checkCancellation()
                await model.search(query)
                try Task.checkCancellation()
                resultQuery = query
            } catch {}
        }
        .task(id: UnifiedSearchIdentity(query: query, filters: filters, account: store.accountContext)) {
            guard store.canSearchLibrary else { return }
            do {
                try await Task.sleep(nanoseconds: 250_000_000)
                try Task.checkCancellation()
                await server.load(query: query, store: store, filters: filters)
            } catch {}
        }
        .onDisappear { server.cancel(); model.pauseRefresh() }
        .accessibilityIdentifier("musicSearchLibraryResults")
    }

    @ViewBuilder private func serverRow(_ item: MediaItem) -> some View {
        if item.Type == "Audio" {
            Button {
                selected()
                Task { await store.playMusic([item]) }
            } label: { MusicRow(item: item) }.disabled(store.startingPlayback)
        } else {
            MediaCardLink(item: item, query: query) { MusicRow(item: item) }
                .simultaneousGesture(TapGesture().onEnded { selected() })
        }
    }
}
#endif
