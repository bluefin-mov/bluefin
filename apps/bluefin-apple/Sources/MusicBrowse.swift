import SwiftUI
#if os(iOS)
import UIKit
#endif

enum MusicDestination: String, CaseIterable, Identifiable {
    case listen = "Listen", discover = "Discover", library = "Library", search = "Search"
    var id: String { rawValue }

    var symbol: String {
        switch self {
        case .listen: return "house"
        case .discover: return "square.grid.2x2"
        case .library: return "music.note.list"
        case .search: return "magnifyingglass"
        }
    }

    static let initial: Self = .listen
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
    private let closeLibrary: (() -> Void)?

    init(openSearch: (() -> Void)? = nil, openSettings: (() -> Void)? = nil, startInLibrary: Bool = false, startInServices: Bool = false, bottomAccessoryHeight: CGFloat = 0, closeLibrary: (() -> Void)? = nil) {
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
                VStack(spacing: 0) {
                    Color.clear.frame(height: bottomAccessoryHeight).allowsHitTesting(false)
                    MusicSectionBar(selection: Binding(get: { destination }, set: select))
                        .frame(height: CGFloat(Self.tabBarHeight))
                        .accessibilityIdentifier("musicSource")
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
            Group {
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
                        .background(BluefinStyle.secondaryBackground, in: RoundedRectangle(cornerRadius: 12))
                        Button("Done") { closeSearch() }
                            .accessibilityIdentifier("dismissMusicSearch")
                    }
                    .onAppear { searchFocused = destination == .search }
                }
                #else
                musicSectionPicker
                #endif
            }
            .frame(maxWidth: 560)
            .frame(maxWidth: .infinity)
            .padding(.horizontal, 20)
            .padding(.vertical, 8)
            .background(BluefinStyle.background)
            #endif
        }
        #if os(iOS)
        .navigationTitle(showingServices ? "Music Services" : destination.rawValue)
        #elseif !os(tvOS)
        .navigationTitle("Music")
        #endif
        .modifier(MusicNavigationTitle(large: true))
        #if !os(tvOS)
        .toolbar {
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
            case .discover: AppleMusicView(preferredSource: .catalog, hubQuery: query)
            case .library:
                #if os(iOS)
                if query.isEmpty { UnifiedMusicLibraryHomeView() }
                else { UnifiedMusicLibraryView(query: $query) }
                #else
                UnifiedMusicLibraryView(query: $query)
                #endif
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
