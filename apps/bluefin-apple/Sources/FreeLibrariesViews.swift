import SwiftUI
import UIKit
import ImageIO

/// Device preferences deliberately outlive individual server sign-ins.
struct FreeLibrarySettings: DynamicProperty {
    @AppStorage(FreeLibraryPreferences.enabledKey) var enabled = FreeLibraryPreferences.initialEnabled()
    @AppStorage(FreeLibraryPreferences.choicesKey) var choices = "{}"
    @AppStorage(FreeLibraryPreferences.removedKey) var removed = "[]"
    @AppStorage("publicCatalogCountry") var country = PublicCatalogRegion.initial
    @AppStorage(PreloadedSample.removedPreference) var legacyRemoved = ""
    @AppStorage(PreloadedSample.enabledPreference) var legacyEnabled = true
    @AppStorage(ExternalLibraryPreferences.key) var customSources = "[]"

    var configuration: FreeLibraryConfiguration {
        .init(enabled: enabled, choices: choices,
              country: PublicCatalogRegion.codes.contains(country) ? country : "unselected",
              removed: removed, legacyRemoved: legacyRemoved, customSources: customSources)
    }
    func remove(_ item: FreeLibraryItem) {
        removed = FreeLibraryConfiguration.removing(item, from: removed)
    }
}

struct PublicCountrySelectionLink: View {
    let title: String
    let unselectedTitle: String
    @Binding var country: String
    var options = PublicCatalogRegion.codes
    var allRegionsTitle: String? = nil
    var name: (String) -> String = PublicCatalogRegion.name

    private var selected: String {
        if country == PublicCatalogRegion.all, let allRegionsTitle { return allRegionsTitle }
        return options.contains(country) ? name(country) : unselectedTitle
    }

    var body: some View {
        NavigationLink {
            PublicCountrySelectionView(title: title, unselectedTitle: unselectedTitle,
                                       country: $country, options: options,
                                       allRegionsTitle: allRegionsTitle, name: name)
                .bluefinBackNavigation()
        } label: {
            HStack {
                Text(title)
                Spacer(minLength: 12)
                Text(selected).foregroundStyle(.secondary)
            }
        }
        .accessibilityValue(selected)
    }
}

private struct PublicCountrySelectionView: View {
    private struct Country: Identifiable {
        let id: String
        let title: String
    }

    @Environment(\.dismiss) private var dismiss
    let title: String
    let unselectedTitle: String
    @Binding var country: String
    let options: [String]
    let allRegionsTitle: String?
    let name: (String) -> String
    @State private var query = ""

    private var matches: [Country] {
        let term = query.trimmingCharacters(in: .whitespacesAndNewlines)
        return options.map { Country(id: $0, title: name($0)) }
            .filter { term.isEmpty || $0.title.localizedStandardContains(term) || $0.id.localizedStandardContains(term) }
            .sorted { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
    }

    var body: some View {
        let matches = self.matches
        BluefinForm {
            TextField("Search countries", text: $query)
                .submitLabel(.search)
                .accessibilityIdentifier("publicCountrySearch")
            Section {
                if allRegionsTitle == nil || country == PublicCatalogRegion.initial {
                    option(PublicCatalogRegion.initial, title: unselectedTitle)
                }
                if let allRegionsTitle { option(PublicCatalogRegion.all, title: allRegionsTitle) }
                ForEach(matches) { choice in option(choice.id, title: choice.title) }
                if matches.isEmpty { Text("No matching countries").foregroundStyle(.secondary) }
            }
        }
        .navigationTitle(title)
    }

    private func option(_ code: String, title: String) -> some View {
        Button {
            country = code
            dismiss()
        } label: {
            HStack {
                Text(title)
                Spacer(minLength: 12)
                if country == code {
                    Image(systemName: "checkmark").accessibilityHidden(true)
                }
            }
        }
        .accessibilityAddTraits(country == code ? .isSelected : [])
        .accessibilityIdentifier("publicCountryOption-" + code)
    }
}

struct FreeLibrarySettingsSections: View {
    private var settings = FreeLibrarySettings()
    @AppStorage(PublicLiveCatalog.enabledPreference) private var freeTVEnabled = true
    @AppStorage(PublicLiveDirectoryConfiguration.enabledKey) private var liveDirectoryEnabled = true
    @StateObject private var registry = FreeLibraryRegistry()
    @State private var retry = UUID()

    var body: some View {
        Group {
            Section {
                Toggle("Show free libraries", isOn: settings.$enabled)
                    .accessibilityIdentifier("freeLibrariesEnabled")
                PublicCountrySelectionLink(title: "Country for availability", unselectedTitle: "Select a country",
                                           country: Binding(get: { settings.configuration.country }, set: { settings.country = $0 }))
                    .accessibilityIdentifier("freeLibraryCountry")
                if settings.configuration.country == "unselected",
                   let suggested = PublicCatalogRegion.suggestion() {
                    Button("Use " + PublicCatalogRegion.name(suggested)) { settings.country = suggested }
                }
            } header: { Text("Free libraries") } footer: {
                Text("Browse free films, music, books and audiobooks before you connect an account. Media opens only when you choose Play or Read. Your choices stay on this device when you sign in or update.")
            }
            ForEach(registry.sources) { source in
                Section {
                    Toggle(source.title, isOn: Binding(
                        get: { settings.configuration.overrides[source.id] ?? source.defaultEnabled },
                        set: { settings.choices = FreeLibraryConfiguration.setting(source.id, enabled: $0, in: settings.choices) }))
                        .accessibilityIdentifier("freeLibrarySource-" + source.id)
                    Text(source.description).font(.subheadline).foregroundStyle(.secondary)
                    Text(FreeLibraryPresentation.actions(source.permittedActions))
                        .font(.caption).foregroundStyle(.secondary)
                    if source.eligibility.eligible {
                        NavigationLink(destination: FreeLibraryBrowseView(source: source)) {
                            Label("Browse " + source.title, systemImage: "rectangle.stack")
                        }
                        .disabled(!settings.configuration.enabled(source))
                        .accessibilityIdentifier("browseFreeLibrary-" + source.id)
                    } else {
                        Text(source.eligibility.reason ?? "Choose an eligible country to browse this library.")
                            .font(.subheadline).foregroundStyle(.secondary)
                    }
                    if source.id.hasPrefix("custom-") {
                        Button("Remove source") {
                            settings.customSources = ExternalLibraryPreferences.removing(source.id, from: settings.customSources)
                        }.accessibilityIdentifier("removeExternalLibrary-" + source.id)
                    }
                }
            }
            if let failure = registry.failure {
                Section {
                    Text(failure).foregroundStyle(.secondary)
                    Button("Retry free libraries") { retry = UUID() }
                }
            }
            Section {
                NavigationLink(destination: AddExternalLibraryView()) {
                    Label("Add a source", systemImage: "plus")
                }.accessibilityIdentifier("addPublicLibrarySource")
            } header: { Text("Your sources") } footer: {
                Text("Add podcasts, books, public video channels, websites and your own media catalogs.")
            }
            Section {
                Toggle("Show free channels", isOn: $freeTVEnabled)
                    .accessibilityIdentifier("freeTVEnabled")
                Toggle("IPTV.org public channel directory", isOn: $liveDirectoryEnabled)
                    .accessibilityIdentifier("freeTVDirectoryEnabled")
                NavigationLink(destination: LiveGuideView().bluefinBackNavigation()) {
                    Label("Browse free live TV", systemImage: "dot.radiowaves.left.and.right")
                }.disabled(!freeTVEnabled)
            } header: { Text("Free live TV") }
            Section {
                if settings.enabled {
                    Button("Remove Preloaded Sample Pack") {
                        settings.enabled = false
                        settings.legacyEnabled = false
                    }.accessibilityIdentifier("removeSamplePack")
                } else {
                    Button("Restore Preloaded Sample Pack") {
                        settings.removed = "[]"
                        settings.legacyRemoved = ""
                        settings.legacyEnabled = true
                        settings.enabled = true
                    }.accessibilityIdentifier("restoreSamplePack")
                }
                if settings.removed != "[]" || !settings.legacyRemoved.isEmpty {
                    Button("Restore removed items") {
                        settings.removed = "[]"; settings.legacyRemoved = ""
                    }.accessibilityIdentifier("restoreFreeLibraryItems")
                }
            } footer: {
                Text("Removing the starter catalog turns off free libraries. Restoring items preserves each source switch.")
            }
        }
        .task(id: settings.configuration.country + settings.customSources + retry.uuidString) {
            await registry.load(country: settings.configuration.country)
        }
    }
}

enum FreeLibraryPresentation {
    static func actions(_ actions: [String]) -> String {
        var result = ["No account required"]
        if actions.contains("play") { result.append("Plays in Bluefin") }
        else if actions.contains("read") { result.append("Read in Bluefin") }
        else if actions.contains("openSource") { result.append("Opens on the source website") }
        if actions.contains("download") { result.append("Source permits downloads") }
        return result.joined(separator: " · ")
    }
    static func itemAction(_ item: FreeLibraryItem) -> String {
        if item.childrenAvailable {
            switch item.kind {
            case "book": return "Book collection"
            case "audiobook": return "Audiobook · Chapters"
            default: return "Media collection"
            }
        }
        if item.permittedActions.contains("read") { return "Read in Bluefin" }
        if item.permittedActions.contains("play") { return "Free to play" }
        return "Original source"
    }
    static func matches(_ kind: String, scope: UnifiedSearchScope) -> Bool {
        switch scope {
        case .movies: return kind == "movie"
        case .tvShows: return kind == "episode" || kind == "series"
        case .music: return ["audio", "musicVideo"].contains(kind)
        case .liveTv: return kind == "tvChannel"
        case .all: return true
        default: return false
        }
    }
}

struct SavedLiveLibrarySources: View {
    private var settings = FreeLibrarySettings()
    @StateObject private var registry = FreeLibraryRegistry()
    private var savedIDs: Set<String> {
        Set(ExternalLibraryPreferences.decode(settings.customSources)
            .filter { $0.descriptor.kind == "m3u" }.map(\.id))
    }
    private var sources: [FreeLibrarySource] {
        registry.sources.filter {
            savedIDs.contains($0.id) && settings.configuration.enabled($0) && $0.eligibility.eligible
        }
    }
    var body: some View {
        ForEach(sources) { source in
            NavigationLink(destination: FreeLibraryBrowseView(source: source)) {
                Label(source.title, systemImage: "list.bullet.rectangle")
            }.accessibilityIdentifier("savedLivePlaylist-" + source.id)
        }
        NavigationLink(destination: AddExternalLibraryView(kind: "m3u")) {
            Label("Add a live TV playlist", systemImage: "plus")
        }
        .accessibilityIdentifier("addLiveTVPlaylist")
        .task(id: settings.configuration.taskKey) {
            if settings.enabled && !savedIDs.isEmpty {
                await registry.load(country: settings.configuration.country)
            }
        }
    }
}

private enum FreeLibraryMediaFilter: String, CaseIterable, Identifiable {
    case all = "All media"
    case movies = "Movies"
    case shows = "TV shows"
    case music = "Music"
    case books = "Books"
    case audiobooks = "Audiobooks"
    case liveTV = "Live TV"
    case images = "Images"

    var id: String { rawValue }
    var symbol: String {
        switch self {
        case .all: return "rectangle.stack"
        case .movies: return "film"
        case .shows: return "tv"
        case .music: return "music.note"
        case .books: return "book"
        case .audiobooks: return "headphones"
        case .liveTV: return "dot.radiowaves.left.and.right"
        case .images: return "photo"
        }
    }
    func includes(_ types: [String]) -> Bool {
        switch self {
        case .all: return true
        case .movies: return types.contains("movie")
        case .shows: return types.contains("episode")
        case .music: return types.contains("audio") || types.contains("musicVideo")
        case .books: return types.contains("book")
        case .audiobooks: return types.contains("audiobook")
        case .liveTV: return types.contains("tvChannel")
        case .images: return types.contains("image")
        }
    }
    static func summary(_ types: [String]) -> String {
        allCases.filter { $0 != .all && $0.includes(types) }.map(\.rawValue).joined(separator: " · ")
    }
}

/// Filtering changes what is shown, without changing the user's source switches.
struct FreeLibraryDirectoryView: View {
    private var settings = FreeLibrarySettings()
    @StateObject private var registry = FreeLibraryRegistry()
    @State private var query = ""
    @State private var media: FreeLibraryMediaFilter = .all
    @State private var enabledOnly = false
    @State private var retry = UUID()

    private var sources: [FreeLibrarySource] {
        let term = query.trimmingCharacters(in: .whitespacesAndNewlines)
        return registry.sources.filter { source in
            media.includes(source.mediaTypes) &&
                (!enabledOnly || settings.configuration.enabled(source)) &&
                (term.isEmpty || (source.title + " " + source.description + " " +
                    FreeLibraryMediaFilter.summary(source.mediaTypes))
                    .localizedCaseInsensitiveContains(term))
        }
    }
    var body: some View {
        List {
            Section {
                TextField("Find a source", text: $query)
                    .accessibilityIdentifier("freeLibraryDirectorySearch")
                Picker("Media type", selection: $media) {
                    ForEach(FreeLibraryMediaFilter.allCases) { type in
                        Label(type.rawValue, systemImage: type.symbol).tag(type)
                    }
                }.accessibilityIdentifier("freeLibraryMediaFilter")
                Toggle("Enabled sources only", isOn: $enabledOnly)
                    .accessibilityIdentifier("freeLibraryEnabledFilter")
            }
            Section("Sources") {
                ForEach(sources) { source in
                    if settings.configuration.enabled(source) && source.eligibility.eligible {
                        NavigationLink(destination: FreeLibraryBrowseView(source: source)) {
                            sourceLabel(source)
                        }.accessibilityIdentifier("directoryFreeLibrary-" + source.id)
                    } else {
                        NavigationLink(destination: LibrarySourcePicker().bluefinBackNavigation()) {
                            sourceLabel(source)
                        }.accessibilityIdentifier("configureFreeLibrary-" + source.id)
                    }
                }
                if let failure = registry.failure {
                    Text(failure).foregroundStyle(.secondary)
                    Button("Retry libraries") { retry = UUID() }
                } else if registry.country == nil {
                    ProgressView("Loading libraries")
                } else if sources.isEmpty {
                    Text("No sources match these filters.").foregroundStyle(.secondary)
                    Button("Clear filters") { query = ""; media = .all; enabledOnly = false }
                        .accessibilityIdentifier("clearFreeLibraryFilters")
                }
            }
            Section {
                NavigationLink(destination: LiveGuideView().bluefinBackNavigation()) {
                    Label("Live TV and guide", systemImage: "dot.radiowaves.left.and.right")
                }.accessibilityIdentifier("directoryFreeLiveTV")
                NavigationLink(destination: AddExternalLibraryView()) {
                    Label("Add a source", systemImage: "plus")
                }.accessibilityIdentifier("directoryAddSource")
                NavigationLink(destination: LibrarySourcePicker().bluefinBackNavigation()) {
                    Label("Manage sources", systemImage: "slider.horizontal.3")
                }.accessibilityIdentifier("manageFreeLibrarySources")
            }
        }
        .navigationTitle("Free libraries")
        .bluefinScreenSurface().bluefinBackNavigation()
        .accessibilityIdentifier("freeLibraryDirectory")
        .task(id: settings.configuration.country + settings.customSources + retry.uuidString) {
            await registry.load(country: settings.configuration.country)
        }
    }
    private func sourceLabel(_ source: FreeLibrarySource) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(source.title).font(.headline)
            Text(FreeLibraryMediaFilter.summary(source.mediaTypes))
                .font(.subheadline).foregroundStyle(.secondary)
            if !settings.configuration.enabled(source) {
                Text("Turned off").font(.caption).foregroundStyle(.secondary)
            } else if !source.eligibility.eligible {
                Text(source.eligibility.reason ?? "Choose your country to check availability")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
    }
}

private struct FreeLibrarySourceInfoView: View {
    let source: FreeLibrarySource
    var body: some View {
        List {
            Section(source.title) {
                Text(source.description)
                Label(FreeLibraryMediaFilter.summary(source.mediaTypes), systemImage: "rectangle.stack")
                Text(FreeLibraryPresentation.actions(source.permittedActions))
                    .foregroundStyle(.secondary)
            }
            Section {
                NavigationLink(destination: LibrarySourcePicker().bluefinBackNavigation()) {
                    Label("Manage sources", systemImage: "slider.horizontal.3")
                }
            }
        }
        .navigationTitle("About this source")
        .bluefinScreenSurface().bluefinBackNavigation()
    }
}

/// Browse sources individually from the directory. The default shelf pools their titles.
struct FreeLibraryShelves: View {
    @Environment(\.bluefinCategoryIsActive) private var active
    let scope: UnifiedSearchScope
    var featureViewport: CGSize? = nil
    private var settings = FreeLibrarySettings()

    var body: some View {
        if active && settings.enabled {
            CombinedCatalogResults(query: "", scope: scope, sort: .titleAscending, shelf: true, featureViewport: featureViewport)
        }
    }
}


struct FreeLibraryBrowseView: View {
    let source: FreeLibrarySource
    var parent: FreeLibraryItem? = nil
    private var settings = FreeLibrarySettings()
    @StateObject private var model = FreeLibraryBrowseModel()
    @State private var query = ""
    @State private var retry = UUID()

    let destination: MediaSection?
    init(source: FreeLibrarySource, parent: FreeLibraryItem? = nil, query: String = "", destination: MediaSection? = nil) {
        self.destination = destination
        self.source = source
        self.parent = parent
        _query = State(initialValue: query)
    }

    private var visible: [FreeLibraryItem] {
        guard model.configuration == settings.configuration else { return [] }
        return model.items.filter { item in
            settings.configuration.visible(item) && (destination?.includes(kind: item.kind) ?? true)
        }
    }
    var body: some View {
        List {
            if !settings.configuration.enabled(source) {
                Section {
                    Text("This free library is turned off on this device.")
                    NavigationLink("Libraries & sources", destination: LibrarySourcePicker())
                }
            } else if !source.eligibility.eligible ||
                        (source.eligibility.kind == "countries" &&
                         !source.eligibility.allowedCountries.contains(settings.configuration.country)) {
                Text(source.eligibility.reason ?? "This library is unavailable in the selected country.")
            } else {
                if parent == nil {
                    NavigationLink(destination: FreeLibrarySourceInfoView(source: source)) {
                        Label("About this source", systemImage: "info.circle")
                    }.accessibilityIdentifier("freeLibrarySourceInfo")
                }
                if source.supportsSearch && parent == nil {
                    TextField("Search " + source.title, text: $query)
                        .submitLabel(.search).accessibilityIdentifier("freeLibrarySearch")
                }
                if model.hasEarlier {
                    Button("Load earlier items") { model.loadEarlier() }
                        .disabled(model.loading).accessibilityIdentifier("freeLibraryEarlier")
                }
                ForEach(visible) { item in
                    FreeLibraryCardLink(item: item, source: source) {
                        HStack(alignment: .top, spacing: 14) {
                            FreeLibraryArtwork(item: item).frame(width: 86, height: 62).clipped()
                                .clipShape(RoundedRectangle(cornerRadius: 8))
                            VStack(alignment: .leading, spacing: 5) {
                                Text(item.title).font(.headline)
                                Text(item.creator).font(.subheadline).foregroundStyle(.secondary)
                                Text(item.license.label).font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                    .accessibilityIdentifier(item.id)
                    .onAppear { if item.key == visible.last?.key { model.loadMore() } }
                }
                if model.loading { ProgressView("Loading " + source.title) }
                if let failure = model.failure {
                    Text(failure).foregroundStyle(.secondary)
                    Button("Retry") { retry = UUID() }
                } else if !model.loading && visible.isEmpty {
                    Text(query.isEmpty ? "No items are available with these library settings." :
                        "No items match this search.").foregroundStyle(.secondary)
                }
                if model.hasMore {
                    Button("Load more") { model.loadMore() }.disabled(model.loading)
                        .accessibilityIdentifier("freeLibraryMore")
                }
            }
        }
        .navigationTitle(parent?.title ?? source.title)
        .bluefinScreenSurface().bluefinBackNavigation()
        .task(id: settings.configuration.taskKey + query + retry.uuidString) {
            await model.load(source: source, configuration: settings.configuration,
                             query: query, parent: source.id.hasPrefix("custom-") ? nil : parent?.id,
                             initialCursor: source.id.hasPrefix("custom-") ? parent?.catalogCursor : nil)
        }
        .onDisappear { model.cancel() }
    }
}

struct FreeLibraryCardLink<CardLabel: View>: View {
    let item: FreeLibraryItem
    let source: FreeLibrarySource
    @ViewBuilder let label: () -> CardLabel
    @EnvironmentObject private var store: LibraryStore
    private var settings = FreeLibrarySettings()

    var body: some View {
        let configuration = settings.configuration
        if (item.mediaItem.playsVideoOnSelection || item.kind == "audio") && !item.childrenAvailable && item.permittedActions.contains("play") {
            Button {
                Task { await store.play(item.mediaItem, freeLibrary: item) }
            } label: { label() }
            .bluefinMediaCardStyle()
            .disabled(store.startingPlayback || !configuration.enabled || !configuration.enabled(source) ||
                      !source.eligibility.eligible || !configuration.visible(item) || !configuration.eligible(item))
            .accessibilityHint(store.publicResumeTicks(item.mediaItem) > 0 ? "Resume playback" : "Play now")
            .modifier(CardDetails { FreeLibraryItemDetail(item: item, source: source) })
        } else {
            NavigationLink(destination: FreeLibraryItemDetail(item: item, source: source), label: label)
        }
    }
}

struct FreeLibraryItemDetail: View {
    @EnvironmentObject private var store: LibraryStore
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    let item: FreeLibraryItem
    let source: FreeLibrarySource
    private var settings = FreeLibrarySettings()
    @State private var downloading = false
    @State private var downloadFailure: String?
    @State private var playbackTask: Task<Void, Never>?
    @State private var downloadTask: Task<Void, Never>?
    @State private var preparingBook = false
    @State private var bookFailure: String?
    private var available: Bool {
        settings.configuration.enabled(source) && settings.configuration.visible(item) &&
            settings.configuration.eligible(item)
    }
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                FreeLibraryArtwork(item: item).frame(maxWidth: .infinity).frame(height: 260).clipped()
                VStack(alignment: .leading, spacing: 16) {
                    Text(item.title).font(.largeTitle.bold())
                    Text(item.creator).font(.title3).foregroundStyle(.secondary)
                    Text(source.title).font(.subheadline.weight(.semibold))
                    if !item.description.isEmpty { Text(item.description) }
                    if item.childrenAvailable {
                        if item.kind == "audiobook" {
                            Button {
                                playbackTask?.cancel()
                                let context = store.accountContext
                                let configuration = settings.configuration
                                preparingBook = true; bookFailure = nil
                                playbackTask = Task {
                                    defer { preparingBook = false }
                                    do {
                                        let chapters = try await FreeLibraryAudio.chapters(book: item, source: source,
                                            configuration: configuration)
                                        try Task.checkCancellation()
                                        guard context == store.accountContext, !store.signingOut else { return }
                                        await store.playFreeLibraryAudio(chapters, book: item, configuration: configuration)
                                    } catch is CancellationError {} catch { bookFailure = error.localizedDescription }
                                }
                            } label: {
                                Label(preparingBook ? "Loading chapters" : "Play audiobook", systemImage: "play.fill")
                            }.buttonStyle(.borderedProminent).disabled(!available || preparingBook || store.startingPlayback)
                                .accessibilityIdentifier("play-audiobook-" + item.id)
                        }
                        NavigationLink(destination: FreeLibraryBrowseView(source: source, parent: item)) {
                            Label(item.kind == "book" ? "Browse collection" : item.kind == "audiobook" ? "Browse all chapters" : "Browse media",
                                  systemImage: item.kind == "audiobook" ? "list.number" : "square.stack")
                        }.buttonStyle(.borderedProminent).disabled(!available)
                            .accessibilityIdentifier("freeLibraryChapters")
                    } else if item.kind == "image" && item.permittedActions.contains("download") {
                        NavigationLink(destination: FreeImageViewer(item: item)) {
                            Label("View image", systemImage: "photo")
                        }.buttonStyle(.borderedProminent).disabled(!available)
                            .accessibilityIdentifier("view-image-" + item.id)
                    } else if item.permittedActions.contains("read") {
                        NavigationLink(destination: FreeBookReader(item: item)) {
                            Label("Read", systemImage: "book")
                        }.buttonStyle(.borderedProminent).disabled(!available)
                            .accessibilityIdentifier("read-" + item.id)
                    } else if item.permittedActions.contains("play") {
                        Button {
                    playbackTask?.cancel()
                    playbackTask = Task { await store.play(item.mediaItem, freeLibrary: item) }
                } label: {
                            Label(store.publicResumeTicks(item.mediaItem) > 0 ? "Resume" : "Play", systemImage: "play.fill")
                        }.buttonStyle(.borderedProminent).disabled(!available || store.startingPlayback)
                            .accessibilityIdentifier("play-" + item.id)
                        if store.publicResumeTicks(item.mediaItem) > 0 {
                            Button("Start over") {
                                playbackTask?.cancel()
                                playbackTask = Task { await store.play(item.mediaItem, fromBeginning: true, freeLibrary: item) }
                            }.disabled(!available || store.startingPlayback)
                            Button("Clear progress") { store.clearPublicProgress(item.mediaItem) }
                                .disabled(store.startingPlayback)
                        }
                    }
                    if let bookFailure { Text(bookFailure).foregroundStyle(.secondary) }
                    if !available { Text("This item is unavailable with the current library settings.").foregroundStyle(.secondary) }
                    Text(item.license.label).font(.headline)
                    Text(item.attribution).font(.subheadline)
                    if item.permittedActions.contains("openSource") {
                        if let url = FreeLibraryItem.webURL(item.sourceUrl),
                           ExternalLibraryPreferences.decode(settings.configuration.customSources)
                            .contains(where: { $0.id == source.id && $0.descriptor.kind == "youtube" }) {
                            YouTubePublicButton(url: url, title: item.title, canOpen: { available })
                            YouTubePublicCatalogLink(url: url, title: item.title, canOpen: { available })
                        }
                        FreeLibraryReference(title: "Original source", value: item.sourceUrl)
                    }
                    FreeLibraryReference(title: "License and usage terms", value: item.license.url)
                    #if !os(tvOS)
                    if item.permittedActions.contains("download") && !item.childrenAvailable {
                        Button("Open source download") {
                            downloading = true; downloadFailure = nil
                            downloadTask?.cancel()
                            downloadTask = Task {
                                defer { downloading = false }
                                do {
                                    let (plan, _) = try await FreeLibraryAPI.preparePlayback(item, action: "download")
                                    guard let url = FreeLibraryItem.webURL(plan.streamUrl) else { return }
                                    openURL(url)
                                } catch { downloadFailure = error.localizedDescription }
                            }
                        }.disabled(!available || downloading)
                        Text("The download opens outside Bluefin. It is not saved to Bluefin's offline library.")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                    #endif
                    if let downloadFailure { Text(downloadFailure).foregroundStyle(.secondary) }
                    if let artwork = item.artwork {
                        Text("Artwork").font(.headline)
                        Text(artwork.attribution).font(.subheadline)
                        FreeLibraryReference(title: "Artwork source", value: artwork.sourceUrl)
                        FreeLibraryReference(title: artwork.licenseName, value: artwork.licenseUrl)
                    }
                    Button("Remove from free libraries") {
                        settings.remove(item); dismiss()
                    }.accessibilityIdentifier("remove-" + item.id)
                }.padding(.horizontal, 20)
            }.padding(.bottom, 32)
        }
        .navigationTitle(item.title).bluefinScreenSurface().bluefinBackNavigation()
        .onDisappear {
            playbackTask?.cancel(); playbackTask = nil
            downloadTask?.cancel(); downloadTask = nil
        }
    }
}

final class FreeLibraryImages: NSObject, URLSessionTaskDelegate {
    private static let delegate = FreeLibraryImages()
    private static let session: URLSession = {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.httpShouldSetCookies = false
        configuration.httpCookieStorage = nil
        configuration.urlCredentialStorage = nil
        configuration.urlCache = nil
        configuration.timeoutIntervalForRequest = 12
        configuration.timeoutIntervalForResource = 18
        configuration.httpMaximumConnectionsPerHost = 4
        return URLSession(configuration: configuration, delegate: delegate, delegateQueue: nil)
    }()
    @MainActor private static let cache: NSCache<NSURL, CGImage> = {
        let cache = NSCache<NSURL, CGImage>()
        cache.totalCostLimit = 48 * 1024 * 1024
        cache.countLimit = 80
        return cache
    }()

    func urlSession(_ session: URLSession, task: URLSessionTask,
                    willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest) async -> URLRequest? {
        // The catalog admitted one canonical artwork URL. A redirect is a new
        // destination and is never authorized by that earlier decision.
        nil
    }

    @MainActor private static func admittedURL(for selected: URL?) async -> URL? {
        guard let selected, !Task.isCancelled else { return nil }
        do {
            // Reuse the portable public-URL policy without fetching a feed.
            // URLSession still resolves DNS itself; this is not a DNS-pinned
            // transport. Unverified URLs and redirects keep the placeholder.
            let inspected: ExternalLibraryInspection = try await FreeLibraryAPI.request(
                "externalSourceInspect",
                fields: ["source": ["kind": "website", "url": selected.absoluteString],
                         "country": "unselected"])
            guard !Task.isCancelled, inspected.schema == 1,
                  inspected.descriptor.kind == "website", !inspected.source.requiresAccount,
                  let canonical = FreeLibraryItem.webURL(inspected.descriptor.url) else { return nil }
            return canonical
        } catch { return nil }
    }

    @MainActor private static var pending: [URL: Task<CGImage?, Never>] = [:]

    @MainActor static func load(_ selected: URL?) async -> CGImage? {
        guard let selected, !Task.isCancelled else { return nil }
        if let image = cache.object(forKey: selected as NSURL) { return image }
        if let existing = pending[selected] { return await existing.value }
        let task = Task<CGImage?, Never> {
            guard let url = await admittedURL(for: selected) else { return nil }
            return await fetch(url)
        }
        pending[selected] = task
        defer { pending[selected] = nil }
        guard let image = await task.value else { return nil }
        cache.setObject(image, forKey: selected as NSURL, cost: image.bytesPerRow * image.height)
        return image
    }

    nonisolated private static func fetch(_ url: URL) async -> CGImage? {
        do {
            var request = URLRequest(url: url)
            request.setValue("image/webp,image/jpeg,image/png,image/*;q=0.8", forHTTPHeaderField: "Accept")
            let (bytes, response) = try await session.bytes(for: request)
            let limit = 5 * 1024 * 1024
            guard let response = response as? HTTPURLResponse, response.statusCode == 200,
                  response.mimeType?.hasPrefix("image/") == true,
                  response.expectedContentLength <= limit else { return nil }
            var data = Data()
            for try await byte in bytes {
                guard data.count < limit, !Task.isCancelled else { return nil }
                data.append(byte)
            }
            guard !Task.isCancelled,
                  let source = CGImageSourceCreateWithData(data as CFData,
                      [kCGImageSourceShouldCache: false] as CFDictionary) else { return nil }
            return CGImageSourceCreateThumbnailAtIndex(source, 0, [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceThumbnailMaxPixelSize: 880,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceShouldCacheImmediately: true,
            ] as CFDictionary)
        } catch { return nil }
    }
}

/// Local covers have no network dependency. The same edition keeps its palette
/// through reloads, process restarts and failed publisher requests.
struct EditionCover: View {
    let title: String
    let credit: String
    let kind: String
    var body: some View {
        GeometryReader { box in
            let w = box.size.width, h = box.size.height
            let seed = (title + credit).utf8.reduce(UInt32(2166136261)) { ($0 ^ UInt32($1)) &* 16777619 }
            let book = ["book", "audiobook", "Book", "AudioBook"].contains(kind)
            let record = ["audio", "Audio", "MusicAlbum", "MusicArtist", "radio"].contains(kind)
            let ink = BluefinStyle.deepNavy
            let light = BluefinStyle.brand.opacity(0.72 + Double(seed % 27) / 100)
            ZStack(alignment: .bottomLeading) {
                LinearGradient(colors: [light, ink], startPoint: .topTrailing, endPoint: .bottomLeading)
                Canvas { context, size in
                    let unit = min(w, h)
                    if book {
                        context.fill(Path(CGRect(x: 0, y: 0, width: w * 0.07, height: h)), with: .color(BluefinStyle.deepNavy.opacity(0.28)))
                        context.stroke(Path(CGRect(x: w * 0.10, y: h * 0.06, width: w * 0.83, height: h * 0.88)),
                                       with: .color(BluefinStyle.moonSilver.opacity(0.63)), lineWidth: max(1, unit * 0.006))
                    }
                    let x = w * (record ? 0.65 : 0.54)
                    let y = h * 0.28
                    let radius = unit * (record ? 0.42 : 0.18)
                    let disc = Path(ellipseIn: CGRect(x: x - radius, y: y - radius, width: radius * 2, height: radius * 2))
                    context.fill(disc, with: .color(record ? ink : BluefinStyle.moonSilver.opacity(0.82)))
                    if record {
                        for i in 1...14 {
                            let r = radius * CGFloat(i) / 15
                            context.stroke(Path(ellipseIn: CGRect(x: x-r, y: y-r, width: r*2, height: r*2)),
                                with: .color(BluefinStyle.moonSilver.opacity(0.22)), lineWidth: max(0.5, unit * 0.004))
                        }
                        context.fill(Path(ellipseIn: CGRect(x: x-radius/3, y: y-radius/3, width: radius*2/3, height: radius*2/3)), with: .color(light))
                    } else {
                        for layer in 0..<6 {
                            let baseline = h * (0.38 + CGFloat(layer) * 0.078)
                            let phase = CGFloat((seed >> layer) % 19) / 19
                            var wave = Path()
                            wave.move(to: CGPoint(x: 0, y: baseline))
                            wave.addCurve(to: CGPoint(x: w, y: baseline - h * 0.08),
                                control1: CGPoint(x: w * phase, y: baseline + h * 0.37),
                                control2: CGPoint(x: w * 0.67, y: baseline - h * 0.45))
                            wave.addLine(to: CGPoint(x: w, y: h))
                            wave.addLine(to: CGPoint(x: 0, y: h))
                            wave.closeSubpath()
                            context.fill(wave, with: .color(ink.opacity(0.42)))
                        }
                    }
                }
                LinearGradient(colors: [.clear, BluefinStyle.deepNavy.opacity(0.55)], startPoint: .center, endPoint: .bottom)
                VStack(alignment: .leading, spacing: h * 0.028) {
                    Text(title).font(.system(size: min(w * 0.124, h * 0.14), weight: .heavy, design: book ? .serif : .rounded))
                        .lineLimit(3).minimumScaleFactor(0.58)
                    if !credit.isEmpty && h > 90 {
                        Text(credit).font(.system(size: min(w * 0.071, h * 0.078), weight: .medium)).lineLimit(1)
                    }
                }
                .multilineTextAlignment(.leading).foregroundStyle(BluefinStyle.moonSilver)
                .padding(.horizontal, w * (book ? 0.135 : 0.074)).padding(.bottom, h * 0.105)
            }.frame(width: w, height: h).clipped()
        }.accessibilityHidden(true)
    }
}

struct FreeLibraryArtwork: View {
    let item: FreeLibraryItem
    var atmosphereIdentity: String? = nil
    @State private var image: CGImage?
    @State private var loadedURL: URL?

    var body: some View {
        ZStack {
            BluefinStyle.secondaryBackground
            if let image, loadedURL == item.artworkURL {
                Image(decorative: image, scale: 1).resizable().scaledToFill()
            } else if item.artworkURL == nil || loadedURL == item.artworkURL {
                EditionCover(title: item.title, credit: item.creator, kind: item.kind)
            } else {
                BluefinStyle.brand.opacity(0.13)
            }
        }
        .preference(key: DisplayedMusicArtworkKey.self, value: displayedAtmosphere)
        .task(id: item.artworkURL) {
            guard let url = item.artworkURL else { image = nil; loadedURL = nil; return }
            let first = await FreeLibraryImages.load(url)
            if let first, !Task.isCancelled {
                image = first
                loadedURL = url
                return
            }
            do { try await Task.sleep(nanoseconds: 1_000_000_000) } catch { return }
            let retried = await FreeLibraryImages.load(url)
            guard !Task.isCancelled else { return }
            image = retried
            loadedURL = url
        }
        .accessibilityHidden(true)
    }
    private var displayedAtmosphere: DisplayedMusicArtwork? {
        guard let atmosphereIdentity, let image, loadedURL == item.artworkURL else { return nil }
        return DisplayedMusicArtwork(identity: atmosphereIdentity, image: Image(decorative: image, scale: 1))
    }
}

struct FreeLibraryReference: View {
    let title: String
    let value: String
    var body: some View {
        if let url = FreeLibraryItem.webURL(value) {
            #if os(tvOS)
            VStack(alignment: .leading, spacing: 4) {
                Text(title).font(.headline)
                Text(value).font(.footnote).foregroundStyle(.secondary)
            }
            #else
            Link(title, destination: url)
            #endif
        }
    }
}

// MARK: - Media destinations

enum MediaSection: String, CaseIterable, Identifiable {
    case podcasts = "Podcasts", audiobooks = "Audiobooks", books = "Books", youtube = "YouTube"
    var id: String { rawValue }
    var symbol: String {
        switch self {
        case .podcasts: return "mic.fill"
        case .audiobooks: return "headphones"
        case .books: return "book.fill"
        case .youtube: return "play.rectangle.fill"
        }
    }
    var sourceType: String {
        switch self {
        case .podcasts: return "rss"
        case .books: return "opds"
        case .audiobooks: return "catalog"
        case .youtube: return "youtube"
        }
    }
    var addTitle: String {
        switch self {
        case .podcasts: return "Add an RSS feed"
        case .audiobooks: return "Add an audiobook catalog"
        case .books: return "Add an OPDS catalog"
        case .youtube: return "Add a channel or playlist"
        }
    }
    func includes(_ source: FreeLibrarySource, custom: String?) -> Bool {
        switch self {
        case .podcasts: return custom == "rss"
        case .books: return custom != "rss" && source.mediaTypes.contains("book")
        case .audiobooks: return source.mediaTypes.contains("audiobook")
        case .youtube: return custom == "youtube"
        }
    }
    func includes(kind: String) -> Bool {
        switch self {
        case .podcasts: return kind == "audio" || kind == "episode"
        case .books: return kind == "book"
        case .audiobooks: return kind == "audiobook"
        case .youtube: return kind == "episode"
        }
    }
    func linked(_ type: String?) -> Bool {
        switch self {
        case .books: return type?.lowercased() == "books"
        case .audiobooks: return ["audiobook","audiobooks"].contains(type?.lowercased() ?? "")
        case .podcasts: return ["podcast","podcasts"].contains(type?.lowercased() ?? "")
        case .youtube: return false
        }
    }
}

struct MediaDestinations: View {
    var query = ""
    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: minimum), spacing: 16)], spacing: 14) {
            ForEach(MediaSection.allCases) { section in
                NavigationLink {
                    MediaDestinationView(section: section, query: query)
                } label: {
                    HStack(spacing: 10) {
                        Image(systemName: section.symbol).accessibilityHidden(true)
                        Text(section.rawValue).lineLimit(1).minimumScaleFactor(0.78)
                    }
                    .font(.body.weight(.semibold))
                    .frame(maxWidth: .infinity, minHeight: height, alignment: .leading)
                    .padding(.horizontal, 12)
                }
                .bluefinActionStyle()
                .accessibilityIdentifier("media-" + section.id)
            }
        }
    }
    private var minimum: CGFloat {
        #if os(tvOS)
        return 310
        #else
        return 150
        #endif
    }
    private var height: CGFloat {
        #if os(tvOS)
        return 58
        #else
        return 42
        #endif
    }
}

struct MediaDestinationView: View {
    let section: MediaSection
    @EnvironmentObject private var store: LibraryStore
    @StateObject private var registry = FreeLibraryRegistry()
    @State private var query: String
    private var settings = FreeLibrarySettings()
    init(section: MediaSection, query: String) {
        self.section = section
        _query = State(initialValue: query)
    }
    private var term: String { query.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var sources: [FreeLibrarySource] {
        let custom = ExternalLibraryPreferences.decode(settings.customSources)
        return registry.sources.filter { source in
            settings.configuration.enabled(source) &&
            section.includes(source, custom: custom.first(where: { $0.id == source.id })?.descriptor.kind)
        }
    }
    var body: some View {
        if section == .youtube {
            YouTubeDestination(query: term)
        } else {
            catalog
        }
    }

    @State private var retry = 0
    private var catalog: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 28) {
                #if os(tvOS)
                TVSearchField(prompt: "Search " + section.rawValue, text: $query).accessibilityIdentifier("mediaSearch")
                #else
                TextField("Search " + section.rawValue, text: $query)
                    .autocorrectionDisabled().submitLabel(.search)
                    .accessibilityIdentifier("mediaSearch").textFieldStyle(.roundedBorder)
                #endif
                if store.canBrowseLibrary {
                    ForEach(store.libraries.filter { section.linked($0.CollectionType) }) { library in
                        LinkedTitleShelf(library: library, term: term)
                    }
                }
                if settings.enabled {
                    if section == .podcasts {
                        if term.isEmpty {
                            PodcastRow(title: "News & conversation", query: "daily news")
                            PodcastRow(title: "Science & discovery", query: "science")
                            PodcastRow(title: "Comedy", query: "comedy")
                            PodcastRow(title: "True crime", query: "true crime")
                            PodcastRow(title: "Sports", query: "sports")
                        } else { PodcastRow(title: "Shows", query: term) }
                    }
                    if let failure = registry.failure {
                        Button(failure + " Retry") { retry += 1 }.bluefinActionStyle()
                    } else if registry.country == nil && section != .podcasts {
                        ProgressView("Finding titles")
                    }
                    ForEach(sources.filter { $0.eligibility.eligible }.sorted { priority($0) < priority($1) }) { source in
                        DestinationRow(section: section, source: source, query: term)
                    }
                    if settings.configuration.country == "unselected" && section != .podcasts {
                        HStack {
                            if let code = PublicCatalogRegion.suggestion() {
                                Button("Use " + PublicCatalogRegion.name(code) + " catalog") { settings.country = code }
                                    .bluefinActionStyle(primary: true)
                            }
                            PublicCountrySelectionLink(title: "Country", unselectedTitle: "Choose region", country: settings.$country)
                                .bluefinActionStyle()
                        }
                    }
                    if section != .podcasts && sources.allSatisfy({ !$0.eligibility.eligible }) && registry.country != nil {
                        NavigationLink("Choose libraries", destination: LibrarySourcePicker().bluefinBackNavigation())
                            .bluefinActionStyle()
                    }
                } else {
                    Button("Show free " + section.rawValue.lowercased()) { settings.enabled = true }.bluefinActionStyle()
                }
                if section == .podcasts {
                    NavigationLink(destination: AddExternalLibraryView(kind: "rss")) {
                        Label("Follow by RSS", systemImage: "plus.circle")
                    }.bluefinActionStyle()
                }
            }.padding(.horizontal, destinationInset).padding(.vertical, 20)
        }
        .task(id: settings.configuration.taskKey + String(retry)) {
            if settings.enabled { await registry.load(country: settings.configuration.country) }
        }
        .bluefinScreenSurface()
        #if !os(tvOS)
        .navigationTitle(section.rawValue).bluefinBackNavigation()
        #endif
    }
    private func priority(_ source: FreeLibrarySource) -> Int {
        switch source.id {
        case "librivox", "gutenberg": 0
        case "internet-archive": 2
        case "commons": 3
        default: 1
        }
    }
}

#if os(tvOS)
private let destinationInset: CGFloat = 38
private let destinationWidth: CGFloat = 274
#else
private let destinationInset: CGFloat = 18
private let destinationWidth: CGFloat = 150
#endif

private struct LinkedTitleShelf: View {
    let library: MediaItem
    let term: String
    @EnvironmentObject private var store: LibraryStore
    @State private var items: [MediaItem] = []
    var body: some View {
        VStack(alignment: .leading) {
            if !items.isEmpty { MediaShelf(title: library.title, items: items) }
            NavigationLink(destination: ItemGrid(title: library.title, parent: library, query: term)) {
                Label("All " + library.title, systemImage: "chevron.right")
            }.bluefinActionStyle()
        }.task(id: "\(store.accountContext)|\(term)|\(library.Id)") {
            items = []
            do {
                if !term.isEmpty { try await Task.sleep(nanoseconds: 320_000_000) }
                let page = try await store.items(parent: library, query: term, limit: 20)
                if !Task.isCancelled { items = page.Items }
            } catch { return }
        }
    }
}

private struct TitleTile<Art: View>: View {
    let title: String
    let credit: String
    let portrait: Bool
    @ViewBuilder var art: () -> Art
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Color.clear.frame(width: destinationWidth, height: destinationWidth * (portrait ? 1.48 : 1))
                .overlay { art() }
                .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            Text(title).font(.headline).lineLimit(2).multilineTextAlignment(.leading)
            if !credit.isEmpty { Text(credit).font(.caption).foregroundStyle(BluefinStyle.secondaryText).lineLimit(1) }
        }.frame(width: destinationWidth, alignment: .topLeading)
    }
}

private struct TitleRow<Cards: View>: View {
    let title: String
    @ViewBuilder var cards: () -> Cards
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.title2.bold()).accessibilityAddTraits(.isHeader)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: destinationInset * 0.85) { cards() }
                    .padding(.vertical, 14).padding(.horizontal, 10)
                    #if os(tvOS)
                    .focusSection()
                    #endif
            }
        }
    }
}

private struct DestinationRow: View {
    let section: MediaSection
    let source: FreeLibrarySource
    let query: String
    private var settings = FreeLibrarySettings()
    @StateObject private var model: FreeLibraryBrowseModel
    @State private var retry = 0

    init(section: MediaSection, source: FreeLibrarySource, query: String) {
        self.section = section
        self.source = source
        self.query = query
        let shelf = section == .books ? "books" : section == .audiobooks ? "audiobooks" : nil
        _model = StateObject(wrappedValue: FreeLibraryBrowseModel { source, configuration, cursor, query, parent in
            try await FreeLibraryAPI.page(source: source, configuration: configuration,
                                          cursor: cursor, query: query, parent: parent, archiveShelf: shelf)
        })
    }

    private var visible: [FreeLibraryItem] {
        guard model.configuration == settings.configuration else { return [] }
        return model.items.filter { section.includes(kind: $0.kind) && settings.configuration.visible($0) &&
            settings.configuration.eligible($0) && (source.supportsSearch || query.isEmpty ||
                ($0.title + " " + $0.creator).localizedCaseInsensitiveContains(query)) }
    }
    var body: some View {
        VStack(alignment: .leading) {
            if !visible.isEmpty {
                TitleRow(title: source.id == "internet-archive" && query.isEmpty && section == .books
                    ? "Standard Ebooks" : source.id == "internet-archive" && section == .audiobooks
                    ? "LibriVox recordings" : source.title) {
                    ForEach(visible) { item in
                        FreeLibraryCardLink(item: item, source: source) {
                            TitleTile(title: item.title, credit: item.creator, portrait: section == .books) {
                                FreeLibraryArtwork(item: item)
                            }
                        }.bluefinMediaCardStyle()
                        .onAppear { if item.key == visible.last?.key { model.loadMore() } }
                    }
                    if model.loading { ProgressView() }
                }
            } else if model.loading { ProgressView("Loading " + source.title) }
            else if model.failure != nil {
                Button("Retry " + source.title) { retry += 1 }.bluefinActionStyle()
            } else if model.hasMore {
                Button("More from " + source.title) { model.loadMore() }.bluefinActionStyle()
            } else if !query.isEmpty && model.configuration != nil {
                Text("No matches in " + source.title).font(.callout).foregroundStyle(.secondary)
            }
        }
        .task(id: settings.configuration.taskKey + query + String(retry)) {
            await model.load(source: source, configuration: settings.configuration, query: source.supportsSearch ? query : "")
            for _ in 0..<2 where !Task.isCancelled && visible.count < 6 && model.hasMore { await model.advance() }
        }
    }
}

private struct PodcastCover: View {
    let show: PodcastDirectory.Show
    @State private var image: CGImage?
    var body: some View {
        Group {
            if let image { Image(decorative: image, scale: 1).resizable().scaledToFill() }
            else { EditionCover(title: show.collectionName, credit: show.artistName ?? "", kind: "audio") }
        }.task(id: show.artwork) {
            let result = await FreeLibraryImages.load(show.artwork)
            if !Task.isCancelled { image = result }
        }
    }
}

private struct PodcastRow: View {
    let title: String
    let query: String
    @State private var shows: [PodcastDirectory.Show] = []
    @State private var loading = true
    @State private var retry = 0
    @State private var failed = false
    var body: some View {
        VStack(alignment: .leading) {
            if !shows.isEmpty {
                TitleRow(title: title) {
                    ForEach(shows) { show in
                        NavigationLink(destination: PodcastEpisodes(show: show)) {
                            TitleTile(title: show.collectionName, credit: show.artistName ?? "", portrait: false) {
                                PodcastCover(show: show)
                            }
                        }.bluefinMediaCardStyle()
                    }
                }
            } else if loading { ProgressView("Finding " + title.lowercased()) }
            else if failed { Button("Retry " + title) { retry += 1 }.bluefinActionStyle() }
            else { Text("No shows found for “\(query)”") }
        }.task(id: query + String(retry)) {
            shows = []; loading = true; failed = false
            do {
                try await Task.sleep(nanoseconds: 350_000_000)
                let page = try await PodcastDirectory.search(String(query.prefix(160)))
                try Task.checkCancellation()
                shows = page; loading = false
            } catch { if !Task.isCancelled { failed = true; loading = false } }
        }
    }
}

private struct PodcastEpisodes: View {
    let show: PodcastDirectory.Show
    private var settings = FreeLibrarySettings()
    @State private var entry: ExternalLibraryInspection?
    @State private var failure: String?
    @State private var retry = 0
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                HStack {
                    PodcastCover(show: show).frame(width: destinationWidth, height: destinationWidth)
                        .clipShape(RoundedRectangle(cornerRadius: 14))
                    VStack(alignment: .leading) {
                        Text(show.collectionName).font(.title.bold())
                        Text(show.artistName ?? "").foregroundStyle(.secondary)
                    }
                }
                if let entry, settings.configuration.enabled(entry.source) {
                    DestinationRow(section: .podcasts, source: entry.source, query: "")
                } else if let entry {
                    Button {
                        do {
                            settings.customSources = try ExternalLibraryPreferences.adding(
                                .init(id: entry.source.id, descriptor: entry.descriptor), to: settings.customSources)
                        } catch { failure = error.localizedDescription }
                    } label: { Label("Follow in Bluefin", systemImage: "plus.circle") }.bluefinActionStyle(primary: true)
                    Text("Follow to add episodes from " + (show.feed?.host ?? "the publisher") + " to your library.")
                } else if failure == nil { ProgressView() }
                if let failure {
                    Text(failure)
                    Button("Retry") { retry += 1 }.bluefinActionStyle()
                }
                if let page = show.page { PublisherLink(title: "Apple Podcasts", address: page.absoluteString) }
            }.padding(destinationInset)
        }.task(id: retry) {
            failure = nil
            guard let url = show.feed else { failure = "The publisher has not listed a public feed."; return }
            do {
                let draft = ExternalLibraryDescriptor(kind: "rss", url: url.absoluteString, title: show.collectionName)
                let result: ExternalLibraryInspection = try await FreeLibraryAPI.request("externalSourceInspect",
                    fields: ["source": draft.fields, "country": settings.configuration.country])
                try Task.checkCancellation()
                guard result.schema == 1, result.descriptor.kind == "rss", !result.source.requiresAccount,
                      result.source.id.hasPrefix("custom-") else { throw URLError(.badServerResponse) }
                entry = result
            } catch { if !Task.isCancelled { failure = "This publisher’s feed could not be verified." } }
        }.bluefinScreenSurface().bluefinBackNavigation()
    }
}

/// A TV without a provider URL handler still has a usable handoff to a phone.
struct PublisherLink: View {
    let title: String
    let address: String
    var body: some View {
        if let url = FreeLibraryItem.webURL(address), url.scheme == "https" {
            #if os(tvOS)
            NavigationLink {
                VStack(spacing: 20) {
                    Text(title).font(.title2.bold())
                    BluefinQrCode(text: url.absoluteString, compactControls: true, maximumArtworkWidth: 390)
                    Text("Scan with your phone to open " + (url.host ?? "the provider")).foregroundStyle(.secondary)
                    if url.host == "www.youtube.com" {
                        Button("Open YouTube on this TV") { UIApplication.shared.open(url) }
                    }
                }.bluefinBackNavigation()
            } label: { Label(title, systemImage: "qrcode") }
            #else
            Link(destination: url) { Label(title, systemImage: "arrow.up.right.square") }
            #endif
        }
    }
}

#if os(iOS) || os(visionOS)
import SafariServices

/// Official pages use the system browser surface. Bluefin receives no cookies,
/// account credentials or page content. Eligible media still uses the player above.
private struct YouTubePage: UIViewControllerRepresentable {
    let query: String
    func makeUIViewController(context: Context) -> SFSafariViewController {
        let url: URL
        if let video = URL(string: query), YouTubeVideoButton.supports(url: video) { url = video }
        else if !query.isEmpty, let search = URL(string: YouTubeSearchResults.webSearch(query)) { url = search }
        else { url = URL(string: "https://m.youtube.com/")! }
        let controller = SFSafariViewController(url: url)
        controller.preferredBarTintColor = UIColor(BluefinStyle.background)
        controller.preferredControlTintColor = UIColor(BluefinStyle.text)
        return controller
    }
    func updateUIViewController(_ controller: SFSafariViewController, context: Context) {}
}
#endif
private typealias TVVideo = YouTubeSearchResults.Video

// Official public channel Atom feeds provide a useful first screen even when
// there is no connected library. Never parse player pages or extract streams.
final class ChannelEntries: NSObject, XMLParserDelegate {
    private var inEntry = false
    private var field = ""
    private var id = "", title = "", channel = ""
    private(set) var videos: [YouTubeSearchResults.Video] = []
    static func parse(_ data: Data) -> [YouTubeSearchResults.Video] {
        guard data.count <= 1_048_576, let xml = String(data: data, encoding: .utf8),
              !xml.contains("<!DOCTYPE"), !xml.contains("<!ENTITY") else { return [] }
        let sink = ChannelEntries()
        let parser = XMLParser(data: data)
        parser.shouldResolveExternalEntities = false
        parser.delegate = sink
        return parser.parse() ? sink.videos : []
    }
    func parser(_ parser: XMLParser, didStartElement elementName: String, namespaceURI: String?,
                qualifiedName qName: String?, attributes attributeDict: [String: String]) {
        if elementName == "entry" { inEntry = true; id = ""; title = ""; channel = "" }
        field = elementName
    }
    func parser(_ parser: XMLParser, foundCharacters string: String) {
        guard inEntry else { return }
        switch field {
        case "yt:videoId": id += string
        case "title": title += string
        case "name": channel += string
        default: break
        }
    }
    func parser(_ parser: XMLParser, didEndElement elementName: String, namespaceURI: String?, qualifiedName qName: String?) {
        field = ""
        guard elementName == "entry" else { return }
        inEntry = false
        let video = TVVideo(id: id, title: title, channel: channel)
        if video.url != nil && !channel.isEmpty && videos.count < 15 { videos.append(video) }
    }
    static func recent(_ channel: String) async -> [YouTubeSearchResults.Video] {
        guard channel.range(of: "^UC[A-Za-z0-9_-]{22}$", options: .regularExpression) != nil,
              let url = URL(string: "https://www.youtube.com/feeds/videos.xml?channel_id=" + channel) else { return [] }
        let config = URLSessionConfiguration.ephemeral
        config.httpShouldSetCookies = false
        config.urlCredentialStorage = nil
        config.timeoutIntervalForResource = 12
        let session = URLSession(configuration: config, delegate: DirectoryDelegate(), delegateQueue: nil)
        defer { session.invalidateAndCancel() }
        do {
            let (bytes, response) = try await session.bytes(from: url)
            guard (response as? HTTPURLResponse)?.statusCode == 200, response.expectedContentLength <= 1_048_576 else { return [] }
            var data = Data()
            for try await byte in bytes {
                guard !Task.isCancelled, data.count < 1_048_576 else { return [] }
                data.append(byte)
            }
            return parse(data)
        } catch { return [] }
    }
}

struct YouTubeDestination: View {
    @EnvironmentObject private var store: LibraryStore
    @State private var query: String
    @State private var feeds: [String: [TVVideo]] = [:]
    @State private var results: [TVVideo] = []
    @State private var submitted = ""
    @State private var busy = false
    @State private var loading = true
    @State private var limited = false
    @State private var retry = 0
    @State private var failedLaunch = false
    #if os(tvOS)
    private let inset: CGFloat = 58
    private let width: CGFloat = 356
    #else
    @State private var browser: String?
    private let inset: CGFloat = 16
    private let width: CGFloat = 260
    #endif
    private let channels = ["UCLA_DiR1FfKNvjuUpBHmylQ", "UCzR-rom72PHN9Zg7RML9EbA",
                            "UCSMOQeBJ2RAnuFungnQOxLg", "UCsooa4yRKGN_zEE8iknghZA"]
    init(query: String) { _query = State(initialValue: query) }
    private var term: String { query.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var visible: [TVVideo] {
        var seen = Set<String>()
        let pool = channels.map { feeds[$0] ?? [] }
        var combined = submitted == term ? results : []
        for index in 0..<15 {
            for channel in pool where index < channel.count {
                let v = channel[index]
                if term.isEmpty || (v.title + " " + v.channel).localizedStandardContains(term) { combined.append(v) }
            }
        }
        return combined.filter { $0.url != nil && seen.insert($0.id).inserted }
    }
    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 28) {
                #if os(tvOS)
                TVSearchField(prompt: "Search YouTube", text: $query)
                    .accessibilityIdentifier("youtubeSearch")
                #else
                TextField("Search YouTube", text: $query)
                    .textFieldStyle(.roundedBorder).submitLabel(.search)
                    .accessibilityIdentifier("youtubeSearch")
                    .onSubmit { if !term.isEmpty && (limited || results.isEmpty) { browser = term } }
                if !term.isEmpty {
                    Button { browser = term } label: { Label("Search all of YouTube", systemImage: "magnifyingglass") }
                        .bluefinActionStyle()
                }
                #endif
                HStack {
                    Text(term.isEmpty ? "Latest on YouTube" : limited ? "Results from featured channels" : "Search results")
                        .font(.title2.bold())
                    if busy || loading { ProgressView() }
                    Spacer()
                    #if os(tvOS)
                    if limited { Text("Full search needs YouTube access on your connected library.").font(.caption) }
                    #endif
                }
                if visible.isEmpty && !loading && !busy {
                    Text(term.isEmpty ? "Videos couldn’t load." : "No matching videos. Try another title or channel.")
                    Button("Try again") { retry += 1 }
                }
                LazyVGrid(columns: [GridItem(.adaptive(minimum: width), spacing: 34)], alignment: .leading, spacing: 36) {
                    ForEach(visible) { item in
                        Button {
                            guard let url = item.url else { return }
                            #if os(tvOS)
                            UIApplication.shared.open(url) { success in failedLaunch = !success }
                            #else
                            browser = url.absoluteString
                            #endif
                        } label: {
                            VStack(alignment: .leading, spacing: 12) {
                                Color.clear.aspectRatio(16/9, contentMode: .fit)
                                    .overlay {
                                        AsyncImage(url: URL(string: "https://i.ytimg.com/vi/" + item.id + "/hqdefault.jpg")) { image in
                                            image.resizable().scaledToFill()
                                        } placeholder: { EditionCover(title: item.title, credit: item.channel, kind: "video") }
                                    }.clipped().clipShape(RoundedRectangle(cornerRadius: 14))
                                Text(item.title).font(.headline).lineLimit(2).frame(height: 86, alignment: .topLeading)
                                Text(item.channel).font(.caption).lineLimit(1).foregroundStyle(.secondary)
                            }
                        }.bluefinMediaCardStyle()
                    }
                }
            }.padding(.horizontal, inset).padding(.vertical, 30)
        }
        .task(id: retry) {
            loading = true
            await withTaskGroup(of: (String,[TVVideo]).self) { group in
                for id in channels { group.addTask { (id, await ChannelEntries.recent(id)) } }
                for await (id, entries) in group where !Task.isCancelled { feeds[id] = entries }
            }
            loading = false
        }
        .task(id: [term, String(retry), String(describing: store.accountContext)]) {
            let text = term
            results = []; submitted = ""; limited = false; busy = false
            guard text.count >= 2 else { return }
            guard store.session != nil && !store.preview else { limited = true; return }
            do {
                try await Task.sleep(nanoseconds: 650_000_000)
                busy = true
                let page: YouTubeSearchResults = try await store.authenticated("youtubeSearch", fields: ["query": text])
                try Task.checkCancellation()
                guard text == term else { return }
                submitted = text; results = Array(page.items.prefix(20))
            } catch {
                guard !Task.isCancelled, text == term else { return }
                limited = true
            }
            busy = false
        }
        #if !os(tvOS)
        .sheet(isPresented: Binding(get: { browser != nil }, set: { if !$0 { browser = nil } })) {
            if let browser { YouTubePage(query: browser).ignoresSafeArea() }
        }
        #else
        .alert("YouTube playback is unavailable on this TV.", isPresented: $failedLaunch) { Button("OK") {} }
        #endif
        .bluefinScreenSurface()
    }
}
