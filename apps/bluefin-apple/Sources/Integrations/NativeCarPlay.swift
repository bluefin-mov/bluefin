#if os(iOS) && BLUEFIN_CARPLAY
import CarPlay
import Combine
import MusicKit

/// The system owns layout, focus and driving restrictions. Requires the approved audio entitlement.
@MainActor final class NativeCarPlaySceneDelegate: UIResponder, CPTemplateApplicationSceneDelegate,
    CPSessionConfigurationDelegate, CPNowPlayingTemplateObserver {
    private var controller: CPInterfaceController?
    private var carSession: CPSessionConfiguration?
    private var subscriptions: Set<AnyCancellable> = []
    private var tasks: [UUID: Task<Void, Never>] = [:]
    private var generation = UUID()
    private var playingRows: [PlayingRow] = []
    private var favoriteSubscription: AnyCancellable?
    private var changingFavorite = false
    private enum PlaybackKind { case music, radio, video }
    private enum AppleLibraryItem {
        case song(MusicKit.Song), album(MusicKit.Album), artist(MusicKit.Artist)
        case playlist(MusicKit.Playlist), track(MusicKit.Track), entry(MusicKit.Playlist.Entry)
        init?<Item: MusicItem>(_ item: Item) {
            switch item {
            case let value as MusicKit.Song: self = .song(value)
            case let value as MusicKit.Album: self = .album(value)
            case let value as MusicKit.Artist: self = .artist(value)
            case let value as MusicKit.Playlist: self = .playlist(value)
            case let value as MusicKit.Track: self = .track(value)
            case let value as MusicKit.Playlist.Entry: self = .entry(value)
            default: return nil
            }
        }
        var sdkItem: any MusicItem {
            switch self {
            case .song(let value): return value
            case .album(let value): return value
            case .artist(let value): return value
            case .playlist(let value): return value
            case .track(let value): return value
            case .entry(let value): return value
            }
        }
    }
    private final class PlayingRow {
        weak var row: CPListItem?
        let itemID: String
        init(_ row: CPListItem, itemID: String) { self.row = row; self.itemID = itemID }
    }

    func templateApplicationScene(_ templateApplicationScene: CPTemplateApplicationScene, didConnect interfaceController: CPInterfaceController) {
        controller = interfaceController
        carSession = CPSessionConfiguration(delegate: self)
        CPNowPlayingTemplate.shared.add(self)
        CPNowPlayingTemplate.shared.isUpNextButtonEnabled = true
        CPNowPlayingTemplate.shared.upNextTitle = "Playing Next"
        guard let store = NativeIntegrations.shared.store else {
            interfaceController.setRootTemplate(message("Open Bluefin", detail: "Sign in on your iPhone to connect your library."), animated: false, completion: nil)
            return
        }
        store.$session.sink { [weak self] _ in
            Task { @MainActor [weak self] in self?.reload() }
        }.store(in: &subscriptions)
        store.$playback.sink { [weak self] _ in
            Task { @MainActor [weak self] in self?.observePlayingTrack() }
        }.store(in: &subscriptions)
        Publishers.CombineLatest(store.appleMusic.$connected, store.appleMusic.$contentEpoch).dropFirst().sink { [weak self] _ in
            Task { @MainActor [weak self] in self?.reload() }
        }.store(in: &subscriptions)
        store.appleMusic.$hasPlayback.removeDuplicates().sink { [weak self] playing in
            Task { @MainActor [weak self] in
                self?.observePlayingTrack()
                if playing { self?.showAppleNowPlaying() }
            }
        }.store(in: &subscriptions)
        store.appleMusic.$playbackRevision.dropFirst().sink { [weak self] _ in
            Task { @MainActor [weak self] in self?.showAppleNowPlaying() }
        }.store(in: &subscriptions)
        store.appleMusic.$problem.compactMap { $0 }.sink { [weak self] problem in
            Task { @MainActor [weak self] in self?.showProblem(problem) }
        }.store(in: &subscriptions)
        reload()
    }

    private func reload() {
        guard let controller, let store = NativeIntegrations.shared.store else { return }
        generation = UUID()
        tasks.values.forEach { $0.cancel() }; tasks.removeAll(); playingRows.removeAll()
        guard !store.preview, !store.signingOut else {
            observePlayingTrack()
            controller.setRootTemplate(message("Sign in on iPhone", detail: "Your Bluefin library appears after you sign in."), animated: false, completion: nil)
            return
        }
        if store.session == nil {
            controller.setRootTemplate(libraryTemplate(), animated: false, completion: nil)
            observePlayingTrack()
            return
        }
        let home = message("Home", detail: "Loading recently added songs")
        let favorites = message("Favorites", detail: "Loading favorite songs")
        let library = libraryTemplate()
        let radio = message("Radio", detail: "Loading your radio channels")
        home.tabTitle = "Home"; home.tabImage = UIImage(systemName: "house.fill")
        favorites.tabTitle = "Favorites"; favorites.tabImage = UIImage(systemName: "star.fill")
        library.tabTitle = "Library"; library.tabImage = UIImage(systemName: "music.note.list")
        radio.tabTitle = "Radio"; radio.tabImage = UIImage(systemName: "dot.radiowaves.left.and.right")
        var tabs: [CPTemplate] = [home, favorites, library, radio]
        if videoSupported {
            let video = list("Video", items: (store.home.resume + store.home.latest).filter {
                ["Movie", "Episode", "Video", "TvChannel"].contains($0.Type ?? "")
            }, kind: .video)
            video.tabTitle = "Video"; video.tabImage = UIImage(systemName: "play.tv")
            tabs.append(video)
        }
        controller.setRootTemplate(CPTabBarTemplate(templates: tabs), animated: false, completion: nil)
        load(title: "Recently added", type: "Audio", sort: "DateCreated", descending: true, into: home)
        load(title: "Favorite songs", type: "Audio", favorites: true, into: favorites)
        loadRadio(into: radio)
        observePlayingTrack()
    }

    private func libraryTemplate() -> CPListTemplate {
        var rows = [
            ("Playlists", "Playlist", "music.note.list"),
            ("Artists", "MusicArtist", "music.mic"),
            ("Albums", "MusicAlbum", "square.stack"),
            ("Songs", "Audio", "music.note"),
        ].map { title, type, symbol -> CPListItem in
            let row = CPListItem(text: title, detailText: nil, image: UIImage(systemName: symbol))
            row.accessoryType = .disclosureIndicator
            row.handler = { [weak self] _, complete in
                self?.open(title: title, type: type); complete()
            }
            return row
        }
        if NativeIntegrations.shared.store?.session == nil { rows.removeAll() }
        if #available(iOS 16.0, *), let store = NativeIntegrations.shared.store {
            let apple = CPListItem(text: "Apple Music", detailText: store.appleMusic.connected ? "Your library, downloads and imported playlists" : "Connect in Music services on your iPhone", image: UIImage(systemName: "music.note"))
            apple.accessoryType = .disclosureIndicator
            apple.handler = { [weak self, weak store] _, complete in
                defer { complete() }
                guard let self, let store else { return }
                if store.appleMusic.connected { self.openAppleLibrary() }
                else { self.controller?.pushTemplate(self.message("Connect Apple Music", detail: "Use Music services in Bluefin on your iPhone to authorize your library."), animated: true, completion: nil) }
            }
            rows.insert(apple, at: 0)
        }
        return CPListTemplate(title: "Library", sections: [CPListSection(items: rows)])
    }

    private func open(title: String, type: String, parent: MediaItem? = nil) {
        let template = message(title, detail: "Loading music")
        controller?.pushTemplate(template, animated: true, completion: nil)
        load(title: title, type: type, parent: parent, into: template)
    }

    private func load(title: String, type: String, parent: MediaItem? = nil, start: Int = 0,
                      sort: String = "SortName", descending: Bool = false, favorites: Bool = false,
                      into template: CPListTemplate) {
        enqueueCarPlayWork { [weak self, weak template] store, context, generation in
            guard let self, let template else { return }
            do {
                let page = try await store.musicItems(type: type, parent: parent, start: start,
                    sort: parent?.Type == "MusicAlbum" ? "ParentIndexNumber,IndexNumber" : sort,
                    descending: descending, favorites: favorites, limit: 20)
                try Task.checkCancellation()
                guard self.current(store, context, generation) else { return }
                var rows = self.rows(page.Items, kind: .music)
                let next = start + page.Items.count
                if !page.Items.isEmpty && next < (page.TotalRecordCount ?? next) {
                    let more = CPListItem(text: "More " + title.lowercased(), detailText: "Continue browsing", image: UIImage(systemName: "chevron.right"))
                    more.handler = { [weak self, weak template] _, complete in
                        if let template {
                            self?.load(title: title, type: type, parent: parent, start: next,
                                sort: sort, descending: descending, favorites: favorites, into: template)
                        }
                        complete()
                    }
                    rows.append(more)
                }
                if rows.isEmpty { rows = [self.information("No music found", detail: "Add music to your Bluefin library.")] }
                template.updateSections([CPListSection(items: rows)])
                self.artwork(items: page.Items, rows: rows, store: store, context: context, generation: generation)
            } catch is CancellationError {} catch {
                guard self.current(store, context, generation) else { return }
                let retry = CPListItem(text: "Try again", detailText: error.localizedDescription, image: UIImage(systemName: "arrow.clockwise"))
                retry.handler = { [weak self, weak template] _, complete in
                    if let template { self?.load(title: title, type: type, parent: parent, start: start,
                        sort: sort, descending: descending, favorites: favorites, into: template) }
                    complete()
                }
                template.updateSections([CPListSection(items: [retry])])
            }
        }
    }

    private func loadRadio(into template: CPListTemplate) {
        enqueueCarPlayWork { [weak self, weak template] store, context, generation in
            guard let self, let template else { return }
            do {
                let page: ItemPage = try await store.authenticated("liveChannels", fields: ["type": "Radio", "limit": 60, "startIndex": 0])
                try Task.checkCancellation()
                guard self.current(store, context, generation) else { return }
                let rows = self.rows(page.Items, kind: .radio)
                template.updateSections([CPListSection(items: rows.isEmpty ?
                    [self.information("No radio channels", detail: "Radio channels from your server appear here.")] : rows)])
                self.artwork(items: page.Items, rows: rows, store: store, context: context, generation: generation)
            } catch is CancellationError {} catch {
                guard self.current(store, context, generation) else { return }
                template.updateSections([CPListSection(items: [self.information("Radio unavailable", detail: error.localizedDescription)])])
            }
        }
    }

    private func list(_ title: String, items: [MediaItem], kind: PlaybackKind) -> CPListTemplate {
        CPListTemplate(title: title, sections: [CPListSection(items: rows(items, kind: kind))])
    }

    private func rows(_ items: [MediaItem], kind: PlaybackKind) -> [CPListItem] {
        items.prefix(60).map { item in
            let row = CPListItem(text: item.title, detailText: item.subtitle,
                image: UIImage(systemName: item.isContainer ? "square.stack" : kind == .radio ? "radio" : "music.note"))
            if item.isContainer && kind == .music {
                row.accessoryType = .disclosureIndicator
                row.handler = { [weak self] _, complete in
                    self?.open(title: item.title, type: item.Type == "MusicArtist" ? "MusicAlbum" : "Audio", parent: item)
                    complete()
                }
            } else {
                if kind == .video, #available(iOS 26.4, *), let carSession { BluefinCarPlayVideo.configure(row, item: item, session: carSession) }
                row.handler = { [weak self] _, complete in
                    guard let self else { complete(); return }
                    self.enqueueCarPlayWork(completion: complete) { [weak self] store, context, generation in
                        guard let self, self.current(store, context, generation),
                              kind != .video || self.videoSupported else { return }
                        if kind == .music {
                            let tracks = items.filter { $0.Type == "Audio" }
                            guard let index = tracks.firstIndex(where: { $0.Id == item.Id }) else { return }
                            await store.playMusic(tracks, at: index)
                        } else { await store.play(item) }
                        guard !Task.isCancelled, self.current(store, context, generation),
                              store.playback?.item.Id == item.Id else { return }
                        if kind == .video { store.playback?.videoPresentationDidAppear() }
                        self.updatePlayingRows()
                        self.controller?.pushTemplate(CPNowPlayingTemplate.shared, animated: true, completion: nil)
                    }
                }
                playingRows.append(PlayingRow(row, itemID: item.Id))
                row.isPlaying = NativeIntegrations.shared.store?.playback?.item.Id == item.Id
            }
            return row
        }
    }

    private func artwork(items: [MediaItem], rows: [CPListItem], store: LibraryStore, context: UUID, generation: UUID) {
        guard let session = store.session else { return }
        let pairs = Array(zip(items, rows))
        enqueueCarPlayWork { [weak self] store, _, _ in
            // Two requests at a time; decoded artwork shares the app's account-fenced cache.
            for index in stride(from: 0, to: pairs.count, by: 2) {
                guard let self, !Task.isCancelled, self.current(store, context, generation) else { return }
                let end = min(index + 2, pairs.count)
                await withTaskGroup(of: Void.self) { group in
                    for pair in pairs[index..<end] {
                        group.addTask { @MainActor [weak self] in
                            let image = await Artwork.nativeImage(for: pair.0, session: session, thumbnailWidth: 192)
                            guard let self, !Task.isCancelled, self.current(store, context, generation), let image else { return }
                            pair.1.setImage(image)
                        }
                    }
                }
            }
        }
    }

    private func enqueueCarPlayWork(completion: @escaping @MainActor () -> Void = {}, _ action: @escaping @MainActor (LibraryStore, UUID, UUID) async -> Void) {
        guard let store = NativeIntegrations.shared.store else { completion(); return }
        let id = UUID(), generation = generation, context = store.accountContext
        tasks[id] = Task { @MainActor [weak self] in
            defer { self?.tasks[id] = nil; completion() }
            guard let self, self.current(store, context, generation) else { return }
            await action(store, context, generation)
        }
    }
    private func current(_ store: LibraryStore, _ context: UUID, _ expected: UUID) -> Bool {
        !Task.isCancelled && generation == expected && store.accountContext == context && !store.preview && !store.signingOut && controller != nil
    }
    private func updatePlayingRows() {
        let id = NativeIntegrations.shared.store?.playback?.item.Id
        playingRows.removeAll { $0.row == nil }
        for entry in playingRows { entry.row?.isPlaying = entry.itemID == id }
    }
    private func observePlayingTrack() {
        updatePlayingRows()
        favoriteSubscription = nil
        if let playback = NativeIntegrations.shared.store?.playback {
            favoriteSubscription = playback.$isFavorite.dropFirst().sink { [weak self] _ in
                Task { @MainActor [weak self] in self?.updateNowPlayingButtons() }
            }
        }
        updateNowPlayingButtons()
    }

    private func updateNowPlayingButtons() {
        let template = CPNowPlayingTemplate.shared
        if let store = NativeIntegrations.shared.store, store.appleMusic.hasPlayback,
           store.appleMusic.contentIsCurrent(store.appleMusic.contentEpoch) {
            let shuffle = CPNowPlayingShuffleButton { [weak store] _ in store?.appleMusic.toggleShuffle() }
            let repeatButton = CPNowPlayingRepeatButton { [weak store] _ in store?.appleMusic.cycleRepeat() }
            template.updateNowPlayingButtons([shuffle, repeatButton])
            return
        }
        guard let store = NativeIntegrations.shared.store, store.session != nil,
              let playback = store.playback, playback.item.Type == "Audio",
              let star = UIImage(systemName: playback.isFavorite ? "star.fill" : "star") else {
            template.updateNowPlayingButtons([])
            return
        }
        let favorite = CPNowPlayingImageButton(image: star) { [weak self, weak playback] _ in
            guard let self, let playback, !self.changingFavorite else { return }
            self.enqueueCarPlayWork { [weak self, weak playback] store, context, generation in
                guard let self, let playback, store.playback === playback,
                      !self.changingFavorite, self.current(store, context, generation) else { return }
                self.changingFavorite = true
                self.updateNowPlayingButtons()
                defer { self.changingFavorite = false; self.updateNowPlayingButtons() }
                do { try await store.setFavorite(playback.item, value: !playback.isFavorite) }
                catch is CancellationError {}
                catch {
                    guard self.current(store, context, generation), store.playback === playback,
                          let controller = self.controller else { return }
                    let message = CPAlertTemplate(titleVariants: ["Couldn’t save favorite"], actions: [
                        CPAlertAction(title: "OK", style: .default) { [weak controller] _ in
                            controller?.dismissTemplate(animated: true, completion: nil)
                        }
                    ])
                    controller.presentTemplate(message, animated: true, completion: nil)
                }
            }
        }
        favorite.isEnabled = !changingFavorite
        favorite.isSelected = playback.isFavorite
        let shuffle = CPNowPlayingShuffleButton { [weak store, weak playback] _ in
            guard let store, let playback, store.session != nil, store.playback === playback else { return }
            store.toggleMusicShuffle()
        }
        let repeatButton = CPNowPlayingRepeatButton { [weak store, weak playback] _ in
            guard let store, let playback, store.session != nil, store.playback === playback else { return }
            store.cycleMusicRepeat()
        }
        template.updateNowPlayingButtons([favorite, shuffle, repeatButton])
    }
    private func information(_ text: String, detail: String) -> CPListItem {
        let row = CPListItem(text: text, detailText: detail); row.isEnabled = false; return row
    }
    private func message(_ title: String, detail: String) -> CPListTemplate {
        CPListTemplate(title: title, sections: [CPListSection(items: [information(title, detail: detail)])])
    }
    private var videoSupported: Bool {
        if #available(iOS 26.4, *) { return carSession?.supportsVideoPlayback == true }
        return false
    }
    nonisolated func nowPlayingTemplateUpNextButtonTapped(_ nowPlayingTemplate: CPNowPlayingTemplate) {
        Task { @MainActor [weak self] in
            guard let self, let controller, let store = NativeIntegrations.shared.store,
                  !store.preview, !store.signingOut else { return }
            if store.appleMusic.hasPlayback {
                let epoch = store.appleMusic.contentEpoch
                let player = ApplicationMusicPlayer.shared
                let entries = Array(player.queue.entries)
                let rows = entries.prefix(CPListTemplate.maximumItemCount).map { entry -> CPListItem in
                    let row = CPListItem(text: entry.title, detailText: entry.subtitle)
                    row.isPlaying = player.queue.currentEntry?.id == entry.id
                    row.handler = { [weak store] _, complete in
                        defer { complete() }
                        guard let store, store.appleMusic.contentIsCurrent(epoch) else { return }
                        store.appleMusic.playQueued(entry)
                    }
                    return row
                }
                controller.pushTemplate(CPListTemplate(title: "Playing Next", sections: [CPListSection(items: rows)]), animated: true, completion: nil)
                return
            }
            let snapshot = store.musicQueue
            let ids = snapshot.map { $0.Id + "\u{0}" + ($0.PlaylistItemId ?? "") }
            let rows = snapshot.enumerated().filter { $0.offset >= max(0, store.musicIndex) }
                .prefix(CPListTemplate.maximumItemCount).map { index, item -> CPListItem in
                    let row = CPListItem(text: item.title, detailText: item.subtitle)
                    row.isPlaying = index == store.musicIndex
                    let context = store.accountContext
                    row.handler = { [weak self, weak store] _, complete in
                        guard let self, let store else { complete(); return }
                        self.enqueueCarPlayWork(completion: complete) { [weak self] store, currentContext, generation in
                            guard let self, context == currentContext, self.current(store, context, generation),
                                  let selected = CarPlayQueueSelection.index(snapshot: ids, current: store.musicQueue.map { $0.Id + "\u{0}" + ($0.PlaylistItemId ?? "") }, selected: index) else { return }
                            // Retain queue history, duplicate occurrences, shuffle and repeat state.
                            if let room = store.roomMusic, room.ownsMusic(store) {
                                guard let occurrence = NativeRoomID.parse(item.PlaylistItemId ?? "") else { return }
                                await room.performMusic(.select(occurrence)).value
                            } else {
                                await store.play(store.musicQueue[selected], fromBeginning: true, queueIndex: selected)
                            }
                        }
                    }
                    return row
                }
            controller.pushTemplate(CPListTemplate(title: "Playing Next", sections: [CPListSection(items: rows)]), animated: true, completion: nil)
        }
    }
    private func showAppleNowPlaying() {
        guard let store = NativeIntegrations.shared.store, store.appleMusic.hasPlayback,
              store.appleMusic.contentIsCurrent(store.appleMusic.contentEpoch),
              controller?.topTemplate !== CPNowPlayingTemplate.shared else { return }
        controller?.pushTemplate(CPNowPlayingTemplate.shared, animated: true, completion: nil)
    }

    private func showProblem(_ detail: String) {
        guard let controller else { return }
        let alert = CPAlertTemplate(titleVariants: [detail], actions: [
            CPAlertAction(title: "OK", style: .default) { [weak controller] _ in
                controller?.dismissTemplate(animated: true, completion: nil)
            }
        ])
        controller.presentTemplate(alert, animated: true, completion: nil)
    }

    @available(iOS 16.0, *)
    private func openAppleLibrary() {
        let categories: [(String, String)] = [("Playlists", "music.note.list"), ("Artists", "music.mic"),
            ("Albums", "square.stack"), ("Songs", "music.note"), ("Downloaded songs", "arrow.down.circle")]
        let rows = categories.map { title, symbol -> CPListItem in
            let row = CPListItem(text: title, detailText: title == "Playlists" ? "Includes playlists imported into Apple Music" : nil, image: UIImage(systemName: symbol))
            row.accessoryType = .disclosureIndicator
            row.handler = { [weak self] _, complete in self?.openAppleCategory(title); complete() }
            return row
        }
        controller?.pushTemplate(CPListTemplate(title: "Apple Music", sections: [CPListSection(items: rows)]), animated: true, completion: nil)
    }

    @available(iOS 16.0, *)
    private func openAppleCategory(_ title: String) {
        let template = message(title, detail: "Loading your Apple Music library")
        controller?.pushTemplate(template, animated: true, completion: nil)
        switch title {
        case "Playlists": appleLibraryPage(MusicKit.Playlist.self, title: title, into: template)
        case "Artists": appleLibraryPage(MusicKit.Artist.self, title: title, into: template)
        case "Albums": appleLibraryPage(MusicKit.Album.self, title: title, into: template)
        default: appleLibraryPage(MusicKit.Song.self, title: title, downloaded: title == "Downloaded songs", into: template)
        }
    }

    @available(iOS 16.0, *)
    private func appleLibraryPage<Item: MusicLibraryRequestable>(_ type: Item.Type, title: String, downloaded: Bool = false, into template: CPListTemplate) {
        loadApple(title: title, into: template) {
            var request = MusicLibraryRequest<Item>()
            request.limit = 40
            request.includeOnlyDownloadedContent = downloaded
            return try await request.response().items
        }
    }

    /// Each page retains MusicKit's continuation; browsing never changes the phone's current filters.
    @available(iOS 16.0, *)
    private func loadApple<Item: MusicItem>(title: String, into template: CPListTemplate,
        selection: (@MainActor (Item) -> Void)? = nil, fetch: @escaping @MainActor () async throws -> MusicItemCollection<Item>) {
        enqueueCarPlayWork { [weak self, weak template] store, context, generation in
            guard let self, let template else { return }
            let model = store.appleMusic, epoch = model.contentEpoch
            do {
                guard model.contentIsCurrent(epoch) else { throw CancellationError() }
                let page = try await fetch()
                try Task.checkCancellation()
                guard self.current(store, context, generation), model.contentIsCurrent(epoch) else { return }
                let songPage = page as? MusicItemCollection<MusicKit.Song>
                let select: (@MainActor (AppleLibraryItem) -> Void)? = selection.map { typed in
                    { item in if let value = item.sdkItem as? Item { typed(value) } }
                }
                var rows = self.appleRows(page.compactMap { AppleLibraryItem($0) }, songPage: songPage, selection: select,
                    store: store, context: context, generation: generation, epoch: epoch)
                if page.hasNextBatch {
                    let more = CPListItem(text: "More " + title.lowercased(), detailText: "Continue browsing")
                    more.handler = { [weak self, weak template] _, complete in
                        defer { complete() }
                        guard let self, let template, self.current(store, context, generation), model.contentIsCurrent(epoch) else { return }
                        self.loadApple(title: title, into: template, selection: selection) {
                            try await page.nextBatch(limit: 40) ?? MusicItemCollection<Item>([])
                        }
                    }
                    rows.append(more)
                }
                template.updateSections([CPListSection(items: rows.isEmpty ? [self.information("No music found", detail: "Add music or import playlists on your iPhone.")] : rows)])
            } catch is CancellationError {} catch {
                guard self.current(store, context, generation), model.contentIsCurrent(epoch) else { return }
                let retry = CPListItem(text: "Try again", detailText: error.localizedDescription)
                retry.handler = { [weak self, weak template] _, complete in
                    if let template { self?.loadApple(title: title, into: template, selection: selection, fetch: fetch) }
                    complete()
                }
                template.updateSections([CPListSection(items: [retry])])
            }
        }
    }

    @available(iOS 16.0, *)
    private func appleRows(_ items: [AppleLibraryItem], songPage: MusicItemCollection<MusicKit.Song>?,
        selection: (@MainActor (AppleLibraryItem) -> Void)?, store: LibraryStore,
        context: UUID, generation: UUID, epoch: UUID) -> [CPListItem] {
        let model = store.appleMusic
        let songs = items.compactMap { item -> MusicKit.Song? in
            if case .song(let song) = item { return song }; return nil
        }
        return items.map { item -> CPListItem in
            let row: CPListItem
            switch item {
            case .song(let song):
                row = CPListItem(text: song.title, detailText: song.artistName)
                row.isEnabled = song.playParameters != nil
                row.handler = { [weak self, weak model] _, complete in
                    defer { complete() }
                    guard let self, let model, self.current(store, context, generation), model.contentIsCurrent(epoch) else { return }
                    model.play(song, source: .library, among: songs, continuing: songPage)
                }
            case .album(let album):
                row = CPListItem(text: album.title, detailText: album.artistName)
                row.accessoryType = .disclosureIndicator
                row.handler = { [weak self] _, complete in
                    defer { complete() }
                    guard let self, self.current(store, context, generation), model.contentIsCurrent(epoch) else { return }
                    let child = self.message(album.title, detail: "Loading songs")
                    self.controller?.pushTemplate(child, animated: true, completion: nil)
                    self.loadApple(title: album.title, into: child, selection: { (track: MusicKit.Track) in
                        guard model.contentIsCurrent(epoch) else { return }
                        model.play(album, source: .library, startingAt: track)
                    }) {
                        let detail = try await model.albumDetails(album, source: .library, epoch: epoch)
                        return detail.tracks ?? MusicItemCollection<MusicKit.Track>([])
                    }
                }
            case .artist(let artist):
                row = CPListItem(text: artist.name, detailText: "Albums")
                row.accessoryType = .disclosureIndicator
                row.handler = { [weak self] _, complete in
                    defer { complete() }
                    guard let self, self.current(store, context, generation), model.contentIsCurrent(epoch) else { return }
                    let child = self.message(artist.name, detail: "Loading albums")
                    self.controller?.pushTemplate(child, animated: true, completion: nil)
                    self.loadApple(title: artist.name, into: child) {
                        let detail = try await model.artistDetails(artist, source: .library, epoch: epoch)
                        return detail.albums ?? MusicItemCollection<MusicKit.Album>([])
                    }
                }
            case .playlist(let playlist):
                row = CPListItem(text: playlist.name, detailText: playlist.curatorName)
                row.accessoryType = .disclosureIndicator
                row.handler = { [weak self] _, complete in
                    defer { complete() }
                    guard let self, self.current(store, context, generation), model.contentIsCurrent(epoch) else { return }
                    let child = self.message(playlist.name, detail: "Loading playlist")
                    self.controller?.pushTemplate(child, animated: true, completion: nil)
                    self.loadApple(title: playlist.name, into: child, selection: { (entry: MusicKit.Playlist.Entry) in
                        guard model.contentIsCurrent(epoch) else { return }
                        model.play(playlist, source: .library, startingAt: entry)
                    }) {
                        let detail = try await model.playlistDetails(playlist, source: .library, epoch: epoch)
                        return detail.entries ?? MusicItemCollection<MusicKit.Playlist.Entry>([])
                    }
                }
            case .track(let track):
                row = CPListItem(text: track.title, detailText: track.artistName)
                row.isEnabled = track.playParameters != nil && selection != nil
                row.handler = { [weak self, weak model] _, complete in
                    defer { complete() }
                    guard let self, let model, self.current(store, context, generation), model.contentIsCurrent(epoch) else { return }
                    selection?(item)
                }
            case .entry(let entry):
                row = CPListItem(text: entry.title, detailText: entry.artistName)
                row.isEnabled = entry.playParameters != nil && selection != nil
                row.handler = { [weak self, weak model] _, complete in
                    defer { complete() }
                    guard let self, let model, self.current(store, context, generation), model.contentIsCurrent(epoch) else { return }
                    selection?(item)
                }
            }
            return row
        }
    }

    func sessionConfiguration(_ sessionConfiguration: CPSessionConfiguration, limitedUserInterfacesChanged limitedUserInterfaces: CPLimitableUserInterface) { reload() }
    func templateApplicationScene(_ templateApplicationScene: CPTemplateApplicationScene, didDisconnectInterfaceController interfaceController: CPInterfaceController) {
        generation = UUID()
        tasks.values.forEach { $0.cancel() }; tasks.removeAll(); playingRows.removeAll()
        subscriptions.removeAll()
        favoriteSubscription = nil
        CPNowPlayingTemplate.shared.updateNowPlayingButtons([])
        CPNowPlayingTemplate.shared.remove(self)
        controller = nil; carSession = nil
    }
}
#endif
