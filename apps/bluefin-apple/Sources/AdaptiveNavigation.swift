import SwiftUI
import CoreGraphics

private struct BluefinShowHomeKey: EnvironmentKey {
    static let defaultValue: (() -> Void)? = nil
}
private struct BluefinConnectKey: EnvironmentKey {
    static let defaultValue: (() -> Void)? = nil
}
private struct BluefinExploreKey: EnvironmentKey {
    static let defaultValue: ((BluefinCategory) -> Void)? = nil
}

private struct BluefinLandscapeShelvesKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    var bluefinLandscapeShelves: Bool {
        get { self[BluefinLandscapeShelvesKey.self] }
        set { self[BluefinLandscapeShelvesKey.self] = newValue }
    }
    var bluefinExplore: ((BluefinCategory) -> Void)? {
        get { self[BluefinExploreKey.self] }
        set { self[BluefinExploreKey.self] = newValue }
    }
    var bluefinConnect: (() -> Void)? {
        get { self[BluefinConnectKey.self] }
        set { self[BluefinConnectKey.self] = newValue }
    }
    var bluefinShowHome: (() -> Void)? {
        get { self[BluefinShowHomeKey.self] }
        set { self[BluefinShowHomeKey.self] = newValue }
    }
}

/// Navigation follows the current scene, including resized and folded windows.
struct BluefinNavigation<Content: View>: View {
    private let content: Content
    #if os(tvOS)
    @State private var path: [MediaDestination] = []
    #endif
    init(@ViewBuilder content: () -> Content) { self.content = content() }
    @ViewBuilder var body: some View {
        if #available(iOS 16, tvOS 16, *) {
            #if os(tvOS)
            TVMediaNavigation(path: $path) { content }
            #else
            NavigationStack { content.bluefinNavigationChrome() }.bluefinScreenSurface()
            #endif
        } else {
            NavigationView { content }.navigationViewStyle(.stack).bluefinScreenSurface()
        }
    }
}

#if !os(tvOS)
struct BluefinTabBarVisibility: ViewModifier {
    let hidden: Bool

    @ViewBuilder func body(content: Content) -> some View {
        if #available(iOS 16, macCatalyst 16, visionOS 1, *) {
            content.toolbar(hidden ? .hidden : .automatic, for: .tabBar)
        } else {
            content
        }
    }
}

#endif

struct BluefinTabLayout {
    static var storageKey: String {
        #if os(tvOS) && targetEnvironment(simulator)
        if TVNavigationLayout.storageKey != TVNavigationLayout.preference {
            return TVNavigationLayout.storageKey + ".order"
        }
        #endif
        return "bluefin.tabOrder"
    }
    static let more = -1
    static let defaultOrder: [BluefinCategory] = [.home, .shows, .movies, .music, .sports, .liveTV,
                                                  .podcasts, .audiobooks, .books, .youtube]
    #if os(tvOS)
    static let visibleCount = 6
    #else
    static let visibleCount = 4
    #endif

    let order: [BluefinCategory]

    init(savedOrder: String) {
        var seen = Set<BluefinCategory>()
        let requested = savedOrder.split(separator: ",").compactMap { Int($0) }
            .compactMap(BluefinCategory.init(rawValue:))
        order = (requested + Self.defaultOrder).filter { seen.insert($0).inserted }
    }

    var overflow: ArraySlice<BluefinCategory> { order.dropFirst(Self.visibleCount) }

    func visible(compact: Bool) -> [BluefinCategory] {
        compact ? Array(order.prefix(Self.visibleCount)) : order
    }

    func selection(_ selected: Int, compact: Bool) -> Int {
        if compact && overflow.contains(where: { $0.rawValue == selected }) { return Self.more }
        if !compact && selected == Self.more { return BluefinCategory.home.rawValue }
        return selected
    }

    func moving(from offsets: IndexSet, to destination: Int) -> String {
        var updated = order
        updated.move(fromOffsets: offsets, toOffset: destination)
        return updated.map { String($0.rawValue) }.joined(separator: ",")
    }
}

#if os(tvOS)
struct TelevisionTabEditor: View {
    @Environment(\.dismiss) private var dismiss
    @Binding var order: String
    @State private var draft: BluefinTabLayout
    @State private var moving: BluefinCategory?
    @FocusState private var focus: BluefinCategory?

    init(order: Binding<String>) {
        _order = order
        _draft = State(initialValue: BluefinTabLayout(savedOrder: order.wrappedValue))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 22) {
            HStack {
                Text("Edit navigation").font(.title2.bold())
                Spacer()
                Button("Cancel") { dismiss() }.disabled(moving != nil)
                Button("Done") {
                    order = draft.order.map { String($0.rawValue) }.joined(separator: ",")
                    dismiss()
                }
                .disabled(moving != nil)
                .accessibilityIdentifier("saveTabs")
            }
            Text(moving == nil ? "Select a section to move it. The first six appear in navigation." :
                "Move up or down, then press Select to drop. Press Back to undo this move.")
                .font(.callout).foregroundStyle(.secondary)
            ScrollViewReader { reader in
                ScrollView {
                    VStack(spacing: 16) {
                        ForEach(draft.order) { item in
                            let index = draft.order.firstIndex(of: item) ?? 0
                            Button {
                                if moving == nil { beforeMove = draft }
                                moving = moving == nil ? item : nil
                            } label: {
                                HStack(spacing: 20) {
                                    Text(String(index + 1)).monospacedDigit().frame(width: 54)
                                    Image(systemName: item.symbol).frame(width: 54)
                                    Text(item.title)
                                    Spacer()
                                    Text(index < BluefinTabLayout.visibleCount ? "Pinned" : "More").font(.caption)
                                    Image(systemName: moving == item ? "arrow.up.arrow.down" : "line.3.horizontal")
                                }
                                .padding(.horizontal, 22).frame(height: 68)
                            }
                            .bluefinActionStyle()
                            .id(item)
                            .disabled(moving != nil && moving != item)
                            .focused($focus, equals: item)
                            .accessibilityIdentifier("reorder-\(item.id)")
                            .accessibilityValue("\(index + 1)")
                        }
                    }.padding(32)
                }
                .onMoveCommand { direction in
                    guard let item = moving, let i = draft.order.firstIndex(of: item),
                          direction == .up || direction == .down else { return }
                    let next = direction == .up ? i - 1 : i + 1
                    guard draft.order.indices.contains(next) else { return }
                    draft = BluefinTabLayout(savedOrder: draft.moving(from: IndexSet(integer: i), to: next > i ? next + 1 : next))
                    focus = item
                    reader.scrollTo(item, anchor: .center)
                }
            }
        }
        .frame(maxWidth: 1200)
        .padding(48)
        .onExitCommand {
            if let beforeMove, moving != nil { draft = beforeMove; moving = nil }
            else { dismiss() }
        }
    }

    @State private var beforeMove: BluefinTabLayout?
}
#else
/// The system tab view owns safe areas. Compact navigation uses an explicit
/// More destination so opening a nested screen always changes Bluefin's route.
struct BluefinNativeTabs<Content: View, More: View>: View {
    @Binding var selection: Int
    let compact: Bool
    let categories: [BluefinCategory]
    @ViewBuilder let content: (BluefinCategory) -> Content
    @ViewBuilder let more: () -> More

    @ViewBuilder var body: some View {
        if #available(iOS 18.0, macCatalyst 18.0, visionOS 2.0, *) {
            TabView(selection: $selection) {
                ForEach(categories) { category in
                    Tab(category.title, systemImage: category.symbol, value: category.rawValue) {
                        tabContent(category)
                    }
                }
                if compact {
                    Tab("More", systemImage: "ellipsis", value: BluefinTabLayout.more) { more() }
                }
            }
            .tabViewStyle(.sidebarAdaptable)
        } else {
            TabView(selection: $selection) {
                ForEach(categories) { category in
                    tabContent(category)
                        .tabItem { Label(category.title, systemImage: category.symbol) }
                        .tag(category.rawValue)
                }
                if compact {
                    more()
                        .tabItem { Label("More", systemImage: "ellipsis") }
                        .tag(BluefinTabLayout.more)
                }
            }
        }
    }

    @ViewBuilder private func tabContent(_ category: BluefinCategory) -> some View {
        if #available(iOS 17.0, macCatalyst 17.0, macOS 14.0, visionOS 1.0, *) {
            content(category)
                // Scroll margins reach through navigation containers and add to
                // the native tab bar and player safe area without moving either.
                .contentMargins(.bottom, 16, for: .scrollContent)
        } else {
            content(category)
                .safeAreaInset(edge: .bottom, spacing: 0) {
                    Color.clear.frame(height: 16)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
        }
    }
}
#endif

/// Expanded text needs a measured player height outside the native accessory slot.
enum BluefinPlayerPlacement {
    static func usesNativeAccessory(at textSize: DynamicTypeSize) -> Bool {
        #if os(iOS)
        if #available(iOS 26.0, macCatalyst 26.0, *) {
            return !textSize.isAccessibilitySize
        }
        #endif
        return false
    }
}

#if os(iOS)
/// Custom players use the native accessory's material and reserved content area.
struct BluefinNativeBottomAccessory<Accessory: View>: ViewModifier {
    let enabled: Bool
    @ViewBuilder let accessory: () -> Accessory
    @Environment(\.dynamicTypeSize) private var textSize

    private var usesNativeAccessory: Bool {
        enabled && BluefinPlayerPlacement.usesNativeAccessory(at: textSize)
    }

    @ViewBuilder func body(content: Content) -> some View {
        if #available(iOS 26.1, macCatalyst 26.1, *) {
            content.tabViewBottomAccessory(isEnabled: usesNativeAccessory) { accessory() }
        } else if #available(iOS 26.0, macCatalyst 26.0, *) {
            content.tabViewBottomAccessory {
                if usesNativeAccessory { accessory() }
            }
        } else {
            content
        }
    }
}
#endif

enum MediaDestination: Hashable {
    case detail(MediaItem)
    case searchResult(MediaItem, query: String, accountContext: UUID)
    case trailers(String)
    case collections
    case collection(title: String, parent: MediaItem?, types: String?)
    case related(title: String, list: RelatedMediaList)
    case movieFranchise(MovieFranchiseReference, MediaItem)
    case catalogMovie(HostedCatalogPage.Title)
    case account
    case trailerCatalog
    case channel(MediaItem)
    case channels
    case guide
    case musicCollection(MediaItem, type: String)
    case rights
    #if os(tvOS)
    case description(title: String, text: String)
    #endif

    @ViewBuilder func screen(back: (() -> Void)? = nil) -> some View {
        switch self {
        case .detail(let item): DetailView(item: item, onBack: back)
        case .searchResult(let item, let query, let context):
            HomeSearchDestination(item: item, query: query, accountContext: context, onBack: back)
        case .trailers(let id): TrailersDetailView(itemID: id, onBack: back)
        case .collections: LibrariesView().bluefinBackNavigation(back)
        case .collection(let title, let parent, let types):
            ItemGrid(title: title, parent: parent, includeItemTypes: types).bluefinBackNavigation(back)
        case .related(let title, let list):
            ItemGrid(title: title, parent: nil, relationship: list).bluefinBackNavigation(back)
        case .movieFranchise(let reference, let current):
            MovieFranchiseView(reference: reference, current: current).bluefinBackNavigation(back)
        case .catalogMovie(let movie):
            HostedCatalogDetail(item: movie).bluefinBackNavigation(back)
        case .account: SettingsView().bluefinBackNavigation(back)
        case .trailerCatalog: TrailersView(onBack: back)
        case .channel(let channel): LiveChannelView(channel: channel).bluefinBackNavigation(back)
        case .channels: LiveTVView().bluefinBackNavigation(back)
        case .guide:
            #if os(tvOS)
            if let back { LiveGuideView().onExitCommand(perform: back) }
            else { LiveGuideView() }
            #else
            LiveGuideView().bluefinBackNavigation(back)
            #endif
        case .musicCollection(let item, let type):
            MusicCollection(title: item.title, type: type, parent: item).bluefinBackNavigation(back)
        case .rights: AuthorizedUseView().bluefinBackNavigation(back)
        #if os(tvOS)
        case .description(let title, let text): TVDescriptionScreen(title: title, text: text).bluefinBackNavigation(back)
        #endif
        }
    }
}

struct MediaNavigationLink<Label: View>: View {
    let destination: MediaDestination
    @ViewBuilder let label: () -> Label

    var body: some View {
        #if os(tvOS)
        if #available(tvOS 16, *) {
            NavigationLink(value: destination, label: label)
        } else {
            NavigationLink(destination: destination.screen(), label: label)
        }
        #else
        NavigationLink(destination: destination.screen(), label: label)
        #endif
    }
}

/// One focus stop per card. Hold Select (or long-press) for secondary actions.
struct CardDetails<Destination: View>: ViewModifier {
    @ViewBuilder let destination: () -> Destination
    @State private var showing = false

    func body(content: Content) -> some View {
        content
            .contextMenu {
                Button { showing = true } label: { Label("Details", systemImage: "info.circle") }
            }
            .accessibilityAction(named: "Details") { showing = true }
            .background {
                NavigationLink(isActive: $showing, destination: destination) { EmptyView() }
                    .frame(width: 0, height: 0).hidden().accessibilityHidden(true)
            }
    }
}

struct MediaCardLink<CardLabel: View>: View {
    let item: MediaItem
    var query = ""
    @ViewBuilder let label: () -> CardLabel
    @EnvironmentObject private var store: LibraryStore

    private var destination: MediaDestination {
        query.isEmpty ? .detail(item) : .searchResult(item, query: query, accountContext: store.accountContext)
    }

    var body: some View {
        if item.playsVideoOnSelection {
            Button {
                let context = store.accountContext
                Task {
                    guard store.accountContext == context else { return }
                    await store.play(item)
                    if !query.isEmpty, store.accountContext == context {
                        await store.recordHomeSearch(query: query, selectedItem: item)
                    }
                }
            } label: { label() }
            .bluefinMediaCardStyle()
            .disabled(store.startingPlayback)
            .accessibilityHint(item.resumeTicks > 0 ? "Resumes video" : "Plays video")
            .modifier(CardDetails { destination.screen() })
        } else {
            MediaNavigationLink(destination: destination, label: label)
        }
    }
}

#if os(tvOS)
private struct TVDescriptionScreen: View {
    let title: String
    let text: String
    @Namespace private var readingFocus

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 24) {
                Text(title).font(.largeTitle.bold()).accessibilityAddTraits(.isHeader)
                ForEach(Array(Self.blocks(text).enumerated()), id: \.offset) { index, block in
                    Text(block)
                        .font(.body).lineSpacing(8)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.vertical, 10)
                        .focusable()
                        .prefersDefaultFocus(index == 0, in: readingFocus)
                }
            }
            .frame(maxWidth: 1160).frame(maxWidth: .infinity).padding(44)
            .focusSection()
        }
        .focusScope(readingFocus)
    }

    static func blocks(_ text: String) -> [String] {
        text.split(separator: "\n").flatMap { paragraph -> [String] in
            var remaining = paragraph
            var result: [String] = []
            while !remaining.isEmpty {
                let part = remaining.prefix(480)
                let end = part.endIndex == remaining.endIndex
                    ? part.endIndex : part.lastIndex(where: \.isWhitespace) ?? part.endIndex
                let boundary = end == remaining.startIndex ? part.endIndex : end
                let block = remaining[..<boundary].trimmingCharacters(in: .whitespaces)
                if !block.isEmpty { result.append(block) }
                remaining = remaining[boundary...].drop(while: \.isWhitespace)
            }
            return result
        }
    }
}

@available(tvOS 16, *)
struct TVMediaNavigation<Content: View>: View {
    @Binding var path: [MediaDestination]
    @ViewBuilder let content: () -> Content

    var body: some View {
        NavigationStack(path: $path) {
            content()
                .navigationDestination(for: MediaDestination.self) { destination in
                    destination.screen {
                        guard path.last == destination else { return }
                        path.removeLast()
                    }
                }
        }
    }
}

private struct TVBackControl: ViewModifier {
    @Environment(\.dismiss) private var dismiss
    @Environment(\.bluefinShowHome) private var showHome
    let action: (() -> Void)?
    private func goBack() {
        if let action { action() }
        else { dismiss() }
    }
    func body(content: Content) -> some View {
        content
            .safeAreaInset(edge: .top, spacing: 0) {
                HStack(spacing: BluefinTVLayout.controlSpacing) {
                    Button(action: goBack) { Label("Back", systemImage: "chevron.left") }
                        .accessibilityIdentifier("bluefinBack")
                    if let showHome {
                        Button(action: showHome) { Label("Home", systemImage: "house") }
                            .accessibilityIdentifier("bluefinHome")
                    }
                    Spacer()
                }
                .bluefinActionStyle()
                .padding(.horizontal, BluefinTVLayout.contentInset)
                .padding(.vertical, 12)
                .focusSection()
            }
            .onExitCommand(perform: goBack)
    }
}
#endif

private struct BluefinHomeControl: ViewModifier {
    @Environment(\.bluefinShowHome) private var showHome

    func body(content: Content) -> some View {
        content.toolbar {
            if let showHome {
                ToolbarItem(placement: .primaryAction) {
                    Button(action: showHome) { Label("Home", systemImage: "house") }
                        .accessibilityIdentifier("bluefinHome")
                }
            }
        }
    }
}

extension View {
    /// TV tasks need a landscape screen. Phones retain their native sheet and
    /// dismissal lifecycle, including picker-to-passkey handoffs.
    @ViewBuilder func bluefinUtilityPresentation<Item: Identifiable, Content: View>(
        item: Binding<Item?>, onDismiss: (() -> Void)? = nil,
        @ViewBuilder content: @escaping (Item) -> Content
    ) -> some View {
        #if os(tvOS)
        fullScreenCover(item: item, onDismiss: onDismiss) { destination in
            content(destination).background(BluefinBackground())
        }
        #else
        sheet(item: item, onDismiss: onDismiss, content: content)
        #endif
    }

    @ViewBuilder func bluefinUtilityPresentation<Content: View>(
        isPresented: Binding<Bool>, onDismiss: (() -> Void)? = nil,
        @ViewBuilder content: @escaping () -> Content
    ) -> some View {
        #if os(tvOS)
        fullScreenCover(isPresented: isPresented, onDismiss: onDismiss) {
            content().background(BluefinBackground())
        }
        #else
        sheet(isPresented: isPresented, onDismiss: onDismiss, content: content)
        #endif
    }

    /// One presented Connect route owns its Back and Done actions at every step.
    @ViewBuilder func bluefinConnectControls(back: (() -> Void)? = nil,
                                            done: @escaping () -> Void) -> some View {
        #if os(tvOS)
        safeAreaInset(edge: .top, spacing: 0) {
            HStack {
                if let back {
                    Button(action: back) { Label("Back", systemImage: "chevron.left") }
                        .accessibilityIdentifier("bluefinConnectBack")
                }
                Spacer()
                Button("Done", action: done).accessibilityIdentifier("bluefinConnectDone")
            }
            .bluefinActionStyle()
            .padding(.horizontal, BluefinTVLayout.contentInset).padding(.vertical, 12)
            .focusSection()
        }
        .onExitCommand { if let back { back() } else { done() } }
        #else
        navigationBarBackButtonHidden(back != nil)
            .toolbar {
                if let back {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(action: back) { Label("Back", systemImage: "chevron.left") }
                            .accessibilityIdentifier("bluefinConnectBack")
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done", action: done).accessibilityIdentifier("bluefinConnectDone")
                }
            }
        #endif
    }

    @ViewBuilder func bluefinNavigationChrome() -> some View {
        #if os(iOS)
        // Leave UIKit in charge of back gestures, titles and control contrast.
        // Both the scroll-edge and the scrolled state must let content through.
        if #available(iOS 26, *) {
            self.toolbarBackground(.hidden, for: .navigationBar, .tabBar)
                .scrollEdgeEffectHidden(true, for: .vertical)
        } else if #available(iOS 16, *) {
            self.toolbarBackground(.hidden, for: .navigationBar, .tabBar)
        } else { self }
        #else
        self
        #endif
    }

    /// A hero owns the top pixels. Other pages keep the same floating controls
    /// but start their first interactive row below the safe area.
    @ViewBuilder func bluefinFullBleedHero(_ active: Bool) -> some View {
        #if os(iOS)
        ignoresSafeArea(.container, edges: active ? .top : [])
        #else
        self
        #endif
    }

    @ViewBuilder func bluefinNavigationTitle(_ title: String, visible: Bool) -> some View {
        if visible { navigationTitle(title) }
        else { self }
    }

    @ViewBuilder func bluefinBackNavigation(_ action: (() -> Void)? = nil) -> some View {
        #if os(tvOS)
        modifier(TVBackControl(action: action))
        #else
        modifier(BluefinHomeControl())
        #endif
    }
}

struct TVWelcomeView: View {
    @EnvironmentObject private var store: LibraryStore
    @Environment(\.dismiss) private var dismiss
    @State private var meshPairing = false
    @State private var publicSearch = false
    @Namespace private var signInFocus
    #if os(iOS) && !targetEnvironment(macCatalyst)
    @ObservedObject private var watch = WatchCompanion.shared
    #endif

    private var maximumWidth: CGFloat {
        #if os(tvOS)
        680
        #else
        520
        #endif
    }
    private var inset: CGFloat {
        #if os(tvOS)
        80
        #else
        48
        #endif
    }

    var body: some View {
        BluefinNavigation {
            GeometryReader { geometry in
                ScrollView(.vertical, showsIndicators: false) {
                    VStack(spacing: 30) {
                        HStack(spacing: 16) {
                            BluefinMark().frame(width: 38, height: 38)
                            Text("bluefin").font(.system(size: 56, weight: .bold, design: .rounded))
                        }.accessibilityAddTraits(.isHeader)
                        VStack(spacing: 24) {
                            Text("Scan a Bluefin QR code or enter its connection code. bluefin automatically creates or reuses this device’s built-in identity key.")
                                .multilineTextAlignment(.center).foregroundStyle(.secondary)
                            Button { meshPairing = true } label: {
                                AccountActionLabel(title: store.requiresNativeReconnect
                                    ? "Reconnect saved library" : "Connect with QR or code", primary: true)
                            }
                            .accountButtonStyle(primary: true).accountDefaultFocus(signInFocus)
                            .accessibilityIdentifier("meshPairing")
                            .disabled(store.signingOut)
                            Button { publicSearch = true } label: { AccountActionLabel(title: "Search media") }
                                .accountButtonStyle().accessibilityIdentifier("publicTVSearch")
                            #if !os(tvOS)
                            Button { store.deviceMusicVisible = true } label: { AccountActionLabel(title: "Music on this device") }
                                .accountButtonStyle().accessibilityIdentifier("ownedMusicOpen")
                            #endif
                            if let problem = store.error {
                                Text(problem).font(.callout).foregroundStyle(.secondary)
                                    .multilineTextAlignment(.center)
                            }
                            #if os(iOS) && !targetEnvironment(macCatalyst)
                            if let problem = watch.cleanupProblem {
                                Text(problem).font(.footnote).foregroundStyle(.secondary)
                            }
                            #endif
                        }.accountFocusSection()
                        HStack(spacing: 24) {
                            if store.canExploreSampleLibrary {
                                Button { store.explore() } label: { AccountActionLabel(title: "Sample library") }
                                    .accountButtonStyle().accessibilityIdentifier("explorePreview")
                            }
                            MediaNavigationLink(destination: .rights) { AccountActionLabel(title: "Libraries and rights") }
                                .accountButtonStyle()
                        }.accountFocusSection()
                    }
                    .frame(width: min(maximumWidth, max(1, geometry.size.width - inset)))
                    .padding(.vertical, 34).frame(minHeight: geometry.size.height)
                    .frame(maxWidth: .infinity)
                }
            }
            .background(BluefinBackground()).accountFocusScope(signInFocus)
            .navigationTitle("bluefin Connect")
            #if os(tvOS)
            .bluefinBackNavigation { dismiss() }
            #else
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } } }
            #endif
        }
        .onChange(of: store.signedIn) { connected in if connected { dismiss() } }
        .sheet(isPresented: $meshPairing) { MeshPairingView().environmentObject(store) }
        .sheet(isPresented: $publicSearch) { PublicTitleSearchView() }
    }
}

private struct AccountActionLabel: View {
    let title: String
    var primary = false
    #if os(tvOS)
    @Environment(\.isFocused) private var focused
    @Environment(\.isEnabled) private var enabled
    #endif
    var body: some View {
        #if os(tvOS)
        Text(title)
            .font(.callout.weight(primary ? .semibold : .medium))
            .foregroundStyle(focused && enabled ? BluefinStyle.onPrimary : BluefinStyle.text.opacity(enabled ? 1 : 0.55))
            .padding(.horizontal, 24).padding(.vertical, 16)
            .frame(maxWidth: primary ? .infinity : nil)
            .background {
                if focused && enabled { BluefinSelection(shape: Capsule()) }
                else { Capsule().fill(BluefinStyle.secondaryBackground) }
            }
        #else
        Text(title).frame(maxWidth: primary ? .infinity : nil)
        #endif
    }
}

private extension View {
    @ViewBuilder func accountButtonStyle(primary: Bool = false) -> some View {
        #if os(tvOS)
        buttonStyle(.plain)
        #else
        if primary { bluefinActionStyle(primary: true) }
        else { buttonStyle(.bordered) }
        #endif
    }

    @ViewBuilder func accountFocusSection() -> some View {
        #if os(tvOS)
        focusSection()
        #else
        self
        #endif
    }

    @ViewBuilder func accountFocusScope(_ scope: Namespace.ID) -> some View {
        #if os(tvOS)
        focusScope(scope)
        #else
        self
        #endif
    }

    @ViewBuilder func accountDefaultFocus(_ scope: Namespace.ID) -> some View {
        #if os(tvOS)
        prefersDefaultFocus(true, in: scope)
        #else
        self
        #endif
    }
}

struct AccountOptions: Decodable, Sendable {
    var allowSignups = false
    var quickConnect = false
    var passkeys = false
}

struct AccountOptionsDiscovery: Sendable {
    var choices = AccountOptions()
    var discoveryFailed = false
}

struct AccountHTTP: Sendable {
    let server: String
    let device: String
    let allowHttp: Bool

    private struct StatusFailure: LocalizedError {
        let code: Int
        var errorDescription: String? { "Server returned HTTP \(code)." }
    }

    private final class StopRedirects: NSObject, URLSessionTaskDelegate {
        func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                        newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
            completionHandler(nil)
        }
    }

    private static let client: URLSession = {
        let settings = URLSessionConfiguration.ephemeral
        settings.httpShouldSetCookies = false
        settings.urlCache = nil
        settings.timeoutIntervalForRequest = 12
        settings.timeoutIntervalForResource = 18
        return URLSession(configuration: settings, delegate: StopRedirects(), delegateQueue: nil)
    }()

    func get<T: Decodable>(_ endpoint: String) async throws -> T {
        try JSONDecoder().decode(T.self, from: await request(endpoint, body: nil))
    }

    func discoverOptions() async -> AccountOptionsDiscovery {
        let discoveryFailed: Bool
        do {
            let options: AccountOptions = try await get("Bluefin/Accounts/Options")
            return AccountOptionsDiscovery(choices: options)
        } catch let failure as StatusFailure where failure.code == 404 || failure.code == 405 {
            discoveryFailed = false
        } catch {
            discoveryFailed = true
        }
        guard !Task.isCancelled else { return AccountOptionsDiscovery() }
        let legacy: Bool? = try? await get("QuickConnect/Enabled")
        return AccountOptionsDiscovery(choices: AccountOptions(quickConnect: legacy == true),
                                       discoveryFailed: discoveryFailed)
    }

    func post<T: Decodable>(_ endpoint: String, body: some Encodable) async throws -> T {
        try JSONDecoder().decode(T.self, from: await request(endpoint, body: JSONEncoder().encode(body)))
    }

    func write(_ endpoint: String, body: some Encodable) async throws {
        _ = try await request(endpoint, body: JSONEncoder().encode(body))
    }

    private func request(_ endpoint: String, body: Data?) async throws -> Data {
        guard let parts = URLComponents(string: server),
              let scheme = parts.scheme?.lowercased(),
              (scheme == "https" || (allowHttp && scheme == "http")),
              parts.host != nil, parts.user == nil, parts.password == nil,
              parts.query == nil, parts.fragment == nil, let base = parts.url else {
            throw BluefinError.message("Enter a valid server address.")
        }
        let url = endpoint.split(separator: "/").reduce(base) { $0.appendingPathComponent(String($1)) }
        #if os(tvOS)
        let platform = "Apple TV"
        #elseif os(visionOS)
        let platform = "Apple Vision Pro"
        #elseif targetEnvironment(macCatalyst)
        let platform = "Mac"
        #else
        let platform = "iOS"
        #endif
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData)
        request.setValue("MediaBrowser Client=\"Bluefin\", Device=\"\(platform)\", DeviceId=\"\(device)\", Version=\"0.1.0\"", forHTTPHeaderField: "Authorization")
        if let body {
            request.httpMethod = "POST"
            request.httpBody = body
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        let (data, response) = try await Self.client.data(for: request)
        guard let status = (response as? HTTPURLResponse)?.statusCode else {
            throw BluefinError.message("The server did not return an HTTP response.")
        }
        guard (200..<300).contains(status) else {
            throw StatusFailure(code: status)
        }
        guard data.count <= 65536 else { throw BluefinError.message("Server response too large.") }
        return data
    }
}

#if os(tvOS)
private struct HomeNavigationFocusKey: EnvironmentKey {
    static let defaultValue: (() -> Void)? = nil
}

extension EnvironmentValues {
    var focusHomeNavigation: (() -> Void)? {
        get { self[HomeNavigationFocusKey.self] }
        set { self[HomeNavigationFocusKey.self] = newValue }
    }
}

struct TVHomeView: View {
    @FocusState private var heroFocused: Bool
    @EnvironmentObject private var store: LibraryStore
    @Binding var shelfItem: MediaItem?
    @ObservedObject var sports: SportsStore

    private var shelfIsPresented: Binding<Bool> {
        Binding(get: { shelfItem != nil }, set: { if !$0 { shelfItem = nil } })
    }

    @ViewBuilder var body: some View {
        if #available(tvOS 16, *) {
            home.navigationDestination(isPresented: shelfIsPresented) {
                if let shelfItem { DetailView(item: shelfItem) }
            }
        } else {
            home.background {
                NavigationLink(isActive: shelfIsPresented) {
                    if let shelfItem { DetailView(item: shelfItem) }
                } label: { EmptyView() }
            }
        }
    }

    private var home: some View {
        GeometryReader { viewport in
            ScrollViewReader { scroll in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: BluefinTVLayout.sectionSpacing) {
                    if store.preview {
                        Label("Sample library", systemImage: "sparkles")
                            .font(.callout).foregroundStyle(.secondary)
                            .padding(.horizontal, BluefinTVLayout.contentInset)
                    }
                    if let featured = store.home.resume.first ?? store.home.featured {
                        FeaturedItem(item: featured, viewport: viewport.size)
                            .padding(.horizontal, BluefinTVLayout.contentInset)
                            .frame(maxWidth: .infinity)
                            .focusSection()
                            .focused($heroFocused)
                    }
                    if (store.loading || (!store.initialHomeLoaded && !store.preview)) && store.home.latest.isEmpty && store.home.resume.isEmpty && store.home.nextUp.isEmpty {
                        ProgressView("Loading your library").padding(.horizontal, BluefinTVLayout.contentInset)
                    }
                    if !store.home.resume.isEmpty { MediaShelf(title: "Continue watching", items: store.home.resume, landscape: true) }
                    if !store.home.nextUp.isEmpty { MediaShelf(title: "Up next", items: store.home.nextUp, landscape: true) }
                    HomeMediaShelves()
                    if let issue = store.libraryProblem {
                        VStack(alignment: .leading, spacing: 12) {
                            Label(issue, systemImage: "arrow.clockwise").font(.callout).foregroundStyle(.secondary).lineLimit(2)
                            Button("Refresh library") { Task { await store.refresh() } }.disabled(store.loading)
                        }.padding(.horizontal, BluefinTVLayout.contentInset)
                    }
                    if store.preview { HomePersonalSources() } else { HomeSourcesAndSports(sports: sports) }
                }.padding(.vertical, 24).id("home-start")
            }
            .onChange(of: heroFocused) { focused in
                if focused { scroll.scrollTo("home-start", anchor: .top) }
            }
            }
        }
        .background(BluefinBackground())
    }
}

struct TVEpisodeShelf: View {
    let parent: MediaItem
    var body: some View { SeriesContents(parent: parent) }
}

#endif

extension View {
    @ViewBuilder func bluefinMediaCardStyle() -> some View {
        #if os(tvOS)
        buttonStyle(TelevisionMediaStyle())
        #else
        buttonStyle(.plain)
        #endif
    }
}

#if os(tvOS)
/// A focus ring follows the actual content, including multi-line titles. The
/// highlight sits outside the artwork so captions stay legible on focus.
private struct TelevisionMediaStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        FocusedMediaLabel(label: configuration.label, pressed: configuration.isPressed)
    }

    private struct FocusedMediaLabel: View {
        @Environment(\.displayScale) private var displayScale
        let label: ButtonStyleConfiguration.Label
        let pressed: Bool
        @Environment(\.isFocused) private var focused
        @Environment(\.isEnabled) private var enabled
        @Environment(\.accessibilityReduceMotion) private var reduceMotion

        var body: some View {
            label
                .foregroundStyle(BluefinStyle.text)
                .contentShape(Rectangle())
                .background {
                    RoundedRectangle(cornerRadius: 18, style: .continuous)
                        .fill(BluefinStyle.brand.opacity(focused ? 0.19 : 0))
                        .padding(-6)
                }
                .overlay {
                    RoundedRectangle(cornerRadius: 18, style: .continuous)
                        .strokeBorder(BluefinGrain.paint(BluefinGrain.accent, scale: displayScale), lineWidth: 6)
                        .padding(-7)
                        .opacity(focused ? 1 : 0)
                        .allowsHitTesting(false)
                }
                .opacity(!enabled ? 0.55 : pressed ? 0.72 : 1)
                .scaleEffect(reduceMotion || !focused || pressed ? 1 : 1.025)
                .animation(reduceMotion ? nil : .easeOut(duration: 0.14), value: focused)
        }
    }
}
#endif
