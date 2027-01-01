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
    // The guide owns this reference; only the moving chrome subscribes to it.
    // A display tick must not rebuild channel schedules or programme cells.
    @State private var horizontalPosition = GuideHorizontalPosition()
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
        .fullScreenCover(isPresented: $showRecordings) { DVRRecordingsView() }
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
                                                .modifier(GuidePinnedColumn(position: horizontalPosition)).zIndex(2)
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
                    .onPreferenceChange(GuideHorizontalOffset.self) { horizontalPosition.update(contentOffset: $0) }
                    #if !os(tvOS)
                    .simultaneousGesture(DragGesture(minimumDistance: 28).onEnded { gesture in
                        let delta = gesture.translation
                        guard abs(delta.width) > max(46, abs(delta.height) * 1.4) else { return }
                        let extent = max(0, contentWidth - viewport.size.width)
                        if delta.width < 0 && horizontalPosition.offset >= extent - 1 { moveWindow(1) }
                        else if delta.width > 0 && horizontalPosition.offset <= 1 { moveWindow(-1) }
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
                .modifier(GuidePinnedColumn(position: horizontalPosition)).zIndex(2)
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
                    .modifier(GuidePinnedColumn(position: horizontalPosition)).zIndex(2)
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
                .background(BluefinStyle.background).modifier(GuidePinnedColumn(position: horizontalPosition)).zIndex(2)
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
        let nowPosition = width * timeline.fraction(at: now)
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
            GuideElapsedBackground(position: horizontalPosition, width: width,
                visibleWidth: visibleWidth, nowPosition: nowPosition, rowHeight: rowHeight)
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

/// Scroll updates belong to the pinned chrome, rather than the schedule's owner.
/// Retained by @State, so LiveGuideView itself does not subscribe to objectWillChange.
final class GuideHorizontalPosition: ObservableObject {
    @Published private(set) var offset: CGFloat = 0

    func update(contentOffset: CGFloat) {
        guard contentOffset.isFinite else { return }
        let next = max(0, -contentOffset)
        guard offset != next else { return }
        offset = next
    }
}

private struct GuidePinnedColumn: ViewModifier {
    @ObservedObject var position: GuideHorizontalPosition

    func body(content: Content) -> some View {
        content.offset(x: position.offset)
    }
}

private struct GuideElapsedBackground: View {
    @ObservedObject var position: GuideHorizontalPosition
    let width: CGFloat
    let visibleWidth: CGFloat
    let nowPosition: CGFloat
    let rowHeight: CGFloat

    var body: some View {
        let visibleStart = min(width, max(0, position.offset))
        let visibleEnd = min(width, visibleStart + visibleWidth)
        let elapsedWidth = max(0, min(visibleEnd, nowPosition) - visibleStart)
        BluefinMaterial(tile: BluefinGrain.accent)
            .frame(width: elapsedWidth, height: rowHeight).clipped()
            .offset(x: visibleStart).allowsHitTesting(false).accessibilityHidden(true)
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

// GPUI's TV canvas is 1440 points wide. tvOS hosts this page at 1920.
// Use the same 210-point rail, 32-point radius and PAPER foreground.
private enum DVRLayout {
    #if os(tvOS)
    static let television = true
    static let ink = Color(uiColor: BluefinStyle.uiColor(0xeef3fa))
    #else
    static let television = false
    static let ink = BluefinStyle.moonSilver
    #endif
    static func size(_ value: CGFloat) -> CGFloat { television ? (value * 4 / 3).rounded() : value }
    static let railWidth = size(210)
    static let margin: CGFloat = television ? 30 : 20
}

/// A single account-scoped home for the library's recordings and schedules.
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
    private struct Update: Decodable, Sendable { let updated: Bool }
    enum Category: String, CaseIterable, Identifiable, Hashable {
        case all = "All recordings", now = "Recording now", watching = "Continue watching"
        case saved = "Saved", scheduled = "Scheduled", series = "Series recordings"
        var shortLabel: String {
            switch self {
            case .watching: "Resume"
            case .series: "Series"
            case .now: "Recording"
            case .all: "All recordings"
            default: rawValue
            }
        }
        var id: Self { self }
        var icon: String {
            switch self {
            case .all: "rectangle.stack"
            case .now: "record.circle"
            case .watching: "play.circle"
            case .saved: "checkmark.rectangle.stack"
            case .scheduled: "calendar"
            case .series: "square.stack"
            }
        }
    }
    enum Filter: String, CaseIterable { case all = "All programs", unwatched = "Unwatched", watched = "Watched", movies = "Movies", shows = "TV shows", sports = "Sports" }
    enum Sort: String, CaseIterable { case newest = "Newest first", oldest = "Oldest first", title = "Title A–Z" }
    enum Action: String { case stop = "Stop recording", cancel = "Cancel recording", delete = "Delete recording", stopSeries = "Stop series recording" }
    private struct Change: Identifiable { let id: String; let name: String; let action: Action; let owner: UUID }
    private enum Focus: Hashable { case category(Category), item(String), action(String), toolbar(String) }
    @State private var saved: [MediaItem] = []
    @State private var scheduled: [MediaItem] = []
    @State private var series: [MediaItem] = []
    @State private var owner: UUID?
    @State private var offset = 0
    @State private var total = 0
    @State private var canManage = false
    @State private var change: Change?
    @State private var category = Category.all
    @State private var filter = Filter.all
    @State private var sort = Sort.newest
    @State private var selectedID: String?
    @State private var loading = false
    @State private var error: String?
    @State private var revision = UUID()
    @State private var editingPadding = false
    @FocusState private var focused: Focus?
    private let ink = DVRLayout.ink
    static func active(_ item: MediaItem) -> Bool { item.Status == "InProgress" }
    static func upcomingTimers(_ timers: [MediaItem]) -> [MediaItem] {
        timers.filter { $0.Status == "New" || $0.Status == "Pending" }
            .sorted { ($0.airingStart ?? .distantFuture) < ($1.airingStart ?? .distantFuture) }
    }
    private var timed: Bool { category == .scheduled }
    private var rules: Bool { category == .series }
    private var allRows: [MediaItem] {
        switch category {
        case .all: saved
        case .now: saved.filter(Self.active)
        case .watching: saved.filter { $0.resumeTicks > 0 && $0.UserData?.Played != true }
        case .saved: saved.filter { !Self.active($0) }
        case .scheduled: scheduled
        case .series: series
        }
    }
    private var rows: [MediaItem] {
        allRows.filter { item in
            if timed || rules { return true }
            switch filter {
            case .all: return true
            case .unwatched: return item.UserData?.Played != true
            case .watched: return item.UserData?.Played == true
            case .movies: return item.IsMovie == true || item.Type == "Movie"
            case .shows: return item.IsSeries == true || item.Type == "Episode"
            case .sports: return item.IsSports == true || item.Genres?.contains(where: { $0.localizedCaseInsensitiveContains("sport") }) == true
            }
        }.sorted { a, b in
            if timed { return (a.airingStart ?? .distantFuture) < (b.airingStart ?? .distantFuture) }
            if category == .all, Self.active(a) != Self.active(b) { return Self.active(a) }
            if rules || sort == .title { return a.displayTitle.localizedStandardCompare(b.displayTitle) == .orderedAscending }
            let left = a.airingStart ?? a.DateCreated.flatMap(LiveProgram.date) ?? .distantPast
            let right = b.airingStart ?? b.DateCreated.flatMap(LiveProgram.date) ?? .distantPast
            return sort == .oldest ? left < right : left > right
        }
    }
    private var selected: MediaItem? { rows.first { $0.Id == selectedID } ?? rows.first }
    var body: some View {
        GeometryReader { geometry in
            #if os(tvOS)
            wide(width: geometry.size.width)
            #else
            if geometry.size.width >= 850 { wide(width: geometry.size.width) } else { phone }
            #endif
        }
        #if os(tvOS)
        .ignoresSafeArea(.container)
        #endif
        .foregroundStyle(ink).tint(BluefinStyle.brand)
        .background(BluefinStyle.deepNavy.ignoresSafeArea()).preferredColorScheme(.dark)
        .task(id: store.accountContext) {
            owner = nil; saved = []; scheduled = []; series = []; canManage = false; selectedID = nil; change = nil
            await load()
            while !Task.isCancelled {
                do { try await Task.sleep(nanoseconds: 30_000_000_000) } catch { return }
                if !loading && !editingPadding && change == nil { await load() }
            }
        }
        .onChange(of: focused) { value in if case .item(let id) = value { selectedID = id; editingPadding = false } }
        .onChange(of: category) { _ in resetSelection() }
        .onChange(of: filter) { _ in resetSelection() }
        .onChange(of: sort) { _ in resetSelection() }
        .alert(change?.action.rawValue ?? "", isPresented: Binding(get: { change != nil }, set: { if !$0 { change = nil } }), presenting: change) { value in
            Button(value.action.rawValue, role: .destructive) { Task { await apply(value) } }
            Button("Keep", role: .cancel) {}
        } message: { value in Text(confirmation(value)) }
        #if os(tvOS)
        .onExitCommand {
            if case .some(.action(_)) = focused, let id = selected?.Id { focused = .item(id) }
            else { dismiss() }
        }
        #endif
    }
    private func wide(width: CGFloat) -> some View {
        let railWidth = DVRLayout.railWidth
        return HStack(alignment: .top, spacing: DVRLayout.television ? 30 : 18) {
            rail.frame(width: railWidth)
            VStack(alignment: .leading, spacing: 18) {
                header
                if let error { Label(error, systemImage: "exclamationmark.circle").font(.system(size: DVRLayout.size(16))).foregroundStyle(ink.opacity(0.75)) }
                if owner == store.accountContext {
                    HStack(alignment: .top, spacing: 28) {
                        recordingList.frame(width: max(280, (width - railWidth - 2 * DVRLayout.margin - 58) * 0.48))
                        if let item = selected { detail(item).frame(maxWidth: .infinity, alignment: .topLeading) }
                        else { emptyState.frame(maxWidth: .infinity, maxHeight: .infinity) }
                    }
                } else {
                    if loading {
                        ProgressView("Loading recordings").frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                }
            }
        }
        .padding(DVRLayout.margin)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
    private var rail: some View {
        VStack(alignment: .leading, spacing: DVRLayout.size(3)) {
            HStack(spacing: 11) {
                BluefinMark().frame(width: DVRLayout.size(40), height: DVRLayout.size(40))
                Text("bluefin").font(.system(size: DVRLayout.size(26), weight: .bold))
            }.padding(DVRLayout.size(12))
            Button { dismiss() } label: { Label("Live TV", systemImage: "chevron.left").frame(maxWidth: .infinity, alignment: .leading) }
                .buttonStyle(DVRControlStyle(navigation: true)).padding(.bottom, 12)
            miniHeading("DVR").padding(.leading, 18).padding(.bottom, 6)
            ForEach(Category.allCases) { value in
                Button { category = value } label: {
                    HStack(spacing: 12) {
                        Image(systemName: value.icon).frame(width: 24)
                        Text(value.shortLabel).lineLimit(1).minimumScaleFactor(0.9)
                        Spacer(minLength: 0)
                        let n = count(value)
                        if n > 0 { Text(String(n)).font(.system(size: DVRLayout.size(14))).monospacedDigit().opacity(0.7) }
                    }
                }.buttonStyle(DVRControlStyle(selected: category == value, navigation: true)).focused($focused, equals: .category(value))
            }
            Spacer(minLength: 18)
        }.frame(maxHeight: .infinity).padding(DVRLayout.size(6))
            .background {
                RoundedRectangle(cornerRadius: DVRLayout.size(32)).fill(Color.white.opacity(0.025))
                    .overlay(RoundedRectangle(cornerRadius: DVRLayout.size(32)).strokeBorder(Color.white.opacity(0.06)))
            }
        #if os(tvOS)
        .focusSection()
        #endif
    }
    private var header: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text(category == .all ? "Recordings" : category.rawValue)
                    .font(.system(size: DVRLayout.size(24), weight: .bold)).lineLimit(1).minimumScaleFactor(0.75)
            }
            Spacer(minLength: 6)
            if owner != nil && !timed && !rules {
                Button { cycleFilter() } label: { Label(filter.rawValue, systemImage: "line.3.horizontal.decrease") }
                    .buttonStyle(DVRControlStyle(compact: true)).focused($focused, equals: .toolbar("filter"))
                Button { cycleSort() } label: { Label(sort.rawValue, systemImage: "arrow.up.arrow.down") }
                    .buttonStyle(DVRControlStyle(compact: true)).focused($focused, equals: .toolbar("sort"))
            }
            Button { Task { await load() } } label: {
                Image(systemName: "arrow.clockwise").frame(width: 24, height: 24)
            }.buttonStyle(DVRControlStyle(compact: true)).disabled(loading).accessibilityLabel("Refresh DVR")
                .focused($focused, equals: .toolbar("refresh"))
        }.frame(minHeight: 64)
    }
    private var recordingList: some View {
        let entries = rows
        let firstActive = entries.first(where: Self.active)?.Id
        let firstSaved = entries.first(where: { !Self.active($0) })?.Id
        return ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 12) {
                    HStack { Text("\(entries.count) \(rules ? "series" : timed ? "upcoming" : "programs")"); Spacer(); if category == .watching { Text("Your account") } }
                        .font(.system(size: DVRLayout.size(14))).foregroundStyle(ink.opacity(0.76)).padding(.horizontal, 6)
                    ForEach(entries) { item in
                        if category == .all, item.Id == firstActive { miniHeading("Recording now") }
                        if category == .all, item.Id == firstSaved { miniHeading("Saved recordings") }
                        row(item).id(item.Id)
                    }
                    if !timed && !rules && offset < total { Button("Load more recordings") { Task { await load(more: true) } }.buttonStyle(DVRControlStyle()).disabled(loading) }

                }.padding(.vertical, 8)
            }.onChange(of: focused) { value in
                if case .item(let id) = value { withAnimation(.easeOut(duration: 0.15)) { proxy.scrollTo(id, anchor: .center) } }
            }
        }
        #if os(tvOS)
        .focusSection()
        #endif
    }
    private func row(_ item: MediaItem) -> some View {
        Button {
            selectedID = item.Id
            #if os(tvOS)
            if !timed && !rules { focused = .action("play") }
            else if canManage && !(rules && seriesIsActive(item)) {
                focused = .action(timed && editablePadding(item) ? "padding" : "manage")
            }
            #endif
        } label: {
            HStack(spacing: 16) {
                if !rules { Artwork(item: artItem(item), backdrop: true, thumbnailWidth: 512).frame(width: DVRLayout.size(132), height: DVRLayout.size(74)).clipped().clipShape(RoundedRectangle(cornerRadius: 10)) }
                else { Image(systemName: "square.stack").font(.system(size: DVRLayout.size(30))).frame(width: 60, height: 70).foregroundStyle(BluefinStyle.brand) }
                VStack(alignment: .leading, spacing: 6) {
                    Text(item.displayTitle).font(.system(size: DVRLayout.size(19), weight: .semibold)).lineLimit(1)
                    if let text = episode(item), text != item.displayTitle { Text(text).font(.system(size: DVRLayout.size(16))).lineLimit(2).opacity(0.9) }
                    Text(rowSubtitle(item)).font(.system(size: DVRLayout.size(13))).lineLimit(1).opacity(0.82)
                    if !rules && !timed && (Self.active(item) || item.progress > 0) { progressBar(Self.active(item) ? completion(item) : item.progress, height: 3) }
                }
                Spacer(minLength: 0)
                if Self.active(item) { Circle().fill(Color.red).frame(width: 7, height: 7) }
                else if item.UserData?.Played == true { Image(systemName: "checkmark.circle.fill").font(.system(size: DVRLayout.size(16))) }
            }.frame(maxWidth: .infinity, alignment: .leading)
        }.buttonStyle(DVRControlStyle(selected: selectedID == item.Id, row: true)).focused($focused, equals: .item(item.Id))
            .accessibilityLabel([item.displayTitle, episode(item), rowSubtitle(item)].compactMap { $0 }.joined(separator: ", "))
    }
    private func detail(_ item: MediaItem) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                if !rules {
                    Artwork(item: artItem(item), backdrop: true, thumbnailWidth: 1280).aspectRatio(16.0 / 9, contentMode: .fit)
                        .frame(maxWidth: .infinity).clipped().clipShape(RoundedRectangle(cornerRadius: 19))
                        .overlay(alignment: .bottomLeading) {
                            if Self.active(item) { Label("RECORDING", systemImage: "record.circle.fill").font(.system(size: DVRLayout.size(12), weight: .bold)).tracking(1)
                                .padding(.horizontal, 13).padding(.vertical, 8).background(BluefinStyle.deepNavy.opacity(0.9), in: Capsule()).padding(14) }
                        }
                }
                VStack(alignment: .leading, spacing: 7) {
                    Text(item.displayTitle).font(.system(size: DVRLayout.size(24), weight: .bold)).lineLimit(2)
                    if let text = episode(item), text != item.displayTitle { Text(text).font(.system(size: DVRLayout.size(18), weight: .medium)).lineLimit(2) }
                    Text(detailSubtitle(item)).font(.system(size: DVRLayout.size(16))).foregroundStyle(ink.opacity(0.7))
                }
                actions(item)
                if !rules && !timed { recordedProgress(item) }
                if let overview = item.Overview, !overview.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { Text(overview).font(.system(size: DVRLayout.size(17))).lineSpacing(5).foregroundStyle(ink.opacity(0.8)).fixedSize(horizontal: false, vertical: true) }
                if rules { seriesInfo(item) } else if timed { timerInfo(item) } else { technicalInfo(item) }
            }.padding(.horizontal, 5).padding(.vertical, 8)
        }.id(item.Id)
        #if os(tvOS)
        .focusSection()
        #endif
    }
    @ViewBuilder private func actions(_ item: MediaItem) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            if !timed && !rules {
                HStack(spacing: 12) {
                    Button { play(item) } label: { Label(item.resumeTicks > 0 ? "Resume" : "Play", systemImage: "play.fill") }
                        .buttonStyle(DVRControlStyle(primary: true)).focused($focused, equals: .action("play"))
                    if item.resumeTicks > 0 { Button("Start over") { play(item, beginning: true) }.buttonStyle(DVRControlStyle()).focused($focused, equals: .action("start")) }
                }
            }
            if timed && canManage && editablePadding(item) {
                Button { editingPadding.toggle() } label: { Label("Recording options", systemImage: "slider.horizontal.3") }
                    .buttonStyle(DVRControlStyle()).focused($focused, equals: .action("padding"))
                if editingPadding { paddingOptions(item) }
            }
            if canManage, let owner {
                let action: Action = rules ? .stopSeries : timed ? .cancel : Self.active(item) ? .stop : .delete
                let id = Self.active(item) ? item.TimerId : item.Id
                if let id {
                    Button { change = Change(id: id, name: episode(item) ?? item.title, action: action, owner: owner) } label: {
                        Label(action.rawValue, systemImage: rules || timed || Self.active(item) ? "stop.circle" : "trash")
                    }.buttonStyle(DVRControlStyle()).disabled(loading || (rules && seriesIsActive(item)))
                        .focused($focused, equals: .action("manage"))
                }
                if rules && seriesIsActive(item) { Text("A recording in this series is running. Stop that recording first to change this series.")
                    .font(.system(size: DVRLayout.size(14))).foregroundStyle(ink.opacity(0.81)) }
            }
        }
    }
    @ViewBuilder private func recordedProgress(_ item: MediaItem) -> some View {
        VStack(alignment: .leading, spacing: 7) {
            if Self.active(item) {
                HStack { Text("Recording in progress"); Spacer(); if item.CompletionPercentage != nil { Text("\(Int(Self.recordingProgress(item) * 100))% of broadcast") } }
                if item.CompletionPercentage != nil { progressBar(completion(item), height: 5) }
            } else if item.UserData?.Played == true { Label("Watched", systemImage: "checkmark.circle") }
            else if item.resumeTicks > 0 {
                HStack { Text("Watched \(minutes(item.resumeTicks))"); Spacer(); if let n = item.RunTimeTicks { Text("\(minutes(max(0, n - item.resumeTicks))) remaining") } }
                progressBar(item.progress, height: 5)
            }
        }.font(.system(size: DVRLayout.size(14))).foregroundStyle(ink.opacity(0.7))
    }
    @ViewBuilder private func technicalInfo(_ item: MediaItem) -> some View {
        let source = item.MediaSources?.first
        let streams = source?.MediaStreams ?? item.MediaStreams ?? []
        let video = streams.first { $0.Type == "Video" }
        let audio = streams.first { $0.Type == "Audio" }
        let resolution = video.flatMap { v in v.Width.flatMap { w in v.Height.map { h in "\(w) × \(h)" } } }
        let audioLabel = audio.flatMap { a in a.Codec.map { $0.uppercased() + (a.Channels.map { " · \($0) ch" } ?? "") } }
        let size = Self.active(item) ? nil : source?.Size.flatMap { $0 > 0 ? ByteCountFormatter.string(fromByteCount: $0, countStyle: .file) : nil }
        let bitrate = source?.Bitrate.flatMap { $0 > 0 ? String(format: "%.1f Mbps", Double($0) / 1_000_000) : nil }
        let tags = [resolution, video?.Codec?.uppercased(), audioLabel, source?.Container?.uppercased(), size, bitrate].compactMap { $0 }
        if !tags.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                miniHeading("Recording details")
                Text(tags.joined(separator: "  ·  ")).font(.system(size: DVRLayout.size(14))).foregroundStyle(ink.opacity(0.81)).fixedSize(horizontal: false, vertical: true)
            }
        }
    }
    private func timerInfo(_ item: MediaItem) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            miniHeading("Recording schedule")
            if let date = item.airingStart { info("Starts", value: dateTime(date)) }
            if let date = item.airingEnd { info("Ends", value: dateTime(date)) }
            if let n = item.PrePaddingSeconds { info("Start early", value: padding(n)) }
            if let n = item.PostPaddingSeconds { info("Finish late", value: padding(n)) }
            if let n = item.Priority { info("Priority", value: String(n)) }
            if item.SeriesTimerId?.isEmpty == false { Label("Part of a series recording", systemImage: "square.stack").font(.system(size: DVRLayout.size(14))) }
        }
    }
    private func seriesInfo(_ item: MediaItem) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            miniHeading("Series recording")
            if let newOnly = item.RecordNewOnly { info("Episodes", value: newOnly ? "New episodes only" : "New episodes and repeats") }
            if let anyChannel = item.RecordAnyChannel { info("Channel", value: anyChannel ? "Any channel" : item.ChannelName ?? "Selected channel") }
            if let anyTime = item.RecordAnyTime { info("Airing", value: anyTime ? "Any time" : "Selected time") }
            if item.SkipEpisodesInLibrary == true { info("Already in library", value: "Skip") }
            if let count = item.KeepUpTo, count > 0 { info("Keep", value: "Up to \(count) recordings") }
            if let priority = item.Priority { info("Priority", value: String(priority)) }
            if let n = item.PrePaddingSeconds { info("Start early", value: padding(n)) }
            if let n = item.PostPaddingSeconds { info("Finish late", value: padding(n)) }
            let upcoming = scheduled.filter { $0.SeriesTimerId.map { MediaItem.matchesID($0, item.Id) } == true }
            if !upcoming.isEmpty { info("Upcoming", value: "\(upcoming.count) scheduled") }
            Text("Saved episodes stay in your library when a series recording is stopped.").font(.system(size: DVRLayout.size(14))).foregroundStyle(ink.opacity(0.78))
        }
    }
    private func paddingOptions(_ item: MediaItem) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Button("Start early · \(padding(item.PrePaddingSeconds ?? 0))") {
                Task { await updatePadding(item, before: nextPadding(item.PrePaddingSeconds ?? 0), after: item.PostPaddingSeconds ?? 0) }
            }.buttonStyle(DVRControlStyle(compact: true)).disabled(loading)
            Button("Finish late · \(padding(item.PostPaddingSeconds ?? 0))") {
                Task { await updatePadding(item, before: item.PrePaddingSeconds ?? 0, after: nextPadding(item.PostPaddingSeconds ?? 0)) }
            }.buttonStyle(DVRControlStyle(compact: true)).disabled(loading)
            Text("Select to cycle through 0, 1, 2, 5, 10 and 30 minutes.").font(.system(size: DVRLayout.size(12))).foregroundStyle(ink.opacity(0.76))
        }
    }
    private var emptyState: some View {
        VStack(spacing: 14) {
            Image(systemName: category.icon).font(.system(size: DVRLayout.size(38))).foregroundStyle(BluefinStyle.brand)
            Text(loading ? "Loading programs" : "No \(category.rawValue.lowercased())").font(.system(size: DVRLayout.size(22), weight: .semibold))
            Text(timed || rules ? "Choose a program in the Live TV guide to set up a recording." : filter == .all ? "Programs you record from Live TV will appear here." : "Choose All programs to see the rest of your DVR.")
                .font(.system(size: DVRLayout.size(15))).foregroundStyle(ink.opacity(0.78)).multilineTextAlignment(.center)
        }.padding(26)
    }
    private var phone: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack { Text("Recordings").font(.title2.bold()); Spacer(); Button("Done") { dismiss() }.buttonStyle(DVRControlStyle(compact: true)) }
            ScrollView(.horizontal, showsIndicators: false) {
                HStack { ForEach(Category.allCases) { value in Button(value.rawValue) { category = value }.buttonStyle(DVRControlStyle(selected: category == value, compact: true)) } }
            }
            if !timed && !rules {
                HStack {
                    Button(filter.rawValue) { cycleFilter() }.buttonStyle(DVRControlStyle(compact: true))
                    Button(sort.rawValue) { cycleSort() }.buttonStyle(DVRControlStyle(compact: true))
                    Button { Task { await load() } } label: { Image(systemName: "arrow.clockwise") }.buttonStyle(DVRControlStyle(compact: true)).disabled(loading)
                }
            }
            if let error { Text(error).font(.caption).foregroundStyle(.secondary) }
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 15) {
                    ForEach(rows) { item in
                        VStack(alignment: .leading, spacing: 12) {
                            row(item)
                            if selected?.Id == item.Id {
                                if let overview = item.Overview { Text(overview).font(.callout).foregroundStyle(.secondary) }
                                actions(item)
                                if timed { timerInfo(item) } else if rules { seriesInfo(item) } else { recordedProgress(item); technicalInfo(item) }
                            }
                        }
                    }
                    if rows.isEmpty { emptyState }
                    if !timed && !rules && offset < total { Button("Load more recordings") { Task { await load(more: true) } }.disabled(loading) }
                }
            }
        }.padding(18)
    }
    private func info(_ name: String, value: String) -> some View {
        HStack(alignment: .firstTextBaseline) { Text(name).foregroundStyle(ink.opacity(0.76)); Spacer(minLength: 18); Text(value).multilineTextAlignment(.trailing) }.font(.system(size: DVRLayout.size(15)))
    }
    private func miniHeading(_ title: String) -> some View { Text(title).font(.system(size: DVRLayout.size(13), weight: .semibold)).tracking(1).foregroundStyle(ink.opacity(0.78)).padding(.top, 7) }
    private func progressBar(_ value: Double, height: CGFloat) -> some View {
        GeometryReader { geometry in Capsule().fill(ink.opacity(0.13)).overlay(alignment: .leading) { Capsule().fill(BluefinStyle.brand).frame(width: geometry.size.width * min(1, max(0, value))) } }.frame(height: height)
    }
    private func count(_ value: Category) -> Int {
        switch value {
        case .all: max(saved.count, total)
        case .now: saved.filter(Self.active).count
        case .watching: saved.filter { $0.resumeTicks > 0 && $0.UserData?.Played != true }.count
        case .saved: saved.filter { !Self.active($0) }.count
        case .scheduled: scheduled.count
        case .series: series.count
        }
    }
    static func recordingProgress(_ item: MediaItem) -> Double {
        guard let value = item.CompletionPercentage, value.isFinite else { return 0 }
        return min(1, max(0, value / 100))
    }
    private func completion(_ item: MediaItem) -> Double { Self.recordingProgress(item) }
    private func episode(_ item: MediaItem) -> String? {
        if let title = item.EpisodeTitle, !title.isEmpty { return title }
        if item.Type == "Episode", item.displaySubtitle != item.displayTitle { return item.displaySubtitle }
        return nil
    }
    private func minutes(_ ticks: Int64) -> String { let value = max(0, ticks / 600_000_000); return value >= 60 ? "\(value / 60)h \(value % 60)m" : "\(value)m" }
    private func dateTime(_ date: Date) -> String { date.formatted(date: .abbreviated, time: .shortened) }
    private func detailSubtitle(_ item: MediaItem) -> String {
        var values = [String]()
        if let name = item.ChannelName, !name.isEmpty { values.append(name) }
        if let date = item.airingStart ?? item.DateCreated.flatMap(LiveProgram.date) { values.append(dateTime(date)) }
        if let n = item.RunTimeTicks ?? item.MediaSources?.first?.RunTimeTicks, n > 0 { values.append(minutes(n)) }
        else if let start = item.airingStart, let end = item.airingEnd, end > start { values.append(minutes(Int64(end.timeIntervalSince(start) * 10_000_000))) }
        if item.IsLive == true { values.append("Live broadcast") }
        if item.IsRepeat == true { values.append("Repeat") }
        if item.IsPremiere == true { values.append("Premiere") }
        return values.joined(separator: " · ")
    }
    private func rowSubtitle(_ item: MediaItem) -> String {
        if rules { return item.RecordNewOnly == true ? "New episodes only" : item.RecordNewOnly == false ? "New episodes and repeats" : "Series recording" }
        var values = [String]()
        if Self.active(item) { values.append(item.airingEnd.map { "Until " + $0.formatted(date: .omitted, time: .shortened) } ?? "Recording") }
        else if let date = item.airingStart ?? item.DateCreated.flatMap(LiveProgram.date) { values.append(date.formatted(.dateTime.month(.abbreviated).day().hour().minute())) }
        if let channel = item.ChannelName, !channel.isEmpty { values.append(channel) }
        if item.UserData?.Played == true { values.append("Watched") }
        return values.joined(separator: " · ")
    }
    static func imageItem(_ item: MediaItem, scheduled: Bool) -> MediaItem {
        guard scheduled else { return item }
        let program = item.ProgramId.flatMap { $0.isEmpty ? nil : $0 }
        let series = item.SeriesId.flatMap { $0.isEmpty ? nil : $0 }
        let channel = item.ChannelId.flatMap { $0.isEmpty ? nil : $0 }
        if let program {
            return MediaItem(Id: program, Name: item.Name, Type: item.Type,
                             ImageTags: item.ImageTags, BackdropImageTags: item.BackdropImageTags,
                             ParentBackdropItemId: item.ParentBackdropItemId,
                             ParentBackdropImageTags: item.ParentBackdropImageTags,
                             ParentPrimaryImageItemId: item.ParentPrimaryImageItemId,
                             ParentPrimaryImageTag: item.ParentPrimaryImageTag)
        }
        if let series {
            return MediaItem(Id: series, Name: item.Name, Type: "Series",
                             ImageTags: item.SeriesPrimaryImageTag.map { ["Primary": $0] })
        }
        if let channel { return MediaItem(Id: channel, Name: item.ChannelName, Type: "TvChannel") }
        // Timers have no media artwork endpoint. Omit image tags when the
        // guide provides no programme, series or channel identity.
        return MediaItem(Id: "", Name: item.Name, Type: item.Type)
    }
    private func artItem(_ item: MediaItem) -> MediaItem { Self.imageItem(item, scheduled: timed) }
    private func seriesIsActive(_ item: MediaItem) -> Bool { saved.contains { Self.active($0) && $0.SeriesTimerId.map { MediaItem.matchesID($0, item.Id) } == true } }
    private func cycleFilter() { let values = Filter.allCases; filter = values[(values.firstIndex(of: filter)! + 1) % values.count] }
    private func cycleSort() { let values = Sort.allCases; sort = values[(values.firstIndex(of: sort)! + 1) % values.count] }
    private func resetSelection() { selectedID = rows.first?.Id; editingPadding = false }
    private func editablePadding(_ item: MediaItem) -> Bool { item.PrePaddingSeconds != nil && item.PostPaddingSeconds != nil }
    private func nextPadding(_ value: Int) -> Int { [0, 60, 120, 300, 600, 1800].first { $0 > value } ?? 0 }
    private func padding(_ value: Int) -> String { value == 0 ? "On time" : value % 60 == 0 ? "\(value / 60) min" : "\(value) sec" }
    private func confirmation(_ value: Change) -> String {
        switch value.action {
        case .stop: "Stop “\(value.name)” and keep everything recorded so far?"
        case .delete: "Permanently delete “\(value.name)” from this DVR?"
        case .cancel: "Cancel the upcoming recording of “\(value.name)”?"
        case .stopSeries: "Stop recording “\(value.name)”? This ends any recording in progress and cancels future episodes. Saved recordings stay in your library."
        }
    }
    @MainActor private func load(more: Bool = false) async {
        let id = UUID(), account = store.accountContext
        let focusFirst = owner == nil
        revision = id; loading = true; error = nil
        defer { if revision == id { loading = false } }
        do {
            let start = more ? offset : 0
            let page: Page = try await store.authenticated("dvrRecordings", fields: ["startIndex": start])
            guard revision == id, account == store.accountContext, !Task.isCancelled else { return }
            var seen = Set<String>()
            saved = ((more ? saved : []) + page.Items).filter { seen.insert($0.Id).inserted }
            offset = start + page.Items.count
            total = page.Items.isEmpty ? offset : page.TotalRecordCount ?? offset
            canManage = page.canManage == true; owner = account
            if !more {
                let timers: Page = try await store.authenticated("dvrTimers")
                guard revision == id, account == store.accountContext, !Task.isCancelled else { return }
                scheduled = Self.upcomingTimers(timers.Items)
                let rules: Page = try await store.authenticated("dvrSeriesTimers")
                guard revision == id, account == store.accountContext, !Task.isCancelled else { return }
                series = rules.Items
            }
            let available = rows
            if !available.contains(where: { $0.Id == selectedID }) { selectedID = available.first?.Id }
            #if os(tvOS)
            if focusFirst, let selectedID, category == .all { focused = .item(selectedID) }
            #endif
        } catch {
            guard revision == id, account == store.accountContext, !Task.isCancelled else { return }
            canManage = false; self.error = "Couldn’t refresh the DVR. Try refreshing to reconnect."
        }
    }
    @MainActor private func apply(_ value: Change) async {
        guard !loading, canManage, store.accountContext == value.owner else { return }
        loading = true
        do {
            let rights: Page = try await store.authenticated("dvrRecordings", fields: ["startIndex": 0])
            guard store.accountContext == value.owner, rights.canManage == true else { throw CancellationError() }
            let op = value.action == .stopSeries ? "cancelSeriesTimer" : value.action == .delete ? "deleteRecording" : "cancelRecording"
            let result: Result = try await store.authenticated(op, fields: ["itemId": value.id])
            guard store.accountContext == value.owner else { return }
            guard result.removed else { throw CancellationError() }
            change = nil; await load()
        } catch {
            guard store.accountContext == value.owner else { return }
            loading = false; canManage = false; self.error = "Couldn’t confirm the change. Refresh the DVR before trying again."
        }
    }
    @MainActor private func updatePadding(_ item: MediaItem, before: Int, after: Int) async {
        guard !loading, canManage, owner == store.accountContext else { return }
        let context = store.accountContext; loading = true
        do {
            let result: Update = try await store.authenticated("updateRecordingTimer", fields: ["itemId": item.Id, "prePaddingSeconds": before, "postPaddingSeconds": after])
            guard context == store.accountContext, result.updated else { throw CancellationError() }
            await load()
        } catch {
            guard context == store.accountContext else { return }
            loading = false; canManage = false; self.error = "Couldn’t update the recording options. Refresh the DVR before trying again."
        }
    }
    @MainActor private func play(_ item: MediaItem, beginning: Bool = false) {
        guard let owner, owner == store.accountContext else { return }
        dismiss()
        Task { @MainActor in guard owner == store.accountContext else { return }; await store.play(item, fromBeginning: beginning, fromGPUI: fromGPUI) }
    }
}

/// One periwinkle surface follows focus across navigation, rows and actions.
private struct DVRControlStyle: ButtonStyle {
    var selected = false
    var primary = false
    var compact = false
    var row = false
    var navigation = false
    func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration, selected: selected, primary: primary, compact: compact, row: row, navigation: navigation) }
    private struct Face: View {
        let configuration: ButtonStyleConfiguration
        let selected: Bool
        let primary: Bool
        let compact: Bool
        let row: Bool
        let navigation: Bool
        @Environment(\.isFocused) private var focused
        @Environment(\.isEnabled) private var enabled
        var body: some View {
            configuration.label.font(.system(size: DVRLayout.size(compact ? 16 : 17), weight: .semibold))
                .frame(minHeight: DVRLayout.television ? (navigation ? 40 : 34) : nil)
                .padding(.horizontal, row ? 12 : navigation ? 18 : 20).padding(.vertical, compact ? 12 : 14)
                .foregroundStyle(focused ? BluefinStyle.deepNavy : DVRLayout.ink)
                .background {
                    let shape = RoundedRectangle(cornerRadius: row ? 13 : 38)
                    shape.fill(focused ? BluefinStyle.brand : Color.white.opacity(selected ? 0.10 : navigation ? 0 : primary ? 0.11 : row ? 0.06 : 0.015))
                        .overlay(shape.strokeBorder(Color.white.opacity(row || navigation || focused ? 0 : 0.09)))
                }
                .opacity(enabled ? configuration.isPressed ? 0.72 : 1 : 0.4)
                .scaleEffect(configuration.isPressed ? 0.98 : 1).animation(.easeOut(duration: 0.12), value: focused)
                #if os(tvOS)
                .focusEffectDisabled()
                #endif
        }
    }
}
