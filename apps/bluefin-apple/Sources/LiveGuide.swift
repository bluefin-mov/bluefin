import SwiftUI

/// The account's channel and programme IDs remain the playback authority.
/// Channel pages are fetched near the viewport and evicted outside three pages.
struct LiveGuideView: View {
    @EnvironmentObject private var store: LibraryStore
    @Environment(\.bluefinCategoryIsActive) private var active
    @Environment(\.dynamicTypeSize) private var dynamicType
    #if os(tvOS)
    @ScaledMetric(relativeTo: .body) private var televisionRowHeight = TVGuideProgramText.rowHeight
    #endif
    @State private var pages: [Int: ChannelPage] = [:]
    @State private var requests: [Int: UUID] = [:]
    @State private var pageTasks: [Int: Task<Void, Never>] = [:]
    @State private var showRecordings = false
    @State private var total = 0
    @State private var anchorOffset = 0
    @State private var hours = Self.initialHours
    @Environment(\.scenePhase) private var phase
    @State private var followsNow = true
    @State private var windowStart = Self.initialStart()
    @State private var favorites = false
    @State private var reload = UUID()
    @State private var generation = UUID()
    @State private var loadedIdentity: String?
    @State private var loadedChannelScope: String?
    @State private var loadedReload: UUID?
    @State private var horizontalOffset: CGFloat = 0
    @State private var returningFromRight = false
    @State private var discovering = false
    #if os(tvOS)
    private struct GuideFocus: Hashable {
        let channel: String
        let slot: Int
    }
    @FocusState private var focus: GuideFocus?
    @State private var restoreRow: String?
    @State private var previousGuideFocus: GuideFocus?

    private func step(_ direction: Int, channel: MediaItem) {
        guard restoreRow == nil else { return }
        restoreRow = channel.Id
        moveWindow(direction)
    }
    #endif
    @State private var selectedProgram: GuideProgramSelection?
    @State private var selectedChannel: MediaItem?
    @State private var searching = false
    @State private var searchText = ""
    @State private var filter = ""
    @State private var matchingPrograms: [LiveProgram] = []
    @State private var searchFailure = false
    @State private var changedFavorites: [String: Bool] = [:]
    @State private var favoritePending = Set<String>()
    @State private var heldChannel: String?
    @AppStorage("bluefin.freeTV.favoriteChannels") private var publicFavorites = Data()
    @AppStorage(PublicLiveCatalog.enabledPreference) private var publicEnabled = true
    @AppStorage(PublicLiveDirectoryConfiguration.enabledKey) private var directoryEnabled = true
    @AppStorage(PublicLiveDirectoryConfiguration.countryKey) private var country = "unselected"
    @AppStorage(ExternalLibraryPreferences.key) private var customSources = "[]"
    @StateObject private var free = GuidePublicStore()
    @State private var libraryNames = Set<String>()

    private var publicRows: [PublicLiveChannel] {
        guard hasLibrary, !favorites, loadedChannelScope == channelScope else { return free.channels }
        return free.channels.filter { !libraryNames.contains($0.name.lowercased()) }
    }

    private var configuration: PublicLiveDirectoryConfiguration {
        .init(enabled: directoryEnabled, freeTVEnabled: publicEnabled,
              country: PublicCatalogRegion.codes.contains(country) ? country : "unselected")
    }
    private var hasLibrary: Bool { store.session != nil && !store.preview }
    private var saved: Set<String> {
        (try? JSONDecoder().decode(Set<String>.self, from: publicFavorites)) ?? []
    }
    private var publicKey: String {
        "\(configuration)|\(filter)|\(favorites)|\(favorites ? publicFavorites.count : 0)|\(reload)|\(active)"
    }
    private var hasPlaylists: Bool {
        ExternalLibraryPreferences.decode(customSources).contains { $0.descriptor.kind == "m3u" }
    }
    private func isFavorite(_ channel: MediaItem) -> Bool {
        if channel.Id.hasPrefix("public-live-") { return saved.contains(channel.Id) }
        return changedFavorites[channel.Id] ?? channel.UserData?.IsFavorite ?? false
    }
    private func toggleFavorite(_ channel: MediaItem) {
        let next = !isFavorite(channel)
        if channel.Id.hasPrefix("public-live-") {
            var ids = saved
            if next { ids.insert(channel.Id) } else { ids.remove(channel.Id) }
            if let data = try? JSONEncoder().encode(ids) { publicFavorites = data }
            return
        }
        guard favoritePending.insert(channel.Id).inserted else { return }
        let context = store.accountContext
        Task {
            defer { if context == store.accountContext { favoritePending.remove(channel.Id) } }
            do {
                try await store.setFavorite(channel, value: next)
                guard context == store.accountContext else { return }
                changedFavorites[channel.Id] = next
                if favorites { reload = UUID() }
            } catch {
                if context == store.accountContext { store.error = "Couldn’t update this channel’s favorite status." }
            }
        }
    }
    private func moveWindow(_ direction: Int) {
        returningFromRight = direction < 0
        followsNow = false
        windowStart = windowStart.addingTimeInterval(Double(direction * hours) * 3600)
    }

    private static let pageSize = 40
    private struct ProgramPage: Decodable { let Items: [LiveProgram]; let TotalRecordCount: Int? }
    private struct ChannelPage {
        var channels: [MediaItem]
        var programs: [String: [LiveProgram]] = [:]
        var complete = false
        var failure: String?
    }
    private static let initialHours = 2
    private static func initialStart() -> Date {
        let now = Date()
        guard let hour = Calendar.current.dateInterval(of: .hour, for: now)?.start else { return now }
        return now.timeIntervalSince(hour) >= 1800 ? hour.addingTimeInterval(1800) : hour
    }
    private var identity: String {
        "\(store.accountContext)|\(store.session.map(OfflineLibrary.identity) ?? "")|\(hours)|\(windowStart.timeIntervalSince1970)|\(favorites)|\(filter)|\(reload)"
    }
    private var channelScope: String {
        "\(store.accountContext)|\(store.session.map(OfflineLibrary.identity) ?? "")|\(favorites)|\(filter)"
    }
    private var rowHeight: CGFloat {
        #if os(tvOS)
        televisionRowHeight
        #else
        dynamicType.isAccessibilitySize ? 116 : 84
        #endif
    }
    private var failure: String? { pages[anchorOffset]?.failure ?? pages[0]?.failure }

    private var nowButton: some View {
        Button { returningFromRight = false; followsNow = true; windowStart = Self.initialStart(); reload = UUID() } label: {
            Label("Now", systemImage: "clock")
        }
        .accessibilityLabel("Now")
        .accessibilityIdentifier("guideNow")
        .accessibilityHint("Show the current time in the guide.")
    }

    var body: some View {
        VStack(spacing: 12) {
            controls
            if searching {
                #if os(tvOS)
                TVSearchField(prompt: "Find channels or programs", text: $searchText).padding(.horizontal, 36)
                #else
                TextField("Find channels or programs", text: $searchText)
                    .textFieldStyle(.roundedBorder).padding(.horizontal)
                #endif
            }
            if !matchingPrograms.isEmpty { searchMatches }
            if searchFailure { Text("Program search could not refresh.").font(.caption) }
            if !publicRows.isEmpty || free.hasNext || (loadedChannelScope == channelScope && total > 0) {
                schedule
            } else if free.loading || (hasLibrary && (!pageTasks.isEmpty || loadedIdentity != identity)) {
                ProgressView("Loading channels")
                Spacer()
            } else {
                EmptyLibrary(title: favorites ? "No favorite channels" : "No matching channels",
                    message: favorites ? "Hold a channel name in the guide to add it." : "Check your channel sources or try another search.", symbol: "tv")
                Spacer()
            }
            if let failure = failure ?? free.failure {
                HStack {
                    Text(failure).font(.caption)
                    Button("Retry") { reload = UUID() }.bluefinActionStyle()
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background(BluefinBackground())
        #if !os(tvOS)
        .navigationTitle("Guide")
        #endif
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("liveTVProgrammeGuide")
        #if os(tvOS)
        .onChange(of: focus) { next in
            defer { previousGuideFocus = next }
            guard let next, next.slot == -2, restoreRow == nil,
                  previousGuideFocus == GuideFocus(channel: next.channel, slot: -1) else { return }
            restoreRow = next.channel
            moveWindow(-1)
        }
        #endif
        .task(id: "\(identity)|\(active)") { startWindowIfNeeded() }
        .task(id: active && phase == .active && followsNow) {
            guard active, phase == .active, followsNow else { return }
            while !Task.isCancelled {
                let start = Self.initialStart()
                if windowStart != start { windowStart = start }
                do { try await Task.sleep(nanoseconds: 30_000_000_000) } catch { return }
            }
        }
        .task(id: publicKey) {
            guard active else { return }
            await free.load(configuration, query: filter, favorites: favorites ? saved : nil)
            while !Task.isCancelled {
                do { try await Task.sleep(nanoseconds: 900_000_000_000) } catch { return }
                if phase == .active { free.refreshListings() }
            }
        }
        .task(id: searchText) {
            do { try await Task.sleep(nanoseconds: 280_000_000) } catch { return }
            filter = String(searchText.trimmingCharacters(in: .whitespacesAndNewlines).prefix(64))
        }
        .task(id: "\(filter)|\(store.accountContext)|\(active)") {
            matchingPrograms = []; searchFailure = false
            guard active, hasLibrary, !filter.isEmpty else { return }
            do {
                let result: ProgramPage = try await store.authenticated("livePrograms", fields: [
                    "searchTerm": filter, "minEndDate": Date().ISO8601Format(), "limit": 40])
                guard !Task.isCancelled else { return }
                matchingPrograms = result.Items.filter { $0.ChannelId != nil && ($0.end ?? .distantPast) > Date() }
            } catch { if !Task.isCancelled { searchFailure = true } }
        }
        .onChange(of: store.accountContext) { _ in
            selectedChannel = nil; selectedProgram = nil; changedFavorites = [:]; favoritePending = []
        }
        .onDisappear { stopRequests() }
        .sheet(isPresented: $showRecordings) { DVRRecordingsView() }
        .sheet(isPresented: $discovering) {
            BluefinNavigation {
                GuideDiscovery(channels: pages.keys.sorted().flatMap { pages[$0]?.channels ?? [] },
                    programs: pages.values.flatMap { $0.programs.values.flatMap { $0 } },
                    country: $country, configuration: configuration)
            }
        }
        .sheet(item: $selectedChannel) { channel in
            BluefinNavigation {
                VStack(spacing: 24) {
                    Text(channel.title).font(.title2.bold())
                    Button { selectedChannel = nil; Task { await store.play(channel) } } label: {
                        Label("Watch live", systemImage: "play.fill")
                    }.bluefinActionStyle()
                    Button {
                        toggleFavorite(channel)
                    } label: {
                        Label(isFavorite(channel) ? "Remove from favorites" : "Add to favorites",
                            systemImage: isFavorite(channel) ? "star.fill" : "star")
                    }.bluefinActionStyle().disabled(favoritePending.contains(channel.Id))
                        .accessibilityIdentifier("guideToggleFavorite")
                    if let source = free.byID[channel.Id] {
                        NavigationLink(destination: PublicLiveChannelDetail(channel: source, programs: free.listings[channel.Id] ?? [])) {
                            Label("Station information", systemImage: "info.circle")
                        }.bluefinActionStyle()
                    } else {
                        MediaNavigationLink(destination: .channel(channel)) {
                            Label("Channel schedule", systemImage: "calendar")
                        }.bluefinActionStyle()
                    }
                    Button("Done") { selectedChannel = nil }.bluefinActionStyle()
                }.padding(24)
            }.environmentObject(store)
        }
        .bluefinRefresh { followsNow = true; windowStart = Self.initialStart(); reload = UUID() }
        .sheet(item: $selectedProgram) { selection in
            BluefinNavigation { GuideProgramDetails(selection: selection) }
                .environmentObject(store)
        }
    }

    private var searchMatches: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 18) {
                ForEach(matchingPrograms) { program in
                    Button {
                        guard let id = program.ChannelId else { return }
                        let channel = pages.values.flatMap(\.channels).first { MediaItem.matchesID($0.Id, id) }
                            ?? MediaItem(Id: id, Name: "Live TV", Type: "TvChannel")
                        selectedProgram = GuideProgramSelection(channel: channel, program: program, accountContext: store.accountContext)
                    } label: {
                        VStack(alignment: .leading) {
                            Text(program.title).font(.headline).lineLimit(1)
                            if let start = program.start { Text(start.formatted(date: .abbreviated, time: .shortened)).font(.caption) }
                        }.frame(maxWidth: 380).padding(12)
                    }.bluefinMediaCardStyle()
                }
            }.padding(.horizontal, 18)
        }
    }
    @ViewBuilder private var guideSearch: some View {
        Button {
            searching.toggle()
            if !searching { searchText = ""; filter = "" }
        } label: { Image(systemName: searching ? "xmark" : "magnifyingglass") }
            .accessibilityLabel(searching ? "Close search" : "Search Live TV")
            .accessibilityIdentifier("guideSearch")
        if hasPlaylists {
            NavigationLink(destination: List { SavedLiveLibrarySources() }) { Image(systemName: "list.bullet") }
                .accessibilityLabel("Saved playlists")
        }
    }

    private var discoverButton: some View {
        Button { discovering = true } label: {
            #if os(tvOS)
            Label("Explore", systemImage: "square.grid.2x2")
            #else
            Image(systemName: "square.grid.2x2")
            #endif
        }.accessibilityLabel("Explore live TV").accessibilityIdentifier("guideExplore")
    }

    @ViewBuilder private var controls: some View {
        #if os(tvOS)
        HStack(spacing: BluefinTVLayout.controlSpacing) {
            Button { followsNow = false; windowStart = windowStart.addingTimeInterval(-7200) } label: { Label("Earlier", systemImage: "chevron.left") }
            nowButton
            Button { followsNow = false; windowStart = windowStart.addingTimeInterval(7200) } label: { Label("Later", systemImage: "chevron.right") }
            Spacer()
            Text(windowStart.formatted(date: .abbreviated, time: .omitted)).foregroundStyle(.secondary)
                .accessibilityIdentifier("guideDate")
                .accessibilityValue(windowStart.ISO8601Format())
            Button(favorites ? "All channels" : "Favorites") { favorites.toggle() }
            Button("Recordings") { showRecordings = true }
            guideSearch
            discoverButton
            if store.sports.available {
                NavigationLink("Sports", destination: NativeSportsGuide(sports: store.sports).bluefinBackNavigation())
            }
        }
        .bluefinActionStyle()
        .padding(.horizontal, BluefinTVLayout.contentInset)
        .focusSection()
        #else
        VStack(spacing: 10) {
            Button { showRecordings = true } label: {
                Label("Recordings", systemImage: "record.circle").frame(maxWidth: .infinity)
            }.buttonStyle(.bordered)
            HStack(spacing: 12) {
                Menu {
                    ForEach(0..<7) { offset in
                        let day = Calendar.current.date(byAdding: .day, value: offset, to: Calendar.current.startOfDay(for: Date())) ?? Date()
                        Button {
                            followsNow = offset == 0
                            windowStart = offset == 0 ? Self.initialStart() : day
                        } label: {
                            if Calendar.current.isDate(day, inSameDayAs: windowStart) {
                                Label(day.formatted(date: .complete, time: .omitted), systemImage: "checkmark")
                            } else {
                                Text(day.formatted(date: .complete, time: .omitted))
                            }
                        }
                    }
                } label: {
                    Label(Calendar.current.isDateInToday(windowStart) ? "Today" :
                          windowStart.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day()),
                          systemImage: "calendar")
                }.accessibilityIdentifier("guideDay")
                Spacer(minLength: 8)
                discoverButton
                guideSearch
                Picker("Guide window", selection: $hours) {
                    Text("2 hours").tag(2)
                    Text("6 hours").tag(6)
                    Text("12 hours").tag(12)
                    Text("24 hours").tag(24)
                }.pickerStyle(.menu).fixedSize()
                Button { favorites.toggle() } label: {
                    Image(systemName: favorites ? "star.fill" : "star")
                }
                .accessibilityLabel(favorites ? "Show all channels" : "Show favorite channels")
            }
            HStack {
                Button { followsNow = false; windowStart = windowStart.addingTimeInterval(-Double(hours) * 3600) } label: {
                    Label("Earlier", systemImage: "chevron.left")
                }
                Spacer()
                nowButton
                Spacer()
                Button { followsNow = false; windowStart = windowStart.addingTimeInterval(Double(hours) * 3600) } label: {
                    Label("Later", systemImage: "chevron.right")
                }
            }
        }
        .padding(.horizontal, 18).font(.subheadline)
        #endif
    }

    private var schedule: some View {
        GeometryReader { viewport in
            #if os(tvOS)
            let channelWidth: CGFloat = 238
            let halfHourWidth = max(190, (viewport.size.width - channelWidth) / CGFloat(hours * 2))
            #else
            let channelWidth: CGFloat = dynamicType.isAccessibilitySize ? 132 : 100
            let halfHourWidth: CGFloat = dynamicType.isAccessibilitySize ? 210 : 160
            #endif
            let timelineWidth = max(viewport.size.width - channelWidth, CGFloat(hours * 2) * halfHourWidth)
            let contentWidth = channelWidth + timelineWidth
            TimelineView(.periodic(from: .now, by: 60)) { clock in
                ScrollViewReader { timeline in
                    ScrollView(.horizontal, showsIndicators: true) {
                        ScrollView(.vertical, showsIndicators: true) {
                            LazyVStack(spacing: 1, pinnedViews: [.sectionHeaders]) {
                                Section {
                                    ForEach(0..<(loadedChannelScope == channelScope ? total : 0), id: \.self) { index in
                                        scheduleRow(index, channelWidth: channelWidth, timelineWidth: timelineWidth,
                                                    visibleTimelineWidth: max(0, viewport.size.width - channelWidth), now: clock.date)
                                            .onAppear { rowAppeared(index) }
                                    }
                                    ForEach(publicRows) { channel in
                                        HStack(spacing: 0) {
                                            channelLabel(channel.item, width: channelWidth)
                                                .offset(x: horizontalOffset).zIndex(2)
                                            programRow(channel.item, programs: free.programs(channel.id), width: timelineWidth,
                                                visibleWidth: max(0, viewport.size.width - channelWidth), now: clock.date,
                                                loading: free.listings[channel.id] == nil && free.guideLoading)
                                        }
                                        .task(id: channel.id + String(free.revision)) {
                                            await free.appeared(channel.id)
                                        }
                                    }
                                    if free.loading { ProgressView("Loading public channels") }
                                    if free.hasNext {
                                        Button("More channels") { Task { await free.nextPage() } }.bluefinActionStyle()
                                    }
                                } header: {
                                    timeHeader(channelWidth: channelWidth, timelineWidth: timelineWidth)
                                }
                            }.frame(width: contentWidth)
                        }
                        .frame(width: contentWidth, height: viewport.size.height)
                        .id("guide-time-origin")
                        .background {
                            GeometryReader { position in
                                Color.clear.preference(key: GuideHorizontalOffset.self,
                                    value: position.frame(in: .named("bluefin-guide-horizontal")).minX)
                            }
                        }
                    }
                    .coordinateSpace(name: "bluefin-guide-horizontal")
                    .onPreferenceChange(GuideHorizontalOffset.self) { horizontalOffset = max(0, -$0) }
                    #if !os(tvOS)
                    .simultaneousGesture(DragGesture(minimumDistance: 28).onEnded { gesture in
                        let delta = gesture.translation
                        guard abs(delta.width) > max(46, abs(delta.height) * 1.4) else { return }
                        let extent = max(0, contentWidth - viewport.size.width)
                        if delta.width < 0 && horizontalOffset >= extent - 1 { moveWindow(1) }
                        else if delta.width > 0 && horizontalOffset <= 1 { moveWindow(-1) }
                    })
                    #endif
                    .onChange(of: windowStart) { _ in
                        timeline.scrollTo("guide-time-origin", anchor: returningFromRight ? .trailing : .leading)
                        returningFromRight = false
                    }
                    .onChange(of: hours) { _ in timeline.scrollTo("guide-time-origin", anchor: .leading) }
                    .onChange(of: reload) { _ in timeline.scrollTo("guide-time-origin", anchor: .leading) }
                }
            }
        }
        #if os(tvOS)
        .padding(.horizontal, BluefinTVLayout.contentInset).padding(.bottom, 10)
        #endif
    }

    private func timeHeader(channelWidth: CGFloat, timelineWidth: CGFloat) -> some View {
        HStack(spacing: 0) {
            Text("Channel").font(.caption.weight(.semibold))
                .frame(width: channelWidth, height: 40)
                .background(BluefinStyle.background)
                .offset(x: horizontalOffset).zIndex(2)
            HStack(spacing: 0) {
                ForEach(0..<(hours * 2), id: \.self) { offset in
                    Text(windowStart.addingTimeInterval(Double(offset) * 1800).formatted(date: .omitted, time: .shortened))
                        .font(.caption.monospacedDigit()).padding(.leading, 10)
                        .frame(width: timelineWidth / CGFloat(hours * 2), alignment: .leading)
                }
            }.frame(height: 40).background(BluefinStyle.background)
        }.accessibilityAddTraits(.isHeader)
    }

    @ViewBuilder private func scheduleRow(_ index: Int, channelWidth: CGFloat, timelineWidth: CGFloat, visibleTimelineWidth: CGFloat, now: Date) -> some View {
        let offset = (index / Self.pageSize) * Self.pageSize
        let local = index - offset
        if let page = pages[offset], page.channels.indices.contains(local) {
            let channel = page.channels[local]
            HStack(spacing: 0) {
                channelLabel(channel, width: channelWidth)
                    .offset(x: horizontalOffset).zIndex(2)
                programRow(channel, programs: LiveProgram.schedule(for: channel,
                    listings: page.programs[MediaItem.identityKey(channel.Id)] ?? []), width: timelineWidth,
                           visibleWidth: visibleTimelineWidth, now: now,
                           loading: !page.complete && page.failure == nil)
            }
            .frame(height: rowHeight)
            .overlay(alignment: .bottom) {
                Rectangle().fill(BluefinStyle.controlBorder.opacity(0.5)).frame(height: 1)
                    .allowsHitTesting(false).accessibilityHidden(true)
            }
        } else {
            HStack(spacing: 0) {
                Group {
                    if pages[offset]?.failure != nil {
                        Image(systemName: "tv.slash").foregroundStyle(.secondary).accessibilityHidden(true)
                    } else if pages[offset]?.complete == true {
                        VStack(spacing: 5) {
                            Text("Channel no longer available").font(.caption2).multilineTextAlignment(.center)
                            Button("Refresh") { reload = UUID() }.font(.caption2)
                        }.padding(.horizontal, 6)
                    } else { ProgressView().accessibilityLabel("Loading channel") }
                }
                .frame(width: channelWidth, height: rowHeight)
                .background(BluefinStyle.background).offset(x: horizontalOffset).zIndex(2)
                Color.clear.frame(width: timelineWidth, height: rowHeight)
                    .background(BluefinStyle.secondaryBackground.opacity(0.45))
            }
        }
    }

    @ViewBuilder private func channelLabel(_ channel: MediaItem, width: CGFloat) -> some View {
        #if os(tvOS)
        HStack(spacing: 0) {
            if !followsNow {
                Button { step(-1, channel: channel) } label: {
                    Image(systemName: "chevron.left").font(.caption).frame(width: 34, height: rowHeight - 16)
                }.guideButtonStyle(inset: 0)
                .accessibilityLabel("Earlier on " + channel.title)
                .focused($focus, equals: GuideFocus(channel: channel.Id, slot: -2))

            }
            stationButton(channel, width: width - (followsNow ? 0 : 34))
        }
        #else
        stationButton(channel, width: width)
        #endif
    }
    private func stationButton(_ channel: MediaItem, width: CGFloat) -> some View {
        Button {
            if heldChannel != channel.Id { selectedChannel = channel }
        } label: {
            #if os(tvOS)
            HStack(spacing: 12) {
                channelArt(channel)
                    .frame(width: 54, height: 42)
                Text([channel.Number, channel.title].compactMap { $0 }.joined(separator: " · "))
                    .font(.callout.weight(.medium)).lineLimit(2)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.horizontal, 12)
            .frame(width: max(0, width - 16), height: rowHeight - 16)
            #else
            VStack(spacing: 4) {
                channelArt(channel)
                    .frame(width: min(width - 20, 90), height: 36)
                Text([channel.Number, channel.title].compactMap { $0 }.joined(separator: " · "))
                    .font(.caption2.weight(.medium)).lineLimit(2)
            }
            .frame(width: width, height: rowHeight)
            #endif
        }.guideButtonStyle()
        .background(BluefinStyle.background)
        .overlay(alignment: .topTrailing) {
            if isFavorite(channel) {
                Image(systemName: "star.fill").font(.caption2).foregroundStyle(BluefinStyle.accent)
                    .padding(3).allowsHitTesting(false)
            }
        }
        .simultaneousGesture(LongPressGesture(minimumDuration: 0.55).onEnded { _ in
            heldChannel = channel.Id
            toggleFavorite(channel)
            Task {
                try? await Task.sleep(nanoseconds: 650_000_000)
                if heldChannel == channel.Id { heldChannel = nil }
            }
        })
        #if os(tvOS)
        .focused($focus, equals: GuideFocus(channel: channel.Id, slot: -1))
        .onMoveCommand { direction in
            if direction == .left && followsNow { step(-1, channel: channel) }
        }
        #endif
        .accessibilityHint("Select for options. Hold to change favorites. Move left for earlier listings.")
        .accessibilityIdentifier("guide-channel-" + channel.Id)
        .accessibilityLabel("\(channel.Number ?? "") \(channel.title)")
    }

    @ViewBuilder private func channelArt(_ channel: MediaItem) -> some View {
        if let source = free.byID[channel.Id] { PublicStationArt(channel: source) }
        else { Artwork(item: channel, thumbnailWidth: 160, contentMode: .fit) }
    }

    private func programRow(_ channel: MediaItem, programs: [LiveProgram], width: CGFloat, visibleWidth: CGFloat, now: Date, loading: Bool) -> some View {
        let timeline = GuideTimeline(start: windowStart, end: windowStart.addingTimeInterval(Double(hours) * 3600))
        let visibleStart = min(width, max(0, horizontalOffset))
        let visibleEnd = min(width, visibleStart + visibleWidth)
        let nowPosition = width * timeline.fraction(at: now)
        let elapsedWidth = max(0, min(visibleEnd, nowPosition) - visibleStart)
        let segments = timeline.segments(programs)
        let slots = segments.indices.filter { index in
            width * (timeline.fraction(at: segments[index].end) - timeline.fraction(at: segments[index].start)) >= 12
        }
        return HStack(spacing: 0) {
            ForEach(Array(segments.enumerated()), id: \.offset) { index, segment in
                let cellWidth = width * (timeline.fraction(at: segment.end) - timeline.fraction(at: segment.start))
                programCell(segment, channel: channel, width: cellWidth, now: now, loading: loading)
                    #if os(tvOS)
                    .focused($focus, equals: GuideFocus(channel: channel.Id, slot: index))
                    .onMoveCommand { direction in
                        if direction == .right && index == slots.last { step(1, channel: channel) }
                    }
                    .accessibilityHint(index == slots.last ? "Move right for later listings." : "")
                    #endif
            }
        }
        .frame(width: width, height: rowHeight)
        #if os(tvOS)
        .task(id: windowStart) {
            guard restoreRow == channel.Id, let first = slots.first else { return }
            try? await Task.sleep(nanoseconds: 80_000_000)
            guard !Task.isCancelled, restoreRow == channel.Id else { return }
            focus = GuideFocus(channel: channel.Id, slot: first)
            restoreRow = nil
        }
        #endif
        .background(alignment: .leading) {
            // Paint behind programme labels, only across the visible elapsed interval.
            BluefinMaterial(tile: BluefinGrain.accent)
                .frame(width: elapsedWidth, height: rowHeight).clipped()
                .offset(x: visibleStart).allowsHitTesting(false).accessibilityHidden(true)
        }
        .background(BluefinStyle.secondaryBackground)
    }

    @ViewBuilder private func programCell(_ segment: GuideTimeline.Segment, channel: MediaItem, width: CGFloat, now: Date, loading: Bool) -> some View {
        let program = segment.program
        let active = program.map { ($0.start ?? .distantFuture) <= now && ($0.end ?? .distantPast) > now } ?? false
        let radio = channel.Id.hasPrefix("public-live-rp-")
        let title = program?.title ?? (radio ? "Listen to \(channel.title)" : "Watch \(channel.title)")
        let episode = program?.EpisodeTitle?.trimmingCharacters(in: .whitespacesAndNewlines)
        let subtitle = program == nil ? (radio ? "Live radio" : loading ? "Loading schedule…" : "No listing")
            : (episode?.isEmpty == false ? episode : nil) ?? (active ? "On now" : "")
        let duration = max(1, segment.end.timeIntervalSince(segment.start))
        let elapsed = width * CGFloat(min(1, max(0, now.timeIntervalSince(segment.start) / duration)))
        if width < 12 {
            Color.clear.frame(width: width, height: rowHeight)
        } else if let program {
            Button { selectedProgram = GuideProgramSelection(channel: channel, program: program, accountContext: store.accountContext) } label: {
                programLabel(title: title, subtitle: subtitle, width: width, elapsed: elapsed)
            }.guideButtonStyle(inset: min(8, width / 2))
                .accessibilityLabel("\(title), \(subtitle), \(segment.start.formatted(date: .omitted, time: .shortened)), \(channel.title)")
                .accessibilityValue(active ? "On now" : "")
                .contextMenu {
                    Button("Watch channel") { Task { await store.play(channel) } }
                    Button("Programme details") {
                        selectedProgram = GuideProgramSelection(channel: channel, program: program, accountContext: store.accountContext)
                    }
                }
        } else {
            Button { Task { await store.play(channel) } } label: {
                programLabel(title: title, subtitle: subtitle, width: width, elapsed: elapsed)
            }.guideButtonStyle(inset: min(8, width / 2)).disabled(store.startingPlayback)
                .accessibilityLabel("\(title), \(subtitle)")
        }
    }

    @ViewBuilder private func programLabel(title: String, subtitle: String, width: CGFloat, elapsed: CGFloat) -> some View {
        #if os(tvOS)
        let inset = min(8, width / 2)
        #else
        let inset: CGFloat = 0
        #endif
        let label = programText(title: title, subtitle: subtitle, width: width)
        // Keep both parts of a title readable as the fill passes behind it.
        label.overlay(alignment: .leading) {
            if elapsed > inset {
                label.foregroundStyle(BluefinStyle.deepNavy)
                    .mask(alignment: .leading) { Rectangle().frame(width: elapsed - inset) }
                    .accessibilityHidden(true).allowsHitTesting(false)
            }
        }
    }

    @ViewBuilder private func programText(title: String, subtitle: String, width: CGFloat) -> some View {
        #if os(tvOS)
        TVGuideProgramText(title: title, subtitle: subtitle)
            .frame(width: max(0, width - 16), height: rowHeight - 16, alignment: .leading)
            .clipped()
        #else
        VStack(alignment: .leading, spacing: 5) {
            Text(title).font(.subheadline.weight(.semibold)).lineLimit(2)
            if !subtitle.isEmpty { Text(subtitle).font(.caption).foregroundStyle(.secondary).lineLimit(2) }
        }
        .padding(.horizontal, 10).frame(width: max(0, width - 1), height: rowHeight, alignment: .leading)
        .clipped()
        .overlay(alignment: .trailing) {
            Rectangle().fill(BluefinStyle.controlBorder.opacity(0.5)).frame(width: 1)
                .allowsHitTesting(false).accessibilityHidden(true)
        }
        .padding(.trailing, 1)
        .contentShape(Rectangle())
        #endif
    }

    private func startWindowIfNeeded() {
        guard active else { stopRequests(); return }
        guard !store.preview, store.session != nil else {
            stopRequests(); pages = [:]; total = 0; loadedIdentity = identity
            return
        }
        if loadedIdentity != identity {
            stopRequests()
            generation = UUID()
            if loadedChannelScope != channelScope {
                libraryNames = []
                pages = [:]
                total = 0
                anchorOffset = 0
            } else if loadedReload != reload {
                // Refresh data without changing the channel scroll position.
                pages = [:]
            } else {
                // A different day/window keeps the same channel rows and offset.
                for offset in Array(pages.keys) {
                    pages[offset]?.programs = [:]
                    pages[offset]?.complete = false
                    pages[offset]?.failure = nil
                }
            }
            loadedIdentity = identity
            loadedChannelScope = channelScope
            loadedReload = reload
        }
        requestPage(anchorOffset)
        for offset in pages.keys where offset != anchorOffset { requestPage(offset) }
    }

    private func rowAppeared(_ index: Int) {
        guard active else { return }
        let offset = (index / Self.pageSize) * Self.pageSize
        anchorOffset = offset
        requestPage(offset)
        let local = index - offset
        if local >= Self.pageSize - 8 && offset + Self.pageSize < total { requestPage(offset + Self.pageSize) }
        if local < 8 && offset > 0 { requestPage(offset - Self.pageSize) }
        let retained = GuidePageRetention.offsets(around: offset, pageSize: Self.pageSize)
        for stale in Array(pages.keys) where !retained.contains(stale) { pages[stale] = nil }
        for stale in Array(pageTasks.keys) where !retained.contains(stale) {
            pageTasks.removeValue(forKey: stale)?.cancel()
            requests[stale] = nil
        }
    }

    private func requestPage(_ offset: Int, retry: Bool = false) {
        guard active, offset >= 0, pageTasks[offset] == nil, !store.preview, store.session != nil else { return }
        guard retry || (pages[offset]?.complete != true && pages[offset]?.failure == nil) else { return }
        let request = UUID()
        let scope = generation
        requests[offset] = request
        if retry { pages[offset]?.failure = nil }
        pageTasks[offset] = Task { await fetchPage(offset, request: request, scope: scope) }
    }

    private func stopRequests() {
        let pending = Array(pageTasks.values)
        requests = [:]
        pageTasks = [:]
        for task in pending { task.cancel() }
    }

    private func fetchPage(_ offset: Int, request: UUID, scope: UUID) async {
        guard let session = store.session else { return }
        let account = OfflineLibrary.identity(session)
        func current() -> Bool {
            active && generation == scope && requests[offset] == request && loadedIdentity == identity
                && store.session.map(OfflineLibrary.identity) == account && !Task.isCancelled
        }
        defer {
            if requests[offset] == request {
                pageTasks[offset] = nil
                requests[offset] = nil
            }
        }
        do {
            var channels = pages[offset]?.channels ?? []
            if channels.isEmpty {
                var fields: [String: Any] = ["startIndex": offset, "limit": Self.pageSize]
                if favorites { fields["isFavorite"] = true }
                if !filter.isEmpty { fields["searchTerm"] = filter }
                let response: ItemPage = try await RustBridge.call("liveChannels", session: session, fields: fields)
                guard current() else { return }
                channels = response.Items
                libraryNames.formUnion(channels.map { $0.title.lowercased() })
                if let reported = response.TotalRecordCount { total = max(0, reported) }
                else if channels.count < Self.pageSize { total = offset + channels.count }
                else { total = max(total, offset + channels.count + Self.pageSize) }
                pages[offset] = ChannelPage(channels: channels)
            }
            guard !channels.isEmpty else { pages[offset]?.complete = true; return }
            let minimum = windowStart.ISO8601Format()
            let maximum = windowStart.addingTimeInterval(Double(hours) * 3600).ISO8601Format()
            var programOffset = 0
            var seen: Set<String> = []
            var programs: [LiveProgram] = []
            while programOffset < 10_000 {
                let response: ProgramPage = try await RustBridge.call("livePrograms", session: session, fields: [
                    "channelIds": channels.map(\.Id), "startIndex": programOffset, "limit": 200,
                    "minEndDate": minimum, "maxStartDate": maximum
                ])
                guard current() else { return }
                programs += response.Items.filter { seen.insert(MediaItem.identityKey($0.Id)).inserted }
                programOffset += response.Items.count
                pages[offset]?.programs = Dictionary(grouping: programs, by: { MediaItem.identityKey($0.ChannelId ?? "") })
                if response.Items.isEmpty || (response.TotalRecordCount.map { programOffset >= $0 } ?? (response.Items.count < 200)) {
                    pages[offset]?.complete = true
                    return
                }
            }
            pages[offset]?.complete = true
            pages[offset]?.failure = "This window has more listings. Choose a shorter guide window to see the complete schedule."
        } catch is CancellationError {
        } catch {
            if current() {
                if pages[offset] == nil { pages[offset] = ChannelPage(channels: []) }
                pages[offset]?.failure = pages[offset]?.channels.isEmpty == false
                    ? "The program schedule couldn’t refresh."
                    : "Channels couldn’t load from this connection."
            }
        }
    }
}

private struct GuideDiscovery: View {
    let channels: [MediaItem]
    let programs: [LiveProgram]
    @Binding var country: String
    let configuration: PublicLiveDirectoryConfiguration
    @StateObject private var catalog = GuidePublicStore()
    @EnvironmentObject private var store: LibraryStore
    @Environment(\.dismiss) private var dismiss
    @State private var category = "All"
    @State private var query = ""
    @State private var order = "On now"
    private let categories = ["All", "News", "Sports", "Movies", "Music", "Documentary",
                              "Entertainment", "Education", "Kids", "Lifestyle", "Culture", "Travel"]
    private var term: String {
        query.trimmingCharacters(in: .whitespacesAndNewlines)
    }
    private var directoryQuery: String { term.isEmpty && category != "All" ? category : term }
    private func lineup(_ now: Date) -> [(station: MediaItem, title: String?)] {
        var seen = Set<String>()
        let byChannel = Dictionary(grouping: programs, by: { MediaItem.identityKey($0.ChannelId ?? "") })
        var result: [(station: MediaItem, title: String?)] = []
        for station in channels + catalog.channels.map(\.item) {
            let source = catalog.byID[station.Id]
            let schedule = source == nil ? (byChannel[MediaItem.identityKey(station.Id)] ?? []) : catalog.programs(station.Id)
            let airing = schedule.first { ($0.start ?? .distantFuture) <= now && now < ($0.end ?? .distantPast) }
            let current = airing?.title ?? station.CurrentProgram?.title
            let fields = [station.title, current ?? "", source?.country ?? "", source?.categories?.joined(separator: " ") ?? ""]
            guard (term.isEmpty || fields.contains(where: { $0.localizedStandardContains(term) })),
                  (category == "All" || fields.contains(where: { $0.localizedStandardContains(category) })),
                  seen.insert(station.title.lowercased()).inserted else { continue }
            result.append((station, current))
        }
        return result.sorted { a, b in
            if order == "On now", (a.title == nil) != (b.title == nil) { return a.title != nil }
            return a.station.title.localizedStandardCompare(b.station.title) == .orderedAscending
        }
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 18) {
                HStack {
                    Text("Explore live TV").font(.title2.bold())
                    Spacer()
                    Button("Done") { dismiss() }.bluefinActionStyle()
                }
                #if os(tvOS)
                TVSearchField(prompt: "Channel, show or region", text: $query)
                #else
                TextField("Channel, show or region", text: $query).textFieldStyle(.roundedBorder)
                #endif
                HStack {
                    CatalogChoice(title: "Category", symbol: "rectangle.grid.2x2", selection: $category,
                                  options: categories, name: { $0 })
                    CatalogChoice(title: "Order", symbol: "arrow.up.arrow.down", selection: $order,
                                  options: ["On now", "Channel A–Z"], name: { $0 })
                }
                if configuration.enabled && configuration.freeTVEnabled {
                    PublicCountrySelectionLink(title: "Public channels", unselectedTitle: "Choose region", country: $country)
                        .bluefinActionStyle()
                }
                TimelineView(.periodic(from: .now, by: 60)) { clock in
                    let results = lineup(clock.date)
                    LazyVStack(alignment: .leading, spacing: 12) {
                        ForEach(results, id: \.station.Id) { entry in
                            Button {
                                dismiss()
                                Task { await store.play(entry.station) }
                            } label: {
                                HStack(spacing: 16) {
                                    Group {
                                        if let source = catalog.byID[entry.station.Id] { PublicStationArt(channel: source) }
                                        else { Artwork(item: entry.station, thumbnailWidth: 180, contentMode: .fit) }
                                    }.frame(width: 78, height: 52)
                                    VStack(alignment: .leading, spacing: 4) {
                                        Text(entry.title ?? entry.station.title).font(.headline).lineLimit(2)
                                        if entry.title != nil { Text(entry.station.title).font(.caption) }
                                    }
                                    Spacer()
                                    Image(systemName: "play.fill")
                                }
                            }
                            .bluefinActionStyle()
                            .task(id: entry.station.Id + String(catalog.revision)) { await catalog.appeared(entry.station.Id) }
                        }
                        if results.isEmpty && !catalog.loading { Text("No matching stations here.") }
                    }
                }
                if catalog.loading { ProgressView() }
                else if catalog.hasNext {
                    Button("More channels") { Task { await catalog.nextPage() } }.bluefinActionStyle()
                }
                if let failure = catalog.failure { Text(failure) }
            }.padding(24)
        }
        .bluefinScreenSurface()
        .task(id: "\(configuration)|\(directoryQuery)") {
            do { try await Task.sleep(nanoseconds: 300_000_000) } catch { return }
            await catalog.load(configuration, query: directoryQuery, favorites: nil)
        }
    }
}

private struct GuideHorizontalOffset: PreferenceKey {
    static var defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) { value = nextValue() }
}

private struct GuideProgramSelection: Identifiable {
    let channel: MediaItem
    let program: LiveProgram
    let accountContext: UUID
    var id: String { program.Id }
}

private struct GuideProgramDetails: View {
    let selection: GuideProgramSelection
    @EnvironmentObject private var store: LibraryStore
    @Environment(\.dismiss) private var dismiss
    private var program: LiveProgram { selection.program }
    private var isCurrentAccount: Bool { store.accountContext == selection.accountContext }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Text(program.title).font(.largeTitle.bold()).accessibilityAddTraits(.isHeader)
                if let episode = program.EpisodeTitle, !episode.isEmpty {
                    Text(episode).font(.title3).foregroundStyle(.secondary)
                }
                Text([selection.channel.Number, selection.channel.title].compactMap { $0 }.joined(separator: " · "))
                    .font(.subheadline).foregroundStyle(.secondary)
                if let start = program.start, let end = program.end {
                    Text("\(start.formatted(date: .abbreviated, time: .shortened)) – \(end.formatted(date: .omitted, time: .shortened))")
                        .font(.subheadline.monospacedDigit())
                }
                if let overview = program.Overview, !overview.isEmpty { Text(overview) }
                Button { Task { if isCurrentAccount { await store.play(selection.channel) } } } label: {
                    Label("Watch channel live", systemImage: "play.fill")
                }
                .bluefinActionStyle(primary: true)
                .disabled(!isCurrentAccount || store.startingPlayback)
                if !selection.channel.Id.hasPrefix("public-live-") {
                    GuideRecording(programID: program.Id, channelID: selection.channel.Id,
                                   start: program.start, end: program.end, timer: program.TimerId)
                    MediaNavigationLink(destination: .channel(selection.channel)) { Label("Channel schedule", systemImage: "list.bullet") }
                        .bluefinActionStyle().disabled(!isCurrentAccount)
                }
            }.padding(24).frame(maxWidth: 760, alignment: .leading).frame(maxWidth: .infinity)
        }
        .background(BluefinBackground())
        .toolbar {
            ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
        }
        .task(id: store.accountContext) { if !isCurrentAccount { dismiss() } }
    }
}

enum GuidePageRetention {
    static func offsets(around offset: Int, pageSize: Int) -> Set<Int> {
        guard offset >= 0, pageSize > 0 else { return [] }
        let page = (offset / pageSize) * pageSize
        return Set([page - pageSize, page, page + pageSize].filter { $0 >= 0 })
    }
}

/// Clips server intervals onto one shared timeline; gaps remain honest gaps.
struct GuideTimeline {
    struct Segment: Identifiable {
        let start: Date
        let end: Date
        let program: LiveProgram?
        var id: Date { start }
    }
    let start: Date
    let end: Date
    private var duration: TimeInterval { end.timeIntervalSince(start) }
    func fraction(at time: Date) -> Double {
        guard duration > 0 else { return 0 }
        return min(1, max(0, time.timeIntervalSince(start) / duration))
    }
    func segments(_ programs: [LiveProgram]) -> [Segment] {
        guard start < end else { return [] }
        let candidates = programs.compactMap { program -> Segment? in
            guard let starts = program.start, let ends = program.end, starts < ends,
                  starts < end, ends > start else { return nil }
            return .init(start: max(start, starts), end: min(end, ends), program: program)
        }.sorted {
            if $0.start != $1.start { return $0.start < $1.start }
            if $0.end != $1.end { return $0.end < $1.end }
            return ($0.program?.Id ?? "") < ($1.program?.Id ?? "")
        }
        var cursor = start
        var result: [Segment] = []
        for candidate in candidates where candidate.end > cursor {
            if candidate.start > cursor { result.append(.init(start: cursor, end: candidate.start, program: nil)) }
            result.append(.init(start: max(cursor, candidate.start), end: candidate.end, program: candidate.program))
            cursor = candidate.end
        }
        if cursor < end { result.append(.init(start: cursor, end: end, program: nil)) }
        return result
    }
}

private extension View {
    @ViewBuilder func guideButtonStyle(inset: CGFloat = 8) -> some View {
        #if os(tvOS)
        buttonStyle(GuideFocusStyle()).padding(inset)
        #else
        buttonStyle(.plain)
        #endif
    }
}

#if os(tvOS)
struct TVGuideProgramText: View {
    static let rowHeight: CGFloat = 128
    let title: String
    let subtitle: String

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(title).font(.subheadline.weight(.semibold)).lineLimit(2)
            if !subtitle.isEmpty {
                Text(subtitle).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
        }
        .padding(.horizontal, 12)
    }
}
#endif


#if os(tvOS)
private struct GuideFocusStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View { Face(label: configuration.label) }
    private struct Face: View {
        let label: ButtonStyleConfiguration.Label
        @Environment(\.isFocused) private var focused
        var body: some View {
            label.foregroundStyle(focused ? BluefinStyle.deepNavy : BluefinStyle.text)
                .background {
                    if focused {
                        BluefinSelection(shape: RoundedRectangle(cornerRadius: 14))
                    }
                }
                .overlay {
                    if focused {
                        RoundedRectangle(cornerRadius: 14)
                            .strokeBorder(BluefinStyle.deepNavy, lineWidth: 3)
                            .allowsHitTesting(false)
                    }
                }.contentShape(Rectangle())
        }
    }
}
#endif

/// Keep public URLs and programme identities out of account requests. Directory
/// pages and schedules are loaded as their rows approach the viewport.
@MainActor final class GuidePublicStore: ObservableObject {
    @Published private(set) var channels: [PublicLiveChannel] = []
    @Published private(set) var listings: [String: [PublicGuideProgram]] = [:]
    @Published private(set) var failure: String?
    @Published private(set) var loading = false
    @Published private(set) var guideLoading = false
    @Published private(set) var hasNext = false
    private(set) var byID: [String: PublicLiveChannel] = [:]
    @Published private(set) var revision = 0
    private var configuration: PublicLiveDirectoryConfiguration?
    private var query = ""
    private var cursor: String?
    private var visited = Set<String>()
    private var requested = Set<String>()
    private var guideTasks: [Task<Void, Never>] = []
    private var outstanding = 0

    func load(_ config: PublicLiveDirectoryConfiguration, query: String, favorites: Set<String>?) async {
        revision += 1
        let generation = revision
        guideTasks.forEach { $0.cancel() }; guideTasks = []; requested = []
        outstanding = 0; guideLoading = false
        channels = []; byID = [:]; listings = [:]; failure = nil
        cursor = nil; visited = []; hasNext = false; loading = false
        configuration = config; self.query = query
        guard config.freeTVEnabled else { return }
        loading = true
        if let favorites {
            for id in favorites.sorted() {
                if let station = try? await PublicLiveCatalog.resolve(id) {
                    guard revision == generation, !Task.isCancelled else { return }
                    if query.isEmpty || station.name.localizedStandardContains(query) { append([station]) }
                }
                guard revision == generation, !Task.isCancelled else { return }
            }
            loading = false
        } else {
            let broadcasts = (try? await PublicLiveCatalog.channels()) ?? []
            guard revision == generation, !Task.isCancelled else { return }
            let fixed = broadcasts.filter { query.isEmpty || $0.name.localizedStandardContains(query) }
            append(fixed.filter { !$0.id.hasPrefix("public-live-rp-") })
            loading = false
            if config.enabled {
                hasNext = true
                await nextPage()
            }
            guard revision == generation, !Task.isCancelled else { return }
            append(fixed.filter { $0.id.hasPrefix("public-live-rp-") })
        }
    }

    private func append(_ stations: [PublicLiveChannel]) {
        for station in stations where byID[station.id] == nil {
            byID[station.id] = station
            channels.append(station)
        }
    }
    func nextPage() async {
        guard hasNext, let configuration, !loading else { return }
        let generation = revision
        loading = true
        defer { if revision == generation { loading = false } }
        do {
            let page = try await PublicLiveDirectoryAPI.page(configuration: configuration, query: query, cursor: cursor)
            guard revision == generation, !Task.isCancelled else { return }
            append(page.items)
            cursor = page.nextCursor
            hasNext = cursor.map { visited.insert($0).inserted } ?? false
            failure = nil
        } catch {
            if revision == generation && !Task.isCancelled {
                failure = "Public channels couldn’t refresh."
                hasNext = false
            }
        }
    }
    func refreshListings() {
        guard !guideLoading else { return }
        requested = []
        guideTasks = []
        revision += 1
    }
    func appeared(_ id: String) async {
        guard let index = channels.firstIndex(where: { $0.id == id }) else { return }
        let start = index / 20 * 20
        let ids = channels.dropFirst(start).prefix(20).map(\.id).filter { requested.insert($0).inserted }
        if !ids.isEmpty {
            let generation = revision
            guideLoading = true
            outstanding += 1
            guideTasks.append(Task { [weak self] in
                let page: PublicGuideListings? = try? await FreeLibraryAPI.request("publicLiveGuide", fields: ["channelIds": ids])
                guard let self, generation == self.revision, !Task.isCancelled else { return }
                let groups = page?.byChannel(ids) ?? [:]
                for key in ids { self.listings[key] = groups[key] ?? [] }
                self.outstanding -= 1
                self.guideLoading = self.outstanding > 0
            })
        }
        if index + 6 >= channels.count && !loading {
            // The page belongs to this guide, independent of row recycling.
            Task { [weak self] in await self?.nextPage() }
        }
    }
    func programs(_ id: String) -> [LiveProgram] {
        (listings[id] ?? []).map {
            LiveProgram(Id: id + "-" + $0.start.ISO8601Format(), Name: $0.title, Overview: $0.description,
                        ChannelId: id, StartDate: $0.start.ISO8601Format(), EndDate: $0.end.ISO8601Format())
        }
    }
}

struct GuideRecording: View {
    let programID: String
    let channelID: String
    let start: Date?
    let end: Date?
    let timer: String?
    @EnvironmentObject private var store: LibraryStore
    @State private var busy = false
    @State private var scheduled = false
    @State private var failed = false
    private struct Result: Decodable, Sendable { let scheduled: Bool }
    var body: some View {
        if let start, let end, start < end, end > Date(), store.session != nil, !store.preview,
           !channelID.hasPrefix("public-live-"), !channelID.isEmpty, !programID.isEmpty {
            if scheduled || timer?.isEmpty == false {
                Label("Recording scheduled", systemImage: "checkmark.circle")
            } else {
                Button { record() } label: {
                    Label(busy ? "Scheduling…" : "Record program", systemImage: "record.circle")
                }.bluefinActionStyle().disabled(busy).accessibilityIdentifier("recordProgram")
                if failed {
                    Text("Couldn’t confirm the recording. Check the DVR schedule and your recording permissions before retrying.")
                        .font(.caption)
                }
            }
        }
    }
    private func record() {
        guard !busy, !scheduled else { return }
        busy = true; failed = false
        let context = store.accountContext
        Task {
            defer { busy = false }
            do {
                let result: Result = try await store.authenticated("recordProgram",
                    fields: ["programId": programID, "channelId": channelID])
                guard context == store.accountContext else { return }
                scheduled = result.scheduled
                failed = !scheduled
            } catch { if context == store.accountContext { failed = true } }
        }
    }
}

/// The guide and the GPUI host share the same account-scoped DVR.
struct DVRRecordingsView: View {
    @EnvironmentObject private var store: LibraryStore
    @Environment(\.dismiss) private var dismiss
    var fromGPUI = false
    private struct Page: Decodable, Sendable {
        let Items: [MediaItem]
        let TotalRecordCount: Int?
        let canManage: Bool?
    }
    private struct Result: Decodable, Sendable { let removed: Bool }
    enum Action: String {
        case stop = "Stop recording", cancel = "Cancel scheduled recording", delete = "Delete recording"
    }
    private struct Change: Identifiable {
        let id: String
        let name: String
        let action: Action
        let owner: UUID
    }
    @State private var saved: [MediaItem] = []
    @State private var scheduled: [MediaItem] = []
    @State private var owner: UUID?
    @State private var offset = 0
    @State private var total = 0
    @State private var canManage = false
    @State private var change: Change?
    @State private var upcoming = false
    @State private var loading = false
    @State private var error: String?
    @State private var revision = UUID()
    @ScaledMetric(relativeTo: .body) private var width: CGFloat = 124

    static func active(_ item: MediaItem) -> Bool { item.Status == "InProgress" }
    static func upcomingTimers(_ timers: [MediaItem]) -> [MediaItem] {
        timers.filter { $0.Status == "New" || $0.Status == "Pending" }
            .sorted { ($0.airingStart ?? .distantFuture) < ($1.airingStart ?? .distantFuture) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            HStack {
                Text("Recordings").font(.title.bold())
                Spacer()
                Button { Task { await load() } } label: { Image(systemName: "arrow.clockwise") }
                    .accessibilityLabel("Refresh recordings").disabled(loading)
                Button("Done") { dismiss() }
            }
            Picker("View", selection: $upcoming) {
                Text("Recordings").tag(false)
                Text("Scheduled").tag(true)
            }.pickerStyle(.segmented)
            if let error { Text(error).font(.callout).foregroundStyle(.secondary) }
            if owner == store.accountContext {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 18) {
                        if upcoming {
                            section("Scheduled", items: scheduled, timer: true)
                        } else {
                            section("Recording now", items: saved.filter(Self.active), timer: false)
                            section("Saved", items: saved.filter { !Self.active($0) }, timer: false)
                            if offset < total {
                                Button("Show more recordings") { Task { await load(more: true) } }
                                    .disabled(loading)
                            }
                        }
                        if loading { ProgressView().frame(maxWidth: .infinity) }
                        if !loading, error == nil, upcoming ? scheduled.isEmpty : saved.isEmpty {
                            Text(upcoming ? "No upcoming recordings. Choose a program in the guide to schedule one." :
                                 "No recordings yet. Choose Record in the Live TV guide to save a program.")
                                .foregroundStyle(.secondary).padding(.vertical)
                        }
                    }.padding(.vertical, 14).padding(.horizontal, 8)
                }.id(upcoming)
            } else {
                Spacer()
                if loading { ProgressView().frame(maxWidth: .infinity) }
            }
        }
        #if os(tvOS)
        .padding(.horizontal, 80).padding(.vertical, 48)
        #else
        .padding()
        #endif
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(BluefinStyle.background.ignoresSafeArea())
        .foregroundStyle(BluefinStyle.text).tint(BluefinStyle.accent)
        .task(id: store.accountContext) {
            owner = nil; saved = []; scheduled = []; canManage = false; change = nil
            await load()
        }
        .alert(change?.action.rawValue ?? "", isPresented: Binding(
            get: { change != nil }, set: { if !$0 { change = nil } }
        ), presenting: change) { value in
            Button(value.action.rawValue, role: .destructive) { Task { await apply(value) } }
            Button("Keep", role: .cancel) {}
        } message: { value in
            Text(value.action == .stop ? "Stop “\(value.name)” and keep what has already been recorded?" :
                 value.action == .delete ? "Permanently delete “\(value.name)” from this DVR?" :
                 "Cancel the upcoming recording of “\(value.name)”?")
        }
    }

    @ViewBuilder private func section(_ title: String, items: [MediaItem], timer: Bool) -> some View {
        if !items.isEmpty {
            Text(title).font(.headline)
            ForEach(items) { item in
                let active = Self.active(item)
                VStack(alignment: .leading, spacing: 12) {
                    HStack(spacing: 16) {
                        if !timer {
                            Artwork(item: item, backdrop: true, thumbnailWidth: 512)
                                .frame(width: width, height: width * 9 / 16).clipped()
                                .clipShape(RoundedRectangle(cornerRadius: 10))
                        }
                        VStack(alignment: .leading, spacing: 5) {
                            Text(item.displayTitle).font(.headline).lineLimit(2)
                            let detail = item.EpisodeTitle ?? (item.Type == "Episode" ? item.displaySubtitle : "")
                            if !detail.isEmpty { Text(detail).lineLimit(2) }
                            let date = active ? item.airingEnd : item.airingStart ?? item.DateCreated.flatMap(LiveProgram.date)
                            if let date {
                                Text((active ? "Recording until " : "") + date.formatted(date: active ? .omitted : .abbreviated, time: .shortened))
                                    .font(.callout).foregroundStyle(active ? Color.red : Color.secondary)
                            }
                            if let name = item.ChannelName { Text(name).font(.caption).foregroundStyle(.secondary) }
                        }
                        Spacer(minLength: 0)
                    }
                    HStack(spacing: 18) {
                        if !timer {
                            Button(item.resumeTicks > 0 ? "Resume" : active ? "Play from start" : "Play") { play(item) }
                        }
                        if canManage, let id = active ? item.TimerId : item.Id, let owner {
                            let action: Action = timer ? .cancel : active ? .stop : .delete
                            Button(action.rawValue) { change = Change(id: id, name: item.title, action: action, owner: owner) }
                                .disabled(loading)
                        }
                    }.buttonStyle(.bordered)
                }
                .padding(18).frame(maxWidth: .infinity, alignment: .leading)
                .background(Color.white.opacity(0.065), in: RoundedRectangle(cornerRadius: 18))
                #if os(tvOS)
                .focusSection()
                #endif
            }
        }
    }

    @MainActor private func load(more: Bool = false) async {
        let id = UUID(), account = store.accountContext
        revision = id; loading = true; error = nil
        defer { if revision == id { loading = false } }
        do {
            let start = more ? offset : 0
            let page: Page = try await store.authenticated("dvrRecordings", fields: ["startIndex":start])
            guard revision == id, account == store.accountContext, !Task.isCancelled else { return }
            var seen = Set<String>()
            saved = ((more ? saved : []) + page.Items).filter { seen.insert($0.Id).inserted }
            offset = start + page.Items.count
            total = page.Items.isEmpty ? offset : page.TotalRecordCount ?? offset
            canManage = page.canManage == true
            owner = account
            if more { return }
            let timers: Page = try await store.authenticated("dvrTimers")
            guard revision == id, account == store.accountContext, !Task.isCancelled else { return }
            scheduled = Self.upcomingTimers(timers.Items)
        } catch {
            guard revision == id, account == store.accountContext, !Task.isCancelled else { return }
            self.error = owner == nil ? "Couldn’t load recordings. Try refreshing." : "Couldn’t refresh the DVR. Try again."
        }
    }

    @MainActor private func apply(_ value: Change) async {
        guard !loading, canManage, store.accountContext == value.owner else { return }
        loading = true
        do {
            let result: Result = try await store.authenticated(value.action == .delete ? "deleteRecording" : "cancelRecording",
                                                                fields: ["itemId":value.id])
            guard store.accountContext == value.owner else { return }
            guard result.removed else { throw CancellationError() }
            await load()
        } catch {
            guard store.accountContext == value.owner else { return }
            loading = false; self.error = "Couldn’t confirm the change. Refresh the DVR before trying again."
        }
    }

    @MainActor private func play(_ item: MediaItem) {
        guard let owner, owner == store.accountContext else { return }
        dismiss()
        Task { @MainActor in
            guard owner == store.accountContext else { return }
            await store.play(item, fromGPUI: fromGPUI)
        }
    }
}
