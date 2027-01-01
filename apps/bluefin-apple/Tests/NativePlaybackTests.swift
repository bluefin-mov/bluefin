import XCTest
import AVFoundation
import AVKit
import SwiftUI
import Combine
import CryptoKit
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

/// Run serially in the app-hosted BluefinTests scheme with the parent's final Rust archive.
/// These are synthetic-server native checks; they do not qualify a production server or audio route.
@MainActor final class NativePlaybackTests: XCTestCase {
    private var root: URL!
    private var files: NativePlaybackFixtures.Files!
    private var api: NativePlaybackHTTP!
    private var session: AccountSession!
    private var plans: [PlaybackPlan] = []
    private var cachedItems: Set<String> = []
    private var availableBefore: Int64 = 0
    private struct Page: Decodable { let Items: [OfflineRecord] }

    override func setUp() async throws {
        try await super.setUp()
        let fm = FileManager.default
        availableBefore = availableBytes()
        root = fm.temporaryDirectory.appendingPathComponent("BluefinNativeAcceptance-\(UUID().uuidString)", isDirectory: true)
        try fm.createDirectory(at: root, withIntermediateDirectories: true)
        root = root.resolvingSymlinksInPath()
        #if os(iOS)
        try fm.setAttributes([.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication], ofItemAtPath: root.path)
        #endif
        var values = URLResourceValues(); values.isExcludedFromBackup = true
        try root.setResourceValues(values)
        files = try await NativePlaybackFixtures.generate(in: root)
        for url in [files.video, files.audio] {
            let bytes = try Data(contentsOf: url)
            print("Native fixture \(url.lastPathComponent): \(bytes.count) bytes SHA256 \(SHA256.hash(data: bytes).map { String(format: "%02x", $0) }.joined())")
        }
        api = try NativePlaybackHTTP(files: files); try await api.start()
        session = AccountSession(server: api.origin, token: api.token, userId: "native-user",
                                 username: "Synthetic XCTest", deviceId: "native-xctest", allowHttp: true)
    }

    override func tearDown() async throws {
        var cleanupFailure: Error?
        if let session {
            for plan in plans {
                do { try await RustBridge.cleanupPlaybackPlan(plan, session: session) }
                catch { cleanupFailure = cleanupFailure ?? error }
            }
            if let root {
                for id in cachedItems {
                    do { try await RustBridge.notify("downloadRemove", session: session,
                        fields: ["cacheRoot": root.path, "itemId": id]) }
                    catch { cleanupFailure = cleanupFailure ?? error }
                }
            }
        }
        if let api { await api.stop() }
        if let root, FileManager.default.fileExists(atPath: root.path) {
            do { try FileManager.default.removeItem(at: root) }
            catch { cleanupFailure = cleanupFailure ?? error }
            XCTAssertFalse(FileManager.default.fileExists(atPath: root.path), "Owned test root survived cleanup")
        }
        print("Native test available bytes before=\(availableBefore) after=\(availableBytes()); volume-wide delta includes concurrent owners")
        plans = []; cachedItems = []; api = nil; session = nil; files = nil; root = nil
        try await super.tearDown()
        if let cleanupFailure { throw cleanupFailure }
    }

    func testListeningAdmissionDrainsPrefetchHoldsEOSAndRestoresTheLocalQueue() async throws {
        let a = MediaItem(Id: UUID().uuidString.lowercased(), Name: "Local first", Type: "Audio")
        let b = MediaItem(Id: UUID().uuidString.lowercased(), Name: "Held local next", Type: "Audio")
        let shared = UUID()
        let server = try NativePlaybackHTTP(files: files)
        let held = expectation(description: "The local prefetch plan is in flight")
        server.holdPlaybackInfoFor = b.Id
        server.onHeldPlaybackInfo = { held.fulfill() }
        try await server.start()
        var account = try XCTUnwrap(session)
        account.server = server.origin
        let queueKey = "bluefin.queue." + SHA256.hash(data: Data((account.server + "\u{0}" + account.userId).utf8))
            .map { String(format: "%02x", $0) }.joined()
        let previousSavedQueue = UserDefaults.standard.data(forKey: queueKey)
        defer {
            if let previousSavedQueue { UserDefaults.standard.set(previousSavedQueue, forKey: queueKey) }
            else { UserDefaults.standard.removeObject(forKey: queueKey) }
        }
        let store = LibraryStore()
        store.session = account
        let fixture = NativeListeningFixture(item: shared)
        let rooms = fixture.rooms(store)
        var following: Task<Void, Never>?
        do {
            await store.playMusic([a, b])
            let local = try XCTUnwrap(store.playback, store.error ?? "No local player")
            await fulfillment(of: [held], timeout: 5)
            local.player.pause()
            let saved = try XCTUnwrap(UserDefaults.standard.data(forKey: queueKey))
            await rooms.join(fixture.group)
            XCTAssertTrue(local.isStopped)
            let started = expectation(description: "Room follow entered its retained teardown wait")
            following = Task { started.fulfill(); await rooms.refreshNow() }
            await fulfillment(of: [started], timeout: 5)
            // The old plan cannot finish until this test releases it. Yield to
            // the real store/host path, then verify no successor was allocated.
            for _ in 0..<10 { await Task.yield() }
            let pendingRequests = await server.requests()
            XCTAssertFalse(pendingRequests.contains { $0.path.hasPrefix("/Items/\(shared.uuidString.lowercased())/PlaybackInfo") })
            XCTAssertNil(store.playback)
            await server.releaseHeldPlaybackInfo()
            await following?.value
            let player = try XCTUnwrap(store.playback, rooms.failure ?? store.error ?? "No listening player")
            XCTAssertTrue(rooms.joined)
            XCTAssertTrue(rooms.listening)
            XCTAssertNotNil(player.roomControlID)
            XCTAssertEqual(NativeRoomID.parse(player.item.Id), shared)
            let queue = try XCTUnwrap(player.player as? AVQueuePlayer)
            XCTAssertEqual(queue.items().count, 1)
            XCTAssertEqual(player.player.actionAtItemEnd, .pause)
            XCTAssertEqual(store.musicQueue.map { NativeRoomID.parse($0.Id) }, [shared])
            XCTAssertEqual(UserDefaults.standard.data(forKey: queueKey), saved,
                           "A joined room must not overwrite the saved local queue")

            player.setNextMusicCandidate(b, session: account)
            let endedItem = try XCTUnwrap(queue.currentItem)
            NotificationCenter.default.post(name: .AVPlayerItemDidPlayToEndTime, object: endedItem)
            for _ in 0..<100 {
                if player.roomObservation.ended { break }
                try await Task.sleep(nanoseconds: 10_000_000)
            }
            XCTAssertTrue(player.roomObservation.ended)
            XCTAssertFalse(player.isStopped, "Only the room may consume this playback turn")
            XCTAssertTrue(store.playback === player)
            XCTAssertEqual(queue.items().count, 1)
            let requests = await server.requests()
            XCTAssertEqual(requests.filter { $0.path.hasPrefix("/Items/\(b.Id)/PlaybackInfo") }.count, 1,
                           "Room playback must not re-prefetch the local successor")
            XCTAssertNil(player.preloadingFailure)
            await rooms.leave()
            try await store.drainRoomPlayback()
            XCTAssertNil(store.playback, "Leaving must not auto-resume the saved queue")
            XCTAssertEqual(store.musicQueue.map(\.Id), [a.Id, b.Id])
            XCTAssertEqual(store.musicIndex, 0)
            XCTAssertEqual(UserDefaults.standard.data(forKey: queueKey), saved)
        } catch {
            await server.releaseHeldPlaybackInfo()
            await following?.value
            await rooms.leave()
            store.dismissPlayback()
            try? await store.drainRoomPlayback()
            await server.stop()
            throw error
        }
        await server.stop()
    }

    func testOrdinaryMusicStillAdvancesDuplicateEntriesThroughItsPreparedNativeQueue() async throws {
        let a = MediaItem(Id: UUID().uuidString.lowercased(), Name: "Repeated local track", Type: "Audio")
        let b = MediaItem(Id: UUID().uuidString.lowercased(), Name: "Local tail", Type: "Audio")
        let account = try XCTUnwrap(session)
        let queueKey = "bluefin.queue." + SHA256.hash(data: Data((account.server + "\u{0}" + account.userId).utf8))
            .map { String(format: "%02x", $0) }.joined()
        let previousSavedQueue = UserDefaults.standard.data(forKey: queueKey)
        defer {
            if let previousSavedQueue { UserDefaults.standard.set(previousSavedQueue, forKey: queueKey) }
            else { UserDefaults.standard.removeObject(forKey: queueKey) }
        }
        let store = LibraryStore()
        store.session = account
        do {
            await store.playMusic([a, a, b])
            let player = try XCTUnwrap(store.playback, store.error ?? "No local music player")
            let queue = try XCTUnwrap(player.player as? AVQueuePlayer)
            for _ in 0..<200 {
                if queue.items().count == 2 && queue.currentItem?.status == .readyToPlay { break }
                if let failure = player.preloadingFailure { throw BluefinError.message(failure) }
                try await Task.sleep(nanoseconds: 10_000_000)
            }
            XCTAssertEqual(queue.items().count, 2)
            queue.pause()
            let first = queue.currentItem
            queue.advanceToNextItem()
            for _ in 0..<200 {
                if store.musicIndex == 1 && queue.items().count == 2 { break }
                if let failure = player.preloadingFailure { throw BluefinError.message(failure) }
                try await Task.sleep(nanoseconds: 10_000_000)
            }
            XCTAssertTrue(store.playback === player)
            XCTAssertNil(player.roomControlID)
            XCTAssertEqual(store.musicIndex, 1, "The second occurrence of the same media must remain distinct")
            XCTAssertEqual(player.item.Id, a.Id)
            XCTAssertFalse(first === queue.currentItem)
            XCTAssertEqual(queue.items().count, 2)
            queue.pause()
            queue.advanceToNextItem()
            for _ in 0..<200 {
                if store.musicIndex == 2 && player.item.Id == b.Id { break }
                try await Task.sleep(nanoseconds: 10_000_000)
            }
            XCTAssertTrue(store.playback === player)
            XCTAssertEqual(store.musicIndex, 2)
            XCTAssertEqual(player.item.Id, b.Id)
            XCTAssertEqual(store.musicQueue.map(\.Id), [a.Id, a.Id, b.Id])
        } catch {
            store.dismissPlayback()
            try? await store.drainRoomPlayback()
            throw error
        }
        store.dismissPlayback()
        try await store.drainRoomPlayback()
    }

    #if os(iOS) || (os(tvOS) && BLUEFIN_GPUI_TV)
    private struct LibraryPlayerHost: View {
        @ObservedObject var store: LibraryStore
        var body: some View {
            #if os(tvOS)
            Color.black.modifier(TVVideoPlaybackPresentation(active: true)).environmentObject(store)
            #else
            if let playback = store.playback {
                RoomPlayer(player: playback.player, playback: playback, movie: true, close: {})
                    .id(playback.id)
            }
            #endif
        }
    }

    private func issuedPlayRequest(_ library: GPUILibrary) async throws -> Data {
        let home = try await library.respond(Data(#"{"op":"page","shelf":"Home","start":0,"query":""}"#.utf8))
        let json = try JSONSerialization.jsonObject(with: home.data) as? [String: Any]
        let key = try XCTUnwrap((json?["items"] as? [[String: String]])?.first?["key"])
        return try JSONSerialization.data(withJSONObject: ["op":"play", "key":key])
    }

    private func frameReady(in host: UIViewController?) -> Bool {
        guard let host else { return false }
        if let player = host as? AVPlayerViewController { return player.isReadyForDisplay }
        func hasFrame(_ view: UIView) -> Bool {
            if let flat = view as? CinemaSurface.Screen, flat.video.isReadyForDisplay { return true }
            #if BLUEFIN_GPUI_TV || BLUEFIN_GPUI_FIRST || BLUEFIN_ROOMS
            if let screen = view as? RoomSurface.Screen, screen.hasPresentedFrame { return true }
            if let seat = view as? RoomSeat.Seat, seat.video.isReadyForDisplay { return true }
            #endif
            return view.subviews.contains(where: hasFrame)
        }
        if let view = host.viewIfLoaded, hasFrame(view) { return true }
        return frameReady(in: host.presentedViewController) || host.children.contains { frameReady(in: $0) }
    }

    func testGPUIPlayHasCapacityAndClosingCancelsUnpublishedVideo() async throws {
        let server = try NativePlaybackHTTP(files: files)
        let planHeld = expectation(description: "One video plan requested while reads are full")
        server.holdPlaybackInfoFor = "video"
        server.onHeldPlaybackInfo = { planHeld.fulfill() }
        try await server.start()
        let store = LibraryStore(loadSession: { nil })
        var account = try XCTUnwrap(session)
        account.server = server.origin
        store.session = account
        store.home.latest = [MediaItem(Id: "video", Name: "Test video", Type: "Movie")]
        let library = GPUILibrary(store)
        let play = try await issuedPlayRequest(library)
        store.loading = true
        let waiting = expectation(description: "All 16 Home reads have started")
        waiting.expectedFulfillmentCount = 16
        let reads = (0..<16).map { _ in
            Task { @MainActor in
                waiting.fulfill()
                _ = try? await library.respond(Data(#"{"op":"page","shelf":"Home","start":0,"query":"","settled":true}"#.utf8))
            }
        }
        await fulfillment(of: [waiting], timeout: 3)
        do { _ = try await issuedPlayRequest(library); XCTFail("Read limit not enforced") }
        catch is CancellationError {}
        let playing = Task { try await library.respond(play) }
        await fulfillment(of: [planHeld], timeout: 5)
        do { _ = try await library.respond(play); XCTFail("A second Play should be rejected") }
        catch is CancellationError {}
        library.close()
        await server.releaseHeldPlaybackInfo()
        for read in reads { read.cancel(); await read.value }
        do { _ = try await playing.value; XCTFail("Closed presentation returned a player") }
        catch is CancellationError {}
        XCTAssertNil(store.playback)
        XCTAssertFalse(store.startingPlayback)
        let requests = await server.requests()
        XCTAssertEqual(requests.filter { $0.path.hasPrefix("/Items/video/PlaybackInfo") }.count, 1)
        XCTAssertFalse(requests.contains { $0.path.hasPrefix("/Videos/") || $0.path.hasPrefix("/Sessions/Playing") })
        await server.stop()
    }

    func testGPUITitleArtPreservesTransparencyAndSeriesIdentity() async throws {
        let episode = MediaItem(Id: "episode", Type: "Episode", SeriesId: "series")
        XCTAssertEqual(ArtworkPlan.sources(for: episode, backdrop: false, titleLogo: true),
                       [ArtworkSource(id: "series", kind: "Logo", tag: nil)])
        let orphan = MediaItem(Id: "episode", Type: "Episode")
        XCTAssertTrue(ArtworkPlan.sources(for: orphan, backdrop: true, titleLogo: true).isEmpty)

        let image = UIGraphicsImageRenderer(size: CGSize(width: 210, height: 54)).image {
            UIColor.systemIndigo.setFill()
            $0.fill(CGRect(x: 14, y: 12, width: 183, height: 30))
        }
        let png = try XCTUnwrap(image.pngData())
        let server = try NativePlaybackHTTP(files: files)
        server.intercept = { request, respond in
            guard request.path.hasPrefix("/Items/video/Images/Logo?") else { return false }
            respond(.init(bytes: png, type: "image/png"))
            return true
        }
        try await server.start()
        let store = LibraryStore(loadSession: { nil })
        var local = try XCTUnwrap(session)
        local.server = server.origin
        store.session = local
        store.home.latest = [MediaItem(Id: "video", Name: "Test video", Type: "Movie", ImageTags: ["Logo":"v4"])]
        let library = GPUILibrary(store)
        defer { library.close() }
        let issued = try await issuedPlayRequest(library)
        let key = try XCTUnwrap((try JSONSerialization.jsonObject(with: issued) as? [String:String])?["key"])
        let request = try JSONSerialization.data(withJSONObject: ["op":"art", "key":key, "variant":"logo"])
        let reply = try await library.respond(request)
        XCTAssertTrue(reply.image)
        XCTAssertTrue(reply.data.starts(with: [0x89,0x50,0x4e,0x47]))
        let rendered = try XCTUnwrap(UIImage(data: reply.data)?.cgImage)
        XCTAssertTrue([CGImageAlphaInfo.premultipliedFirst, .premultipliedLast, .first, .last].contains(rendered.alphaInfo))
        XCTAssertEqual(Double(rendered.width) / Double(rendered.height), 210.0 / 54.0, accuracy: 0.02)
        let requests = await server.requests()
        XCTAssertEqual(requests.count, 1)
        XCTAssertTrue(requests.first?.path.contains("tag=v4") == true)
        await server.stop()
    }

    func testGPUIShuffleRequiresDistinctIssuedAudio() throws {
        let a = UUID(), b = UUID(), video = UUID()
        let issued = [a: MediaItem(Id:"a", Name:"First", Type:"Audio"),
                      b: MediaItem(Id:"b", Name:"Second", Type:"Audio"),
                      video: MediaItem(Id:"c", Name:"Video", Type:"Movie")]
        let first = a.uuidString.lowercased()
        func queue(_ keys: [String]) throws -> [MediaItem]? {
            try GPUILibrary.shuffleQueue(["key": first, "shuffle": keys], issued: issued)
        }
        XCTAssertNil(try GPUILibrary.shuffleQueue(["key": first], issued: issued))
        XCTAssertEqual(try queue([first, b.uuidString])?.map(\.Id), ["a", "b"])
        XCTAssertThrowsError(try queue([]))
        XCTAssertThrowsError(try queue([b.uuidString, first]))
        XCTAssertThrowsError(try queue([first, a.uuidString]))
        XCTAssertThrowsError(try queue([first, UUID().uuidString]))
        XCTAssertThrowsError(try queue([first, video.uuidString]))
        XCTAssertThrowsError(try queue(Array(repeating: first, count: 161)))
    }

    func testGPUIPlaylistCanRepeatATrackWithDistinctIssuedOccurrences() throws {
        let first = UUID(), repeatOccurrence = UUID()
        let issued = [first: MediaItem(Id: "same-track", Name: "First occurrence", Type: "Audio", PlaylistItemId: "first"),
            repeatOccurrence: MediaItem(Id: "same-track", Name: "Repeated occurrence", Type: "Audio", PlaylistItemId: "second")]
        let result = try XCTUnwrap(GPUILibrary.shuffleQueue(["key": first.uuidString,
            "shuffle": [first.uuidString, repeatOccurrence.uuidString]], issued: issued))
        XCTAssertEqual(result.map(\.Id), ["same-track", "same-track"])
        XCTAssertEqual(result.map(\.PlaylistItemId), ["first", "second"])
    }

    func testMusicCategoryNetworkPagesPreserveLargeCatalogTotalsAndTailItems() async throws {
        let server = try NativePlaybackHTTP(files: files)
        let totals = ["Audio": 17_568, "MusicAlbum": 8_691, "MusicArtist": 5_502]
        server.intercept = { request, respond in
            guard let components = URLComponents(string: "http://localhost" + request.path),
                  ["/Users/native-user/Items", "/Artists"].contains(components.path) else { return false }
            func value(_ name: String) -> String? {
                components.queryItems?.first { $0.name.lowercased() == name.lowercased() }?.value
            }
            let type = components.path == "/Artists" ? "MusicArtist" : value("includeItemTypes") ?? ""
            guard let total = totals[type], let start = Int(value("startIndex") ?? ""),
                  let limit = Int(value("limit") ?? "") else { return false }
            let end = min(total, start + limit)
            let rows = (start..<end).map { ["Id": "\(type)-\($0)", "Name": "Fixture \($0)", "Type": type] }
            guard let data = try? JSONSerialization.data(withJSONObject: ["Items": rows, "TotalRecordCount": total]) else { return false }
            respond(.init(bytes: data))
            return true
        }
        try await server.start()
        let store = LibraryStore(loadSession: { nil })
        var account = try XCTUnwrap(session)
        account.server = server.origin
        store.session = account
        do {
            for (category, total) in [(UnifiedMusicSection.songs, 17_568), (.albums, 8_691), (.artists, 5_502)] {
                let first = try await store.musicItems(type: category.mediaType, start: 0)
                XCTAssertEqual(first.Items.count, 60)
                XCTAssertEqual(first.TotalRecordCount, total)
                let tailStart = (total / 60) * 60
                let tail = try await store.musicItems(type: category.mediaType, start: tailStart)
                XCTAssertEqual(tail.TotalRecordCount, total)
                XCTAssertEqual(tail.Items.count, total - tailStart)
                XCTAssertEqual(tail.Items.last?.Id, "\(category.mediaType)-\(total - 1)")
            }
            let requests = await server.requests()
            XCTAssertEqual(requests.count, 6, "Browsing must fetch only requested pages, without an index scan or playback")
            XCTAssertFalse(requests.contains { $0.path.contains("/PlaybackInfo") || $0.path.hasPrefix("/Audio/") })
        } catch {
            await server.stop()
            throw error
        }
        await server.stop()
    }

    func testFailedNetworkAudioRequestsFreshPlaybackWhenRetried() async throws {
        let server = try NativePlaybackHTTP(files: files)
        server.publicPaths = ["/missing-audio.m4a"]
        try await server.start()
        let url = try XCTUnwrap(URL(string: server.origin + "/missing-audio.m4a"))
        let playback = try PlaybackController(item: MediaItem(Id: "unavailable", Name: "Unavailable fixture", Type: "Audio"),
                                              url: url, plan: nil, session: nil)
        let retried = expectation(description: "Failed audio requests a fresh preparation")
        playback.onReplay = { retried.fulfill() }
        playback.resume()
        do {
            let deadline = ProcessInfo.processInfo.systemUptime + 10
            while playback.failure == nil && ProcessInfo.processInfo.systemUptime < deadline {
                try await Task.sleep(nanoseconds: 20_000_000)
            }
            XCTAssertNotNil(playback.failure, "The loopback missing asset must fail in AVPlayer")
            XCTAssertTrue(playback.player.currentItem == nil || playback.player.currentItem?.status == .failed,
                          "AVQueuePlayer may eject the failed item before error presentation")
            playback.resume()
            await fulfillment(of: [retried], timeout: 2)
            try await playback.stop().value
        } catch {
            try? await playback.stop().value
            await server.stop()
            throw error
        }
        await server.stop()
    }

    func testGPUIMusicBrowsePlaysNetworkAudioAndKeepsWorkingWhenMinimized() async throws {
        let server = try NativePlaybackHTTP(files: files)
        let songs = try JSONSerialization.data(withJSONObject: ["Items": [
            ["Id": "audio", "Name": "Original loopback tone", "Type": "Audio",
             "MediaType": "Audio", "Artists": ["Synthetic fixture"], "RunTimeTicks": 40_000_000]
        ], "TotalRecordCount": 1])
        server.intercept = { request, respond in
            let path = request.path.components(separatedBy: "?")[0]
            guard path == "/Users/native-user/Items" else { return false }
            respond(.init(bytes: songs))
            return true
        }
        try await server.start()
        let store = LibraryStore(loadSession: { nil })
        var account = try XCTUnwrap(session)
        account.server = server.origin
        store.session = account
        let queueKey = "bluefin.queue." + SHA256.hash(data: Data((account.server + "\u{0}" + account.userId).utf8))
            .map { String(format: "%02x", $0) }.joined()
        let previousSavedQueue = UserDefaults.standard.data(forKey: queueKey)
        defer {
            if let previousSavedQueue { UserDefaults.standard.set(previousSavedQueue, forKey: queueKey) }
            else { UserDefaults.standard.removeObject(forKey: queueKey) }
        }
        let library = GPUILibrary(store)
        defer { library.close() }
        do {
            let page = try await library.respond(Data(#"{"op":"page","shelf":"Music","start":0,"query":"music:Songs|"}"#.utf8))
            let values = try XCTUnwrap(try JSONSerialization.jsonObject(with: page.data) as? [String: Any])
            let track = try XCTUnwrap((values["items"] as? [[String: String]])?.first)
            XCTAssertEqual(track["kind"], "Audio")
            XCTAssertEqual(track["source"], "personalLibrary")
            let beforePlay = await server.requests()
            XCTAssertFalse(beforePlay.contains { $0.path.contains("/PlaybackInfo") || $0.path.hasPrefix("/Audio/") })
            let key = try XCTUnwrap(track["key"])
            let reply = try await library.respond(JSONSerialization.data(withJSONObject: ["op": "play", "key": key]))
            let result = try XCTUnwrap(try JSONSerialization.jsonObject(with: reply.data) as? [String: Any])
            XCTAssertEqual(result["playing"] as? Bool, true)
            let playback = try XCTUnwrap(store.playback, store.error ?? "Music handoff did not create a player")
            XCTAssertTrue(playback.player is AVQueuePlayer)
            try await waitForPlayback(playback) { playback.isPlaying && playback.positionSeconds > 0.1 }
            XCTAssertEqual(store.musicQueue.map(\.Id), ["audio"])
            store.musicExpanded = false
            #if os(iOS)
            let dock = UIHostingController(rootView: NativeMusicDock(bottom: 84, height: .constant(0)).environmentObject(store))
            let fitted = dock.sizeThatFits(in: CGSize(width: 320, height: 640))
            XCTAssertGreaterThan(fitted.height, 84 + 44)
            XCTAssertLessThanOrEqual(fitted.width, 320.5)
            #endif
            XCTAssertTrue(store.playback === playback)
            playback.toggle()
            try await waitForPlayback(playback) { !playback.isPlaying && playback.player.rate == 0 }
            let pausedAt = playback.player.currentTime().seconds
            try await Task.sleep(nanoseconds: 100_000_000)
            XCTAssertEqual(playback.player.currentTime().seconds, pausedAt, accuracy: 0.1)
            playback.toggle()
            try await waitForPlayback(playback) { playback.isPlaying && playback.player.currentTime().seconds > pausedAt + 0.1 }
            let requests = await server.requests()
            XCTAssertTrue(requests.contains { $0.path.hasPrefix("/Items/audio/PlaybackInfo") })
            XCTAssertTrue(requests.contains { $0.path.hasPrefix("/Audio/audio/") })
            XCTAssertTrue(requests.contains { $0.path == "/Sessions/Playing" })
            store.dismissPlayback()
            try await store.drainRoomPlayback()
        } catch {
            store.dismissPlayback()
            try? await store.drainRoomPlayback()
            await server.stop()
            throw error
        }
        await server.stop()
    }

    /// Use the normal Home handle, media plan, HTTP ranges, decoder and presentation.
    /// The short intro fixture cannot detect a restart followed by eight seconds of play.
    func testContinueWatchingResumesOnAbsoluteTimeline() async throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let original = scene.windows.first(where: \.isKeyWindow)
        let fixture = root.appendingPathComponent("resume.mp4")
        try await NativePlaybackFixtures.makeVideo(fixture, seconds: 16)
        let server = try NativePlaybackHTTP(files: .init(video: fixture, audio: files.audio))
        var account = try XCTUnwrap(session)
        let store = LibraryStore(loadSession: { nil })
        let item = MediaItem(Id: "video", Name: "Resume", Type: "Movie", RunTimeTicks: 160_000_000,
                             UserData: UserData(PlaybackPositionTicks: 51_250_000))
        try await server.start()
        account.server = server.origin
        store.session = account
        store.home.resume = [item]
        let library = GPUILibrary(store)
        let window = UIWindow(windowScene: scene)
        defer {
            library.close()
            window.isHidden = true
            original?.makeKey()
        }
        window.rootViewController = UIHostingController(rootView: LibraryPlayerHost(store: store))
        window.makeKeyAndVisible()
        do {
            let play = try await issuedPlayRequest(library)
            let target = Double(item.resumeTicks) / 10_000_000
            let tap = ProcessInfo.processInfo.systemUptime
            _ = try await library.respond(play)
            let playback = try XCTUnwrap(store.playback, store.error ?? "No player")
            let published = ProcessInfo.processInfo.systemUptime
            XCTAssertEqual(playback.item.Id, item.Id)
            XCTAssertEqual(playback.playMethod, "DirectPlay")
            try await waitForPlayback(playback) { playback.started && playback.player.currentItem?.status == .readyToPlay }
            let start = ProcessInfo.processInfo.systemUptime
            let initial = playback.lyricPositionSeconds
            XCTAssertEqual(initial, target, accuracy: 1)
            var firstFrame: Double?
            var motion: Double?
            var stalled = false
            while ProcessInfo.processInfo.systemUptime - start < 8 {
                let now = ProcessInfo.processInfo.systemUptime
                if firstFrame == nil && self.frameReady(in: window.rootViewController) { firstFrame = now }
                if motion == nil && playback.lyricPositionSeconds > initial + 0.001 { motion = now }
                if let failure = playback.failure { throw BluefinError.message(failure) }
                stalled = stalled || playback.recoveringVideo
                try await Task.sleep(nanoseconds: 20_000_000)
            }
            let elapsed = ProcessInfo.processInfo.systemUptime - start
            let advanced = playback.lyricPositionSeconds - initial
            let frameTime = try XCTUnwrap(firstFrame)
            let motionTime = try XCTUnwrap(motion)
            let events = playback.player.currentItem?.accessLog()?.events ?? []
            let stalls = events.reduce(0) { $0 + max(0, $1.numberOfStalls) }
            let ms = { (time: Double) in Int((time - tap) * 1000) }
            print("GPUI resume handoffMs=\(ms(published)) startMs=\(ms(start)) frameMs=\(ms(frameTime)) motionMs=\(ms(motionTime)) errorS=\(initial - target) advanceS=\(advanced) elapsedS=\(elapsed) events=\(events.count) stalls=\(stalls)")
            XCTAssertLessThanOrEqual(start - tap, 10)
            XCTAssertLessThan(elapsed, 8.5, "Sampler could not observe the eight-second window")
            XCTAssertGreaterThan(advanced, 6)
            XCTAssertFalse(stalled)
            XCTAssertEqual(stalls, 0)
            XCTAssertTrue(store.playback === playback)
            // A paused seek has to reach the decoder, not just update a UI label.
            playback.pause()
            let beforeSeek = ProcessInfo.processInfo.systemUptime
            playback.seek(seconds: 3.25)
            try await waitForPlayback(playback) {
                abs(playback.player.currentTime().seconds - 3.25) < 0.1 &&
                    abs(playback.positionSeconds - 3.25) < 0.1
            }
            let seekMs = Int((ProcessInfo.processInfo.systemUptime - beforeSeek) * 1000)
            XCTAssertEqual(playback.player.rate, 0)
            playback.resume()
            try await waitForPlayback(playback) { playback.player.currentTime().seconds > 3.5 }
            print("GPUI paused seekMs=\(seekMs)")
            let requests = await server.requests()
            XCTAssertEqual(requests.filter { $0.path.hasPrefix("/Items/video/PlaybackInfo") }.count, 1)
            XCTAssertTrue(requests.contains { $0.path.hasPrefix("/Videos/video/stream.mp4") && $0.headers["range"] != nil })
            XCTAssertEqual(requests.filter { $0.path == "/Sessions/Playing" }.count, 1)
        } catch {
            store.dismissPlayback()
            try? await store.drainRoomPlayback()
            await server.stop()
            throw error
        }
        store.dismissPlayback()
        do { try await store.drainRoomPlayback() }
        catch { await server.stop(); throw error }
        await server.stop()
    }

    func testGPUIPrivateVideoStartup() async throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let original = scene.windows.first(where: \.isKeyWindow)
        defer { original?.makeKey() }
        let store = LibraryStore(loadSession: { nil })
        store.session = session
        let library = GPUILibrary(store)
        defer { library.close() }
        let preference = "bluefin.gpui.publicPreferences.v1"
        let saved = UserDefaults.standard.object(forKey: preference)
        defer { UserDefaults.standard.set(saved, forKey: preference) }
        for (mode, startTicks) in zip(["on", "off", "auto"], [Int64(0), 6_000_000, 0]) {
            UserDefaults.standard.set(try JSONEncoder().encode(["gpui_rooms": mode]), forKey: preference)
            let window = UIWindow(windowScene: scene)
            defer { window.isHidden = true }
            window.rootViewController = UIHostingController(rootView: LibraryPlayerHost(store: store))
            window.makeKeyAndVisible()
            store.home.latest = [MediaItem(Id: "video", Name: "Test video", Type: "Movie", RunTimeTicks: 30_000_000,
                                           UserData: UserData(PlaybackPositionTicks: startTicks))]
            let before = await api.requests().count
            let play = try await issuedPlayRequest(library)
            let browsed = await api.requests().count
            XCTAssertEqual(browsed, before, "Browsing cached library items must not request media or a lease")
            let tap = ProcessInfo.processInfo.systemUptime
            _ = try await library.respond(play)
            let playback = try XCTUnwrap(store.playback, store.error ?? "No player")
            let handoff = ProcessInfo.processInfo.systemUptime
            #if BLUEFIN_GPUI_TV
            if mode != "auto" { XCTAssertEqual(playback.useRooms, mode == "on") }
            #endif
            do {
                try await waitForPlayback(playback) {
                    playback.player.timeControlStatus == .playing && scene.windows.contains { self.frameReady(in: $0.rootViewController) }
                }
                let playing = ProcessInfo.processInfo.systemUptime
                print("GPUI loopback mode=\(mode) resumeTicks=\(startTicks) handoffMs=\(Int((handoff - tap) * 1000)) playingAndFrameReadyMs=\(Int((playing - tap) * 1000))")
                XCTAssertGreaterThanOrEqual(playback.player.currentTime().seconds, Double(startTicks) / 10_000_000 - 0.01)
                try await waitForPlayback(playback) { playback.player.currentTime().seconds > Double(startTicks) / 10_000_000 + 0.1 }
                for _ in 0..<100 {
                    let requests = await api.requests().dropFirst(before)
                    if requests.contains(where: { $0.path == "/Sessions/Playing" }) { break }
                    try await Task.sleep(nanoseconds: 20_000_000)
                }
            } catch {
                store.dismissPlayback()
                try await store.drainRoomPlayback()
                throw error
            }
            store.dismissPlayback()
            try await store.drainRoomPlayback()
            let requests = await api.requests().dropFirst(before)
            XCTAssertEqual(requests.filter { $0.path.hasPrefix("/Items/video/PlaybackInfo") }.count, 1)
            XCTAssertEqual(requests.filter { $0.path == "/Sessions/Playing" }.count, 1)
        }
    }
    #endif

    func testNativeTransportCannotStartVideoHistoryBeforePresentation() async throws {
        let store = LibraryStore(loadSession: { nil })
        store.session = session
        await store.play(MediaItem(Id: "video", Name: "Presentation gate", Type: "Movie"))
        let playback = try XCTUnwrap(store.playback, store.error ?? "No player")
        do {
            try await waitForPlayback(playback) { playback.player.currentItem?.status == .readyToPlay }
            // AVKit controls the native transport directly, even during transitions.
            playback.player.play()
            try await waitForPlayback(playback) { playback.player.currentTime().seconds > 0.1 }
            let pending = await api.requests()
            XCTAssertFalse(pending.contains { $0.path.hasPrefix("/Sessions/Playing") })
            playback.videoPresentationDidAppear()
            playback.videoPresentationDidAppear()
            try await waitForPlayback(playback) { playback.player.currentTime().seconds > 0.3 }
        } catch {
            try await playback.stop().value
            throw error
        }
        try await playback.stop().value
        let requests = await api.requests()
        XCTAssertEqual(requests.filter { $0.path == "/Sessions/Playing" }.count, 1)
        XCTAssertEqual(requests.filter { $0.path == "/Sessions/Playing/Stopped" }.count, 1)
    }

    func testNativePresentationStartsAndResumesVideoWithoutTransportInput() async throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let originalWindow = scene.windows.first(where: \.isKeyWindow)
        defer { originalWindow?.makeKey() }
        for startTicks: Int64 in [0, 6_000_000] {
            let store = LibraryStore()
            store.session = session
            let item = MediaItem(Id: "video", Name: "Test video", Type: "Movie", RunTimeTicks: 30_000_000,
                                 UserData: UserData(PlaybackPositionTicks: startTicks))
            await store.play(item)
            let playback = try XCTUnwrap(store.playback, store.error ?? "No player")
            let window = UIWindow(windowScene: scene)
            do {
                let start = Double(startTicks) / 10_000_000
                try await waitForPlayback(playback) {
                    playback.player.currentItem?.status == .readyToPlay &&
                        playback.player.currentTime().seconds >= start - 0.01
                }
                XCTAssertEqual(playback.player.rate, 0, "Video should wait for its native presentation")
                #if os(tvOS)
                let host = UIHostingController(rootView: PlaybackScreen(playback: playback).environmentObject(store))
                #else
                let host = UIHostingController(rootView: NativeVideoPresentation(playback: playback) { _ in })
                #endif
                window.rootViewController = host
                window.makeKeyAndVisible()
                try await waitForPlayback(playback) {
                    playback.player.timeControlStatus == .playing && playback.player.currentTime().seconds > start + 0.1
                }
                playback.player.pause() // The native transport acts on AVPlayer directly.
                playback.videoPresentationDidAppear()
                XCTAssertEqual(playback.player.rate, 0, "A second appearance must preserve a user pause")
            } catch {
                window.isHidden = true
                try await playback.stop().value
                throw error
            }
            window.isHidden = true
            try await playback.stop().value
        }
    }

    #if os(iOS) || os(visionOS)
    func testNativePresentationFromAnAlreadyPresentedSearchSheet() async throws {
        try await verifyPresentation(from: .pageSheet, duringTransition: false)
    }

    func testNativePresentationFromAFullScreenSheet() async throws {
        try await verifyPresentation(from: .fullScreen, duringTransition: false)
    }

    func testNativePresentationWhileSearchSheetIsOpening() async throws {
        try await verifyPresentation(from: .pageSheet, duringTransition: true)
    }

    func testLibraryPreparationErrorIsVisibleAboveUtilitySheet() async throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let originalWindow = scene.windows.first(where: \.isKeyWindow)
        let originalOpenLibrary = NativeIntegrations.shared.openLibrary
        NativeIntegrations.shared.openLibrary = nil
        defer { NativeIntegrations.shared.openLibrary = originalOpenLibrary }
        let window = UIWindow(windowScene: scene)
        let store = LibraryStore(loadSession: { nil })
        let root = UIHostingController(rootView: RootView().environmentObject(store))
        window.rootViewController = root
        window.makeKeyAndVisible()
        for _ in 0..<100 {
            if NativeIntegrations.shared.openLibrary != nil { break }
            try await Task.sleep(nanoseconds: 20_000_000)
        }
        let openLibrary = try XCTUnwrap(NativeIntegrations.shared.openLibrary)
        openLibrary() // The same SwiftUI utility-sheet host used by Search.
        for _ in 0..<100 {
            if root.presentedViewController != nil { break }
            try await Task.sleep(nanoseconds: 20_000_000)
        }
        let sheet = try XCTUnwrap(root.presentedViewController, "The utility sheet did not open")
        try await Task.sleep(nanoseconds: 500_000_000)
        await store.play(MediaItem(Id: "BB377219-26D4-4242-A88E-7622E472CE92", Name: "Unavailable library", Type: "Movie"))
        func visibleController() -> UIViewController {
            var current: UIViewController = root
            while let presented = current.presentedViewController { current = presented }
            return current
        }
        for _ in 0..<100 {
            if visibleController() is UIAlertController { break }
            try await Task.sleep(nanoseconds: 20_000_000)
        }
        let alert = visibleController() as? UIAlertController
        print("Preparation-error visible controller: \(type(of: visibleController())); original utility retained: \(root.presentedViewController === sheet)")
        XCTAssertEqual(store.error, "Connect to your library before playing this item.")
        XCTAssertEqual(alert?.message, store.error, "A playback preparation error must be visible while a utility sheet is open.")
        store.error = nil
        await withCheckedContinuation { done in root.dismiss(animated: false) { done.resume() } }
        window.isHidden = true
        originalWindow?.makeKey()
    }

    private func verifyPresentation(from style: UIModalPresentationStyle, duringTransition: Bool) async throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let originalWindow = scene.windows.first(where: \.isKeyWindow)
        let window = UIWindow(windowScene: scene)
        let root = UIViewController()
        let host = NativeVideoPresentation.Host()
        root.addChild(host)
        root.view.addSubview(host.view)
        host.didMove(toParent: root)
        window.rootViewController = root
        window.makeKeyAndVisible()
        let sheet = UIViewController()
        sheet.modalPresentationStyle = style
        if duringTransition {
            root.present(sheet, animated: true)
        } else {
            await withCheckedContinuation { done in root.present(sheet, animated: false) { done.resume() } }
        }
        let playback = try PlaybackController(
            item: MediaItem(Id: "sheet-video", Name: "Sheet playback fixture", Type: "Movie"),
            url: files.video, plan: nil, session: nil)
        defer {
            window.isHidden = true
            originalWindow?.makeKey()
        }
        do {
            host.pending = playback
            host.reconcile()
            try await waitForPlayback(playback) {
                sheet.presentedViewController is AVPlayerViewController &&
                    playback.player.timeControlStatus == .playing
            }
            XCTAssertTrue(root.presentedViewController === sheet, "Playback must preserve the user's search sheet")
            XCTAssertFalse(playback.isStopped)
        } catch {
            await withCheckedContinuation { done in root.dismiss(animated: false) { done.resume() } }
            try await playback.stop().value
            throw error
        }
        await withCheckedContinuation { done in root.dismiss(animated: false) { done.resume() } }
        try await playback.stop().value
    }
    #endif

    func testLibraryVideoWithoutASessionReportsAConnectionError() async throws {
        let store = LibraryStore(loadSession: { nil })
        XCTAssertNil(store.error)
        await store.play(MediaItem(Id: "BB377219-26D4-4242-A88E-7622E472CE92", Name: "Unavailable library", Type: "Movie"))
        XCTAssertFalse(store.startingPlayback)
        XCTAssertNil(store.playback)
        XCTAssertEqual(store.error, "Connect to your library before playing this item.")
    }

    func testDVRSeparatesScheduledFromActiveAndCancelledTimers() {
        let rows = ["New", "InProgress", "Cancelled", "New", "Completed"].enumerated().map { index, status in
            MediaItem(Id: String(index), Status: status, StartDate: "2025-01-0\(5-index)T09:00:00Z")
        }
        XCTAssertEqual(DVRRecordingsView.upcomingTimers(rows).map(\.Id), ["3","0"])
        XCTAssertEqual(rows.filter(DVRRecordingsView.active).map(\.Id), ["1"])
    }

    func testDVRMetadataAndProgramArtwork() throws {
        let dto = #"{"Id":"timer","ChannelId":"station","ProgramId":"guide","SeriesId":"series","EpisodeTitle":"Home vs Away","CompletionPercentage":64.5,"PostPaddingSeconds":300,"MediaSources":[{"Size":6073741824}],"ImageTags":{"Primary":"tag"}}"#
        var item = try JSONDecoder().decode(MediaItem.self, from: Data(dto.utf8))
        XCTAssertEqual(item.MediaSources?.first?.Size, 6_073_741_824)
        XCTAssertEqual(item.PostPaddingSeconds, 300)
        XCTAssertEqual(DVRRecordingsView.recordingProgress(item), 0.645, accuracy: 0.001)
        item.CompletionPercentage = 120
        XCTAssertEqual(DVRRecordingsView.recordingProgress(item), 1)
        item.CompletionPercentage = .nan
        XCTAssertEqual(DVRRecordingsView.recordingProgress(item), 0)
        XCTAssertEqual(DVRRecordingsView.imageItem(item, scheduled: false).Id, "timer")
        let program = DVRRecordingsView.imageItem(item, scheduled: true)
        XCTAssertEqual(program.Id, "guide")
        XCTAssertEqual(program.ImageTags?["Primary"], "tag")
        item.ProgramId = nil
        XCTAssertEqual(DVRRecordingsView.imageItem(item, scheduled: true).Id, "series")
        item.SeriesId = nil
        XCTAssertEqual(DVRRecordingsView.imageItem(item, scheduled: true).Id, "station")
        item.ChannelId = nil
        XCTAssertNil(DVRRecordingsView.imageItem(item, scheduled: true).ImageTags)
    }

    func testVideoPauseBeforeReadinessCancelsAutoplay() async throws {
        let item = MediaItem(Id: "video", Name: "Paused launch", Type: "Movie", RunTimeTicks: 30_000_000)
        let playback = try PlaybackController(item: item, url: files.video, plan: nil, session: nil,
                                              localStartTicks: 6_000_000)
        XCTAssertTrue(playback.openingVideo)
        // No actor suspension between construction, presentation and cancellation.
        playback.videoPresentationDidAppear()
        playback.pause()
        XCTAssertFalse(playback.openingVideo)
        do {
            try await waitForPlayback(playback) {
                playback.player.currentItem?.status == .readyToPlay && playback.player.currentTime().seconds >= 0.59
            }
            XCTAssertEqual(playback.player.rate, 0)
            playback.resume()
            try await waitForPlayback(playback) {
                playback.player.timeControlStatus == .playing && playback.player.currentTime().seconds > 0.7
            }
        } catch {
            try await playback.stop().value
            throw error
        }
        try await playback.stop().value
    }

    private func waitForPlayback(_ playback: PlaybackController, until condition: () -> Bool) async throws {
        let deadline = ProcessInfo.processInfo.systemUptime + 10
        while !condition() {
            if let failure = playback.failure { throw BluefinError.message(failure) }
            guard ProcessInfo.processInfo.systemUptime < deadline else {
                throw BluefinError.message("Timed out waiting for the native video player (rate \(playback.player.rate), position \(playback.player.currentTime().seconds)).")
            }
            try await Task.sleep(nanoseconds: 20_000_000)
        }
    }

    // Four seconds of synthetic teal H.264 and silent 48 kHz 5.1 TrueHD.
    // This exercises the actual decoder and audio bridge, not an Atmos sink.
    func testTrueHDMatroskaKeepsVideoLocalAndDeliversAudio() async throws {
        let mkv = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "surround", withExtension: "mkv"))
        await api.stop()
        api = try NativePlaybackHTTP(files: files, mkv: mkv)
        try await api.start()
        session.server = api.origin
        let store = LibraryStore(loadSession: { nil })
        store.session = session
        await store.play(MediaItem(Id: "video", Name: "Surround", Type: "Movie", RunTimeTicks: 40_000_000))
        let playback = try XCTUnwrap(store.playback, store.error ?? "No player")
        defer { store.dismissPlayback() }
        let audio = try XCTUnwrap(playback.remux?.audioDelivery)
        XCTAssertTrue(audio.lowercased().contains("bridge"), audio)
        XCTAssertEqual(playback.playMethod, "DirectPlay")
        playback.videoPresentationDidAppear()
        try await waitForPlayback(playback) { playback.isPlaying && playback.player.currentTime().seconds > 0 }
        let item = try XCTUnwrap(playback.player.currentItem)
        // Streaming HLS assets need not enumerate file tracks. Inspect the
        // active player item once decoding is underway.
        let audioTracks = item.tracks.filter { $0.isEnabled && $0.assetTrack?.mediaType == .audio }
        let group = try await item.asset.loadMediaSelectionGroup(for: .audible)
        let selected = group.flatMap { item.currentMediaSelection.selectedMediaOption(in: $0) }
        print("Surround playback audio=\(audio), active audio tracks=\(audioTracks.count), selected audio=\(selected != nil)")
        XCTAssertTrue(!audioTracks.isEmpty || selected != nil)
    }

    // Thirty seconds of silent blue frames generated by ffmpeg's color source.
    func testMatroskaOnDeviceWithoutServerEncoding() async throws {
        let mkv = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "blue-frame", withExtension: "mkv"))
        await api.stop()
        api = try NativePlaybackHTTP(files: files, mkv: mkv)
        try await api.start()
        session.server = api.origin
        let store = LibraryStore(loadSession: { nil })
        store.session = session
        let video = MediaItem(Id: "video", Name: "Blue", Type: "Movie", RunTimeTicks: 300_000_000)
        let start = ProcessInfo.processInfo.systemUptime
        await store.play(video)
        let playback = try XCTUnwrap(store.playback, store.error ?? "No player")
        defer { store.dismissPlayback() }
        XCTAssertNotNil(playback.remux)
        playback.videoPresentationDidAppear()
        try await waitForPlayback(playback) { playback.isPlaying && playback.player.currentTime().seconds > 0 }
        XCTAssertTrue(playback.isPlaying)
        print("Matroska playingMs=\(Int((ProcessInfo.processInfo.systemUptime - start) * 1000))")
        #if os(tvOS) && BLUEFIN_GPUI_TV
        let savedMode = UserDefaults.standard.object(forKey: PlayerRoomMode.preferenceKey)
        defer { UserDefaults.standard.set(savedMode, forKey: PlayerRoomMode.preferenceKey) }
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let original = scene.windows.first(where: \.isKeyWindow)
        let window = UIWindow(windowScene: scene)
        defer { window.isHidden = true; original?.makeKey() }
        let controller = UIHostingController(rootView: RoomPlayer(player: playback.player, playback: playback, movie: true, close: {}))
        window.rootViewController = controller
        window.makeKeyAndVisible()
        func find<T: UIView>(_ type: T.Type, in view: UIView) -> T? {
            if let result = view as? T { return result }
            for child in view.subviews {
                if let result = find(type, in: child) { return result }
            }
            return nil
        }
        func send(_ keys: [UIPress.PressType], to press: (UIPress.PressType, Bool, Bool) -> Void) async throws {
            for key in keys {
                press(key, true, false)
                press(key, false, false)
                try await Task.sleep(nanoseconds: 75_000_000)
            }
        }
        func changeMode(_ press: (UIPress.PressType, Bool, Bool) -> Void) async throws {
            // More is the last tool. Native / Return to room follows the playback options.
            let actions: [UIPress.PressType] = [.select, .upArrow] + Array(repeating: .rightArrow, count: 6) + [.select]
            let count = 2 + (playback.videoAccount == nil ? 0 : 1) + (playback.onVideoOptions == nil ? 0 : 1)
            try await send(actions + Array(repeating: .downArrow, count: count) + [.select], to: press)
        }
        let first = try XCTUnwrap(playback.player.currentItem)
        // The fixture has four consecutive skip prompts through 2.5 seconds.
        try await waitForPlayback(playback) { playback.player.currentTime().seconds > 2.6 && playback.activeSkipSegment == nil }
        if !RoomPolicy.shared.useRooms {
            try await waitForPlayback(playback) { find(CinemaSurface.Screen.self, in: window)?.video.isReadyForDisplay == true }
            let flat = try XCTUnwrap(find(CinemaSurface.Screen.self, in: window))
            try await changeMode(flat.owner.press)
        }
        try await waitForPlayback(playback) { find(RoomSurface.Screen.self, in: window)?.hasPresentedFrame == true }
        let room = try XCTUnwrap(find(RoomSurface.Screen.self, in: window))
        let before = playback.player.currentTime().seconds

        // From Play, Up lands on Remote. Left opens Lighting without going through More.
        try await send([.select, .upArrow, .leftArrow, .select, .leftArrow, .select], to: room.owner.press)
        // Choose the first fixture in the single-column list and turn it on.
        try await send([.downArrow, .select, .select], to: room.owner.press)
        let interior = room.owner.settings.interior
        func lamps() -> [RoomBulb] { room.owner.settings.lamps[interior] }
        XCTAssertGreaterThan(room.owner.settings.light, 0)
        XCTAssertEqual(lamps().first?.brightness, 100)
        XCTAssertTrue(lamps().dropFirst().allSatisfy { $0.brightness == 0 })
        try await send([.downArrow, .leftArrow], to: room.owner.press)
        XCTAssertEqual(lamps().first?.brightness, 95)
        try await send([.upArrow, .select], to: room.owner.press)
        XCTAssertEqual(lamps().first?.brightness, 0)
        try await send([.select, .downArrow, .downArrow, .select, .rightArrow], to: room.owner.press)
        XCTAssertEqual(lamps().first?.brightness, 95)
        XCTAssertEqual(lamps().first?.kelvin, 2800)
        try await send([.downArrow, .rightArrow, .select], to: room.owner.press)
        XCTAssertEqual(lamps().first?.rgb, 0xff4242)
        // Back returns to Color and warmth. Check Options and the return target.
        try await send([.menu, .downArrow, .select, .menu, .upArrow], to: room.owner.press)
        // Select All lights. Toggling the group must restore each lamp's own brightness.
        try await send([.upArrow, .upArrow, .upArrow, .select, .upArrow, .select, .select], to: room.owner.press)
        XCTAssertTrue(lamps().allSatisfy { $0.brightness == 0 })
        try await send([.select], to: room.owner.press)
        XCTAssertEqual(lamps().first?.brightness, 95)
        XCTAssertEqual(lamps().first?.rgb, 0xff4242)
        XCTAssertTrue(lamps().dropFirst().allSatisfy { $0.brightness == 100 })
        try await send([.menu, .rightArrow, .select], to: room.owner.press)
        try await waitForPlayback(playback) { room.owner.settings.remoteOpen }
        // Back returns to Remote, so Right opens View. Move to On from any saved mode.
        try await send([.menu, .rightArrow, .select, .leftArrow, .leftArrow, .select], to: room.owner.press)
        XCTAssertEqual(PlayerRoomMode.current(), .on)
        // Look behind follows the distance controls in both the Den and Penthouse.
        try await send([.downArrow, .downArrow, .select, .downArrow, .select], to: room.owner.press)
        XCTAssertTrue(room.owner.settings.rear)
        // Back returns to Camera position. Switch to Off without replacing the item.
        try await send([.menu, .upArrow, .upArrow, .rightArrow, .select], to: room.owner.press)
        try await waitForPlayback(playback) { find(CinemaSurface.Screen.self, in: window)?.video.isReadyForDisplay == true }
        XCTAssertEqual(PlayerRoomMode.current(), .off)
        XCTAssertTrue(playback.player.currentItem === first)
        let flat = try XCTUnwrap(find(CinemaSurface.Screen.self, in: window))
        try await send([.menu, .leftArrow, .leftArrow, .leftArrow, .select, .leftArrow, .select], to: flat.owner.press)
        try await waitForPlayback(playback) { find(RoomSurface.Screen.self, in: window)?.hasPresentedFrame == true }
        XCTAssertEqual(PlayerRoomMode.current(), .on)
        let restored = try XCTUnwrap(find(RoomSurface.Screen.self, in: window))
        try await send([.downArrow, .downArrow, .select], to: restored.owner.press)
        XCTAssertFalse(restored.owner.settings.rear)
        XCTAssertFalse(restored.owner.menuOpen)
        XCTAssertTrue(playback.player.currentItem === first)
        try await changeMode(restored.owner.press)
        try await waitForPlayback(playback) { find(CinemaSurface.Screen.self, in: window)?.video.isReadyForDisplay == true }
        XCTAssertTrue(playback.player.currentItem === first)
        let screen = try XCTUnwrap(find(CinemaSurface.Screen.self, in: window))
        try await changeMode(screen.owner.press)
        try await waitForPlayback(playback) { find(RoomSurface.Screen.self, in: window)?.hasPresentedFrame == true }
        XCTAssertTrue(playback.player.currentItem === first)
        XCTAssertGreaterThan(playback.player.currentTime().seconds, before)
        #endif
        playback.seek(seconds: 8)
        try await waitForPlayback(playback) { playback.player.currentTime().seconds >= 7.8 }
        let requests = await api.requests()
        XCTAssertTrue(requests.contains { $0.path.contains("/stream.mkv") })
        XCTAssertFalse(requests.contains { $0.path.contains(".m3u8") })
        store.dismissPlayback()
        try await store.drainRoomPlayback()
    }

    func testResumeAndTimedSkipUseServerMarkers() async throws {
        let store = LibraryStore()
        store.session = session
        let video = MediaItem(Id: "video", Name: "Original marked video", Type: "Movie",
                              RunTimeTicks: 30_000_000, UserData: UserData(PlaybackPositionTicks: 6_000_000))
        await store.play(video)
        let playback = try XCTUnwrap(store.playback, store.error ?? "No player")
        playback.videoPresentationDidAppear()
        do {
            for _ in 0..<100 {
                if playback.activeSkipSegment?.kind == .intro { break }
                if let failure = playback.failure { throw BluefinError.message(failure) }
                try await Task.sleep(nanoseconds: 15_000_000)
            }
            let skip = try XCTUnwrap(playback.activeSkipSegment)
            XCTAssertEqual(skip.kind, .intro)
            XCTAssertGreaterThanOrEqual(playback.player.currentTime().seconds, 0.59)
            XCTAssertLessThan(playback.player.currentTime().seconds, 1.6)
            playback.skip(skip)
            for _ in 0..<30 {
                if playback.player.currentTime().seconds >= 1.59 { break }
                try await Task.sleep(nanoseconds: 10_000_000)
            }
            XCTAssertGreaterThanOrEqual(playback.player.currentTime().seconds, 1.59)
            let requests = await api.requests()
            let plan = try XCTUnwrap(requests.first { $0.path.hasPrefix("/Items/video/PlaybackInfo") })
            let body = try XCTUnwrap(JSONSerialization.jsonObject(with: plan.body) as? [String: Any])
            XCTAssertEqual(body["StartTimeTicks"] as? Int, 0)
            XCTAssertTrue(requests.contains { $0.path.hasPrefix("/MediaSegments/video?") })
        } catch {
            try await playback.stop().value
            throw error
        }
        try await playback.stop().value
    }

    func testMarkedSegmentsRespectPausedSeeksAndExactEndpoints() async throws {
        let store = LibraryStore()
        store.session = session
        let video = MediaItem(Id: "video", Type: "Movie", RunTimeTicks: 30_000_000)
        await store.play(video)
        let playback = try XCTUnwrap(store.playback, store.error ?? "No player")
        defer { playback.stop() }
        playback.videoPresentationDidAppear()
        for _ in 0..<200 {
            if !playback.skipSegments.isEmpty, playback.player.rate > 0 { break }
            if let failure = playback.failure { throw BluefinError.message(failure) }
            try await Task.sleep(nanoseconds: 10_000_000)
        }
        playback.pause()
        XCTAssertEqual(playback.skipSegments.compactMap(\.kind), [.intro, .recap, .commercial, .outro])
        let intro = try XCTUnwrap(playback.skipSegments.first)
        for (marker, next) in zip(playback.skipSegments, playback.skipSegments.dropFirst()) {
            playback.jumpToEnd(of: marker)
            for _ in 0..<100 {
                if playback.activeSkipSegment == next { break }
                try await Task.sleep(nanoseconds: 10_000_000)
            }
            XCTAssertEqual(playback.activeSkipSegment, next)
            XCTAssertEqual(playback.player.currentTime().seconds, Double(marker.end) / 10_000_000, accuracy: 0.04)
            XCTAssertEqual(playback.player.rate, 0)
        }
        let credits = try XCTUnwrap(playback.activeSkipSegment)
        playback.skip(intro)
        XCTAssertEqual(playback.activeSkipSegment, credits, "An expired skip button cannot seek a different segment")
        playback.skip(credits)
        for _ in 0..<100 {
            if playback.player.currentTime().seconds >= 2.49 { break }
            try await Task.sleep(nanoseconds: 10_000_000)
        }
        XCTAssertNil(playback.activeSkipSegment)
        XCTAssertEqual(playback.player.currentTime().seconds, 2.5, accuracy: 0.04)
        for time in [0.1, 2.2, 0.25] {
            playback.seek(seconds: time)
            XCTAssertEqual(playback.seekTarget, time)
            XCTAssertNil(playback.activeSkipSegment)
        }
        for _ in 0..<100 where playback.seekTarget != nil { try await Task.sleep(nanoseconds: 10_000_000) }
        XCTAssertNil(playback.seekTarget)
        XCTAssertEqual(playback.player.currentTime().seconds, 0.25, accuracy: 0.04)
        XCTAssertEqual(playback.player.rate, 0)
    }

    func testLocalChaptersRequireRecognizedNamesAndRealBoundaries() {
        var item = MediaItem(Id: "local", Type: "Movie", RunTimeTicks: 50_000_000, Chapters: [
            .init(Name: "Movie", StartPositionTicks: 20_000_000),
            .init(Name: "Opening titles", StartPositionTicks: 8_000_000),
            .init(Name: "End credits", StartPositionTicks: 45_000_000),
            .init(Name: "Recap", StartPositionTicks: 0)
        ])
        let markers = MediaSkipSegment.chapterMarkers(for: item)
        XCTAssertEqual(markers.compactMap(\.kind), [.recap, .intro, .outro])
        XCTAssertEqual(markers.map(\.end), [8_000_000, 20_000_000, 50_000_000])
        item.Chapters = [.init(Name: "Opening titles", StartPositionTicks: 0)]
        XCTAssertTrue(MediaSkipSegment.chapterMarkers(for: item).isEmpty)
        item.Chapters = [.init(Name: "Credits scene", StartPositionTicks: 0)]
        XCTAssertTrue(MediaSkipSegment.chapterMarkers(for: item).isEmpty)
    }

    func testCommittedHomeShelvesAppearIndependently() async throws {
        let server = try NativePlaybackHTTP(files: files)
        let item = ["Id": "video", "Name": "Original fixture", "Type": "Movie"]
        let payload = try JSONSerialization.data(withJSONObject: ["Items": [item]])
        let queue = server.queue
        server.intercept = { request, respond in
            let path = request.path.components(separatedBy: "?")[0]
            let delay: Double
            switch path {
            case "/Users/native-user/Items/Resume": delay = 0.06
            case "/Users/native-user/Items/Latest": delay = 0.16
            case "/Shows/NextUp": delay = 0.34
            case "/Users/native-user/Views": delay = 0.42
            default: return false
            }
            queue.asyncAfter(deadline: .now() + delay) { respond(.init(bytes: payload)) }
            return true
        }
        try await server.start()
        var testSession = try XCTUnwrap(session)
        testSession.server = server.origin
        for _ in 0..<3 {
            let legacyStart = ProcessInfo.processInfo.systemUptime
            async let legacyCollections: ItemPage = RustBridge.call("libraries", session: testSession)
            async let legacyHome: HomePage = RustBridge.call("home", session: testSession)
            let (collections, home) = try await (legacyCollections, legacyHome)
            let legacy = ProcessInfo.processInfo.systemUptime - legacyStart
            XCTAssertEqual(home.resume.first?.Id, "video")
            XCTAssertEqual(collections.Items.first?.Id, "video")

            let store = LibraryStore()
            store.session = testSession
            let revisedStart = ProcessInfo.processInfo.systemUptime
            var ready: Double?
            let observer = store.$home.sink { value in
                if !value.resume.isEmpty, ready == nil { ready = ProcessInfo.processInfo.systemUptime - revisedStart }
            }
            await store.refresh()
            observer.cancel()
            XCTAssertNil(store.libraryProblem)
            for shelf in [store.home.resume, store.home.latest, store.home.nextUp, store.libraries] {
                XCTAssertEqual(shelf.first?.Id, "video")
            }
            let first = try XCTUnwrap(ready)
            XCTAssertLessThan(first, legacy)
            print("SHELF_TIMING baseline_ms=\(Int(legacy * 1_000)) first_ms=\(Int(first * 1_000)) complete_ms=\(Int((ProcessInfo.processInfo.systemUptime - revisedStart) * 1_000))")
        }
        await server.stop()
    }

    func testAccountOptionsDistinguishDisabledFromUnavailable() async throws {
        let server = try NativePlaybackHTTP(files: files)
        let prefixes = ["enabled", "blocked", "legacy", "off"]
        server.publicPaths = Set(prefixes.flatMap {
            ["/\($0)/Bluefin/Accounts/Options", "/\($0)/QuickConnect/Enabled"]
        })
        server.intercept = { request, respond in
            switch request.path {
            case "/enabled/Bluefin/Accounts/Options":
                respond(.init(bytes: Data(#"{"allowSignups":true,"passkeys":true,"quickConnect":true}"#.utf8)))
            case "/off/Bluefin/Accounts/Options":
                respond(.init(bytes: Data(#"{"allowSignups":false,"passkeys":true,"quickConnect":false}"#.utf8)))
            case "/blocked/Bluefin/Accounts/Options":
                respond(.init(bytes: Data(), status: "401 Unauthorized"))
            case "/legacy/Bluefin/Accounts/Options":
                respond(.init(bytes: Data(), status: "404 Not Found"))
            case "/legacy/QuickConnect/Enabled", "/blocked/QuickConnect/Enabled":
                respond(.init(bytes: Data("true".utf8)))
            default:
                return false
            }
            return true
        }
        try await server.start()
        var results: [AccountOptionsDiscovery] = []
        for prefix in prefixes {
            let http = AccountHTTP(server: server.origin + "/" + prefix, device: "native-fixture", allowHttp: true)
            results.append(await http.discoverOptions())
        }
        XCTAssertEqual(results.map(\.discoveryFailed), [false, true, false, false])
        XCTAssertEqual(results.map(\.choices.allowSignups), [true, false, false, false])
        XCTAssertEqual(results.map(\.choices.passkeys), [true, false, false, true])
        XCTAssertEqual(results.map(\.choices.quickConnect), [true, true, true, false])
        await server.stop()
    }

    func testInheritedArtworkLoadsOnceForConcurrentConsumers() async throws {
        let server = try NativePlaybackHTTP(files: files)
        let png = try XCTUnwrap(UIGraphicsImageRenderer(size: CGSize(width: 160, height: 90)).image {
            UIColor.blue.setFill()
            $0.fill(CGRect(x: 0, y: 0, width: 160, height: 90))
        }.pngData())
        let queue = server.queue
        server.intercept = { request, respond in
            guard request.path.hasPrefix("/Items/series/Images/Backdrop/0?") else { return false }
            queue.asyncAfter(deadline: .now() + 0.08) { respond(.init(bytes: png, type: "image/png")) }
            return true
        }
        try await server.start()
        var fixtureSession = try XCTUnwrap(session)
        fixtureSession.server = server.origin
        let item = MediaItem(Id: "episode", Type: "Episode", ParentBackdropItemId: "series",
                             ParentBackdropImageTags: ["native-v1"])
        async let hero = Artwork.nativeImage(for: item, session: fixtureSession, backdrop: true)
        async let detail = Artwork.nativeImage(for: item, session: fixtureSession, backdrop: true)
        let (heroImage, detailImage) = await (hero, detail)
        XCTAssertNotNil(heroImage)
        XCTAssertNotNil(detailImage)
        let again = await Artwork.nativeImage(for: item, session: fixtureSession, backdrop: true)
        XCTAssertNotNil(again)
        let bytes = await Artwork.rendererData(for: item, session: fixtureSession, backdrop: true,
                                                thumbnailWidth: 1600, titleLogo: false)
        let jpeg = try XCTUnwrap(bytes)
        XCTAssertTrue(jpeg.starts(with: [0xff, 0xd8]))
        XCTAssertEqual(UIImage(data: jpeg)?.cgImage?.width, again?.cgImage?.width)
        let requests = await server.requests()
        XCTAssertEqual(requests.count, 1)
        XCTAssertTrue(requests.first?.path.hasPrefix("/Items/series/Images/Backdrop/0?") == true)
        await server.stop()
    }

    func testArtworkRecoversFromTemporaryFailureWithoutSecondCaller() async throws {
        for status in ["408 Request Timeout", "502 Bad Gateway", "503 Unavailable", "504 Gateway Timeout"] {
            let png = try XCTUnwrap(UIGraphicsImageRenderer(size: CGSize(width: 160, height: 90)).image {
                UIColor.blue.setFill()
                $0.fill(CGRect(x: 0, y: 0, width: 160, height: 90))
            }.pngData())
            Artwork.clearCache()
            defer { Artwork.clearCache() }
            let server = try NativePlaybackHTTP(files: files)
            // The interceptor is called only on the fixture's serial queue.
            var attempts = 0
            server.intercept = { request, respond in
                guard request.path.hasPrefix("/Items/retry-album/Images/Primary?") else { return false }
                attempts += 1
                if attempts == 1 { respond(.init(bytes: Data(), status: status)) }
                else { respond(.init(bytes: png, type: "image/png")) }
                return true
            }
            var fixtureSession = try XCTUnwrap(session)
            try await server.start()
            fixtureSession.server = server.origin
            let item = MediaItem(Id: "retry-song", Type: "Audio", AlbumId: "retry-album", AlbumPrimaryImageTag: "retry-v1")
            let image = await Artwork.nativeImage(for: item, session: fixtureSession)
            XCTAssertNotNil(image, "One production call must recover while the card stays visible")
            let requests = await server.requests()
            XCTAssertEqual(requests.count, 2)
            XCTAssertTrue(requests.allSatisfy { $0.path.hasPrefix("/Items/retry-album/Images/Primary?") })
            let cached = await Artwork.nativeImage(for: item, session: fixtureSession)
            XCTAssertNotNil(cached)
            let afterCache = await server.requests()
            XCTAssertEqual(afterCache.count, 2)
            await server.stop()
        }
    }

    func testArtworkFailureRetryIsBounded() async throws {
        Artwork.clearCache()
        defer { Artwork.clearCache() }
        let server = try NativePlaybackHTTP(files: files)
        server.intercept = { request, respond in
            guard request.path.hasPrefix("/Items/unavailable/Images/Primary?") else { return false }
            respond(.init(bytes: Data(), status: "503 Unavailable"))
            return true
        }
        var fixtureSession = try XCTUnwrap(session)
        try await server.start()
        fixtureSession.server = server.origin
        let image = await Artwork.nativeImage(for: MediaItem(Id: "unavailable", Type: "Audio", ImageTags: ["Primary": "v1"]), session: fixtureSession)
        XCTAssertNil(image)
        let requests = await server.requests()
        XCTAssertEqual(requests.count, 2, "A confirmed service failure gets at most one retry")
        await server.stop()
    }

    func testCancelledArtworkWaitDoesNotRetry() async throws {
        Artwork.clearCache()
        defer { Artwork.clearCache() }
        let server = try NativePlaybackHTTP(files: files)
        let failed = expectation(description: "Initial image failure")
        server.intercept = { request, respond in
            guard request.path.hasPrefix("/Items/cancelled-art/Images/Primary?") else { return false }
            respond(.init(bytes: Data(), status: "503 Unavailable"))
            failed.fulfill()
            return true
        }
        var fixtureSession = try XCTUnwrap(session)
        try await server.start()
        fixtureSession.server = server.origin
        let requestSession = fixtureSession
        let pending = Task { await Artwork.nativeImage(for: MediaItem(Id: "cancelled-art", Type: "Audio", ImageTags: ["Primary": "v1"]), session: requestSession) }
        await fulfillment(of: [failed], timeout: 5)
        pending.cancel()
        let image = await pending.value
        XCTAssertNil(image)
        let requests = await server.requests()
        XCTAssertEqual(requests.count, 1)
        await server.stop()
    }

    func testClearedAccountArtworkWaitDoesNotRetry() async throws {
        Artwork.clearCache()
        defer { Artwork.clearCache() }
        let server = try NativePlaybackHTTP(files: files)
        let failed = expectation(description: "Initial image failure")
        server.intercept = { request, respond in
            guard request.path.hasPrefix("/Items/retired-art/Images/Primary?") else { return false }
            respond(.init(bytes: Data(), status: "503 Unavailable"))
            failed.fulfill()
            return true
        }
        var fixtureSession = try XCTUnwrap(session)
        try await server.start()
        fixtureSession.server = server.origin
        let requestSession = fixtureSession
        let pending = Task { await Artwork.nativeImage(for: MediaItem(Id: "retired-art", Type: "Audio", ImageTags: ["Primary": "v1"]), session: requestSession) }
        await fulfillment(of: [failed], timeout: 5)
        Artwork.clearCache()
        let image = await pending.value
        XCTAssertNil(image)
        let requests = await server.requests()
        XCTAssertEqual(requests.count, 1)
        await server.stop()
    }

    func testArtworkTerminalResponsesDoNotRetry() async throws {
        // Include untagged missing art, denial, invalid MIME, decode failure and oversize.
        let cases: [(String, String, Data)] = [
            ("401 Unauthorized", "image/png", Data()),
            ("403 Forbidden", "image/png", Data()),
            ("404 Not Found", "image/png", Data()),
            ("410 Gone", "image/png", Data()),
            ("429 Too Many Requests", "image/png", Data()),
            ("500 Internal Server Error", "image/png", Data()),
            ("501 Not Implemented", "image/png", Data()),
            ("200 OK", "text/html", Data("not an image".utf8)),
            ("200 OK", "image/png", Data("invalid PNG".utf8)),
            ("200 OK", "image/png", Data(repeating: 0, count: 8 * 1024 * 1024 + 1))
        ]
        for (index, entry) in cases.enumerated() {
            Artwork.clearCache()
            let server = try NativePlaybackHTTP(files: files)
            server.intercept = { _, respond in
                respond(.init(bytes: entry.2, status: entry.0, type: entry.1)); return true
            }
            try await server.start()
            var fixtureSession = try XCTUnwrap(session)
            fixtureSession.server = server.origin
            let image = await Artwork.nativeImage(for: MediaItem(Id: "terminal-\(index)", Type: "Audio"), session: fixtureSession)
            XCTAssertNil(image, entry.0)
            let requests = await server.requests()
            XCTAssertEqual(requests.count, 1, entry.0)
            await server.stop()
        }
        Artwork.clearCache()
    }

    func testMusicArtworkWithoutVersionTagsUsesKnownAlbumIdentity() {
        let song = MediaItem(Id: "untagged-song", Type: "Audio", AlbumId: "untagged-album")
        XCTAssertEqual(ArtworkPlan.sources(for: song, backdrop: false),
                       [ArtworkSource(id: "untagged-album", kind: "Primary", tag: nil)])
        let album = MediaItem(Id: "untagged-album", Type: "MusicAlbum",
                              ParentPrimaryImageItemId: "artist", ParentPrimaryImageTag: "artist-v1")
        XCTAssertEqual(ArtworkPlan.sources(for: album, backdrop: false).first,
                       ArtworkSource(id: "untagged-album", kind: "Primary", tag: nil))
        let invalid = MediaItem(Id: "safe-song", Type: "Audio", AlbumId: "../private")
        XCTAssertEqual(ArtworkPlan.sources(for: invalid, backdrop: false),
                       [ArtworkSource(id: "safe-song", kind: "Primary", tag: nil)])
    }

    func testMeshArtworkEnvelopeAcceptsMissingWithoutImageBytes() throws {
        let decoder = JSONDecoder()
        for status in [404, 410] {
            let response = try decoder.decode(MeshArtworkBytes.self, from: Data("{\"status\":\(status)}".utf8))
            XCTAssertEqual(response.status, status)
            XCTAssertNil(response.bytesBase64)
            XCTAssertNil(response.mime)
        }
        let success = try decoder.decode(MeshArtworkBytes.self, from: Data(#"{"bytesBase64":"aW1hZ2U=","mime":"image/png"}"#.utf8))
        XCTAssertNil(success.status)
        XCTAssertEqual(success.bytesBase64, "aW1hZ2U=")
        XCTAssertEqual(success.mime, "image/png")
    }

    func testArtworkWithoutAlbumTagLoadsAlbumInOneRequest() async throws {
        Artwork.clearCache()
        defer { Artwork.clearCache() }
        let png = try XCTUnwrap(UIGraphicsImageRenderer(size: CGSize(width: 16, height: 16)).image {
            UIColor.blue.setFill(); $0.fill(CGRect(x: 0, y: 0, width: 16, height: 16))
        }.pngData())
        let server = try NativePlaybackHTTP(files: files)
        server.intercept = { request, respond in
            if request.path.hasPrefix("/Items/known-album/Images/Primary?") {
                respond(.init(bytes: png, type: "image/png"))
            } else { respond(.init(bytes: Data(), status: "404 Not Found")) }
            return true
        }
        try await server.start()
        var account = try XCTUnwrap(session)
        account.server = server.origin
        let image = await Artwork.nativeImage(for: MediaItem(Id: "song-no-art", Type: "Audio", AlbumId: "known-album"), session: account)
        XCTAssertNotNil(image)
        let requests = await server.requests()
        XCTAssertEqual(requests.count, 1)
        XCTAssertTrue(requests.first?.path.hasPrefix("/Items/known-album/Images/Primary?") == true)
        XCTAssertTrue(requests.first?.path.contains("maxWidth=500") == true)
        XCTAssertTrue(requests.first?.path.contains("maxHeight=500") == true)
        await server.stop()
    }

    func testArtworkMissingUsesDistinctFallbackButDenialStops() async throws {
        let png = try XCTUnwrap(UIGraphicsImageRenderer(size: CGSize(width: 16, height: 16)).image {
            UIColor.blue.setFill(); $0.fill(CGRect(x: 0, y: 0, width: 16, height: 16))
        }.pngData())
        for status in ["404 Not Found", "403 Forbidden"] {
            Artwork.clearCache()
            let server = try NativePlaybackHTTP(files: files)
            server.intercept = { request, respond in
                if request.path.hasPrefix("/Items/song/Images/") {
                    respond(.init(bytes: Data(), status: status))
                } else { respond(.init(bytes: png, type: "image/png")) }
                return true
            }
            try await server.start()
            var fixtureSession = try XCTUnwrap(session)
            fixtureSession.server = server.origin
            let item = MediaItem(Id: "song", Type: "Audio", ImageTags: ["Primary": "v1"],
                                 AlbumId: "album", AlbumPrimaryImageTag: "album-v1")
            let image = await Artwork.nativeImage(for: item, session: fixtureSession)
            let requests = await server.requests()
            if status.hasPrefix("404") {
                XCTAssertNotNil(image)
                XCTAssertEqual(requests.count, 2)
                XCTAssertTrue(requests.last?.path.hasPrefix("/Items/album/Images/") == true)
            } else {
                XCTAssertNil(image)
                XCTAssertEqual(requests.count, 1)
            }
            await server.stop()
        }
        Artwork.clearCache()
    }

    func testArtworkRetryAfterSkipsRetry() async throws {
        for value in ["120", "Wed, 09 Dec 2026 00:00:00 GMT", "invalid", "0"] {
            Artwork.clearCache()
            let server = try NativePlaybackHTTP(files: files)
            server.intercept = { _, respond in
                respond(.init(bytes: Data(), status: "503 Unavailable", extra: "Retry-After: \(value)\r\n")); return true
            }
            try await server.start()
            var fixtureSession = try XCTUnwrap(session)
            fixtureSession.server = server.origin
            let image = await Artwork.nativeImage(for: MediaItem(Id: "backoff", Type: "Audio"), session: fixtureSession)
            XCTAssertNil(image)
            let requests = await server.requests()
            XCTAssertEqual(requests.count, 1, value)
            await server.stop()
        }
        Artwork.clearCache()
    }

    func testArtworkPrefetchDoesNotRetry() async throws {
        Artwork.clearCache()
        defer { Artwork.clearCache() }
        let server = try NativePlaybackHTTP(files: files)
        server.intercept = { _, respond in
            respond(.init(bytes: Data(), status: "503 Unavailable")); return true
        }
        try await server.start()
        var fixtureSession = try XCTUnwrap(session)
        fixtureSession.server = server.origin
        await Artwork.prefetch(items: [MediaItem(Id: "prefetch", Type: "Audio")], session: fixtureSession)
        let requests = await server.requests()
        XCTAssertEqual(requests.count, 1)
        await server.stop()
    }

    func testArtworkConcurrentConsumersShareRetryAndSurviveOneCancellation() async throws {
        for cancelFirst in [false, true] {
            Artwork.clearCache()
            defer { Artwork.clearCache() }
            let png = try XCTUnwrap(UIGraphicsImageRenderer(size: CGSize(width: 16, height: 16)).image {
                UIColor.blue.setFill(); $0.fill(CGRect(x: 0, y: 0, width: 16, height: 16))
            }.pngData())
            let server = try NativePlaybackHTTP(files: files)
            let failed = expectation(description: "Shared initial failure")
            let queue = server.queue
            var attempts = 0
            server.intercept = { _, respond in
                attempts += 1
                if attempts == 1 {
                    // Both callers have time to attach before failure.
                    queue.asyncAfter(deadline: .now() + 0.1) {
                        respond(.init(bytes: Data(), status: "503 Unavailable")); failed.fulfill()
                    }
                } else { respond(.init(bytes: png, type: "image/png")) }
                return true
            }
            try await server.start()
            var fixtureSession = try XCTUnwrap(session)
            fixtureSession.server = server.origin
            let requestSession = fixtureSession
            let item = MediaItem(Id: "shared-retry", Type: "Audio", ImageTags: ["Primary": "v1"])
            let first = Task { await Artwork.nativeImage(for: item, session: requestSession) }
            let second = Task { await Artwork.nativeImage(for: item, session: requestSession) }
            await fulfillment(of: [failed], timeout: 5)
            if cancelFirst { first.cancel() }
            let cancelled = await first.value
            let retained = await second.value
            if cancelFirst { XCTAssertNil(cancelled) } else { XCTAssertNotNil(cancelled) }
            XCTAssertNotNil(retained)
            let requests = await server.requests()
            XCTAssertEqual(requests.count, 2)
            await server.stop()
        }
    }

    func testRustCapabilityVideoDecodesAndReleasesAcrossProxyCapacity() async throws {
        // More sequential sessions than the two-proxy bound proves slots can be reused after stop.
        for _ in 0..<3 {
            let plan: PlaybackPlan = try await RustBridge.call("playback", session: session,
                fields: ["itemId": "video", "mediaType": "Video"])
            plans.append(plan)
            let url = try XCTUnwrap(URL(string: plan.url))
            XCTAssertEqual(url.host, "127.0.0.1")
            XCTAssertNotEqual(url.port, URL(string: session.server)?.port)
            XCTAssertFalse(plan.url.contains(session.token))
            XCTAssertNotNil(plan.proxyId)
            try await checkRangeAndHead(url)
            try await report("started", plan: plan, item: "video", ticks: 0)
            try await play(url, video: true)
            try await report("progress", plan: plan, item: "video", ticks: 4_000_000)
            try await report("stopped", plan: plan, item: "video", ticks: 4_000_000)
            try await RustBridge.cleanupPlaybackPlan(plan, session: session)
            plans.removeLast()
            // Await the actual network error; a timeout does not count as a stopped listener.
            let configuration = URLSessionConfiguration.ephemeral
            configuration.timeoutIntervalForRequest = 2
            let client = URLSession(configuration: configuration)
            defer { client.invalidateAndCancel() }
            do { _ = try await client.data(from: url); XCTFail("Released capability still serves bytes") }
            catch let error as URLError { XCTAssertNotEqual(error.code, .timedOut, "Stop must close the listener") }
        }
        let requests = await api.requests()
        XCTAssertTrue(requests.contains { $0.path.hasPrefix("/Videos/video/stream.mp4") })
        let stopped = try XCTUnwrap(requests.last { $0.path == "/Sessions/Playing/Stopped" })
        let body = try XCTUnwrap(JSONSerialization.jsonObject(with: stopped.body) as? [String: Any])
        XCTAssertEqual(body["ItemId"] as? String, "video")
        XCTAssertEqual(body["PlaySessionId"] as? String, "native-session-video")
        XCTAssertEqual((body["PositionTicks"] as? NSNumber)?.int64Value, 4_000_000)
    }

    func testLosslessDirectAudioAndOfflineDownloadLocalPlaybackRemoval() async throws {
        // Validate the fixture through Apple's decoder, not a guessed container signature.
        let original = try AVAudioFile(forReading: files.audio)
        XCTAssertEqual(original.fileFormat.streamDescription.pointee.mFormatID, kAudioFormatAppleLossless)
        XCTAssertGreaterThan(original.length, 44_100)
        try await play(files.audio, video: false)
        let plan: PlaybackPlan = try await RustBridge.call("playback", session: session,
            fields: ["itemId": "audio", "mediaType": "Audio"])
        plans.append(plan)
        XCTAssertEqual(plan.playMethod, "DirectPlay")
        XCTAssertEqual(plan.source?.Container, "m4a")
        let (proxyBytes, _) = try await URLSession.shared.data(from: XCTUnwrap(URL(string: plan.url)))
        XCTAssertEqual(proxyBytes, try Data(contentsOf: files.audio), "Capability proxy changed encoded audio bytes")
        do { try await play(try XCTUnwrap(URL(string: plan.url)), video: false) }
        catch {
            let requests = await api.requests()
            let ranges = requests.map { $0.method + " " + $0.path + " range=" + ($0.headers["range"] ?? "none") }
            print("Native synthetic request ranges: \(ranges)")
            throw error
        }
        try await report("stopped", plan: plan, item: "audio", ticks: 4_000_000)
        try await RustBridge.cleanupPlaybackPlan(plan, session: session); plans.removeLast()
        cachedItems.insert("audio")
        let _: OfflineRecord = try await RustBridge.call("downloadStart", session: session,
            fields: ["cacheRoot": root.path, "itemId": "audio", "maxBytes": 1_048_576, "quotaBytes": 2_097_152])
        let record = try await completedDownload("audio")
        XCTAssertEqual(record.state, "completed", record.error ?? "No download error supplied")
        let local = try XCTUnwrap(record.localUrl.flatMap(URL.init(string:)))
        XCTAssertTrue(local.isFileURL)
        XCTAssertEqual(local.pathExtension, "m4a", "Offline media must retain its admitted native container")
        XCTAssertTrue(local.resolvingSymlinksInPath().path.hasPrefix(root.path + "/"))
        XCTAssertEqual(try Data(contentsOf: local), try Data(contentsOf: files.audio))
        var other = session!
        other.userId = "another-synthetic-user"
        let isolated: Page = try await RustBridge.call("downloads", session: other, fields: ["cacheRoot": root.path])
        XCTAssertTrue(isolated.Items.isEmpty, "Another account can see the completed download")
        // Stop the fixture server before local playback; this must work without network service.
        await api.stop()
        try await play(local, video: false)
        try await RustBridge.notify("downloadRemove", session: session, fields: ["cacheRoot": root.path, "itemId": "audio"])
        XCTAssertFalse(FileManager.default.fileExists(atPath: local.path))
        let page: Page = try await RustBridge.call("downloads", session: session, fields: ["cacheRoot": root.path])
        XCTAssertFalse(page.Items.contains { $0.itemId == "audio" && $0.state == "completed" })
    }

    func testOfflineCancellationAndSymlinkRootRefusal() async throws {
        let began = expectation(description: "Download response body opened")
        api.onHeldDownload = { began.fulfill() }
        cachedItems.insert("cancel")
        let _: OfflineRecord = try await RustBridge.call("downloadStart", session: session,
            fields: ["cacheRoot": root.path, "itemId": "cancel", "maxBytes": 1_048_576, "quotaBytes": 2_097_152])
        await fulfillment(of: [began], timeout: 8)
        let begin = Date()
        // Core cancellation joins its worker. A stalled read has a documented 30-second ceiling.
        try await RustBridge.notify("downloadCancel", session: session, fields: ["cacheRoot": root.path, "itemId": "cancel"])
        XCTAssertLessThan(Date().timeIntervalSince(begin), 35)
        let page: Page = try await RustBridge.call("downloads", session: session, fields: ["cacheRoot": root.path])
        let record = try XCTUnwrap(page.Items.first { $0.itemId == "cancel" })
        XCTAssertEqual(record.state, "cancelled", record.error ?? "")
        XCTAssertNil(record.localUrl)
        let paths = try FileManager.default.subpathsOfDirectory(atPath: root.path)
        XCTAssertFalse(paths.contains { $0.hasSuffix("download.part") })
        let alias = root.appendingPathComponent("root-alias")
        try FileManager.default.createSymbolicLink(at: alias, withDestinationURL: root)
        do {
            let _: Page = try await RustBridge.call("downloads", session: session, fields: ["cacheRoot": alias.path])
            XCTFail("Unresolved symlink root was admitted")
        } catch { XCTAssertFalse(error.localizedDescription.isEmpty) }
    }

    private func checkRangeAndHead(_ url: URL) async throws {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = 5
        let client = URLSession(configuration: configuration)
        defer { client.invalidateAndCancel() }
        var head = URLRequest(url: url); head.httpMethod = "HEAD"
        let (empty, metadata) = try await client.data(for: head)
        XCTAssertTrue(empty.isEmpty)
        XCTAssertEqual((metadata as? HTTPURLResponse)?.statusCode, 200)
        var range = URLRequest(url: url); range.setValue("bytes=0-15", forHTTPHeaderField: "Range")
        let (prefix, response) = try await client.data(for: range)
        XCTAssertEqual((response as? HTTPURLResponse)?.statusCode, 206)
        XCTAssertEqual(prefix, try Data(contentsOf: files.video).prefix(16))
        XCTAssertEqual((response as? HTTPURLResponse)?.value(forHTTPHeaderField: "Content-Range"),
                       "bytes 0-15/\(try Data(contentsOf: files.video).count)")
    }

    private func report(_ operation: String, plan: PlaybackPlan, item: String, ticks: Int64) async throws {
        try await RustBridge.notify(operation, session: session, fields: ["itemId": item,
            "mediaSourceId": plan.mediaSourceId, "playSessionId": plan.playSessionId,
            "playMethod": plan.playMethod ?? "DirectPlay", "positionTicks": ticks])
    }

    private func completedDownload(_ id: String) async throws -> OfflineRecord {
        // Bounded observation of asynchronous disk work. No fixed sleep assumes completion.
        let timer = DispatchSource.makeTimerSource(queue: .global())
        let ticks = AsyncStream<Void>(bufferingPolicy: .bufferingNewest(1)) { continuation in
            timer.setEventHandler { continuation.yield(()) }
            timer.schedule(deadline: .now(), repeating: .milliseconds(50)); timer.resume()
        }
        defer { timer.cancel() }
        let deadline = Date().addingTimeInterval(12)
        for await _ in ticks {
            let page: Page = try await RustBridge.call("downloads", session: session, fields: ["cacheRoot": root.path])
            if let record = page.Items.first(where: { $0.itemId == id }), record.state != "downloading" {
                guard record.state == "completed" else {
                    throw NativePlaybackFixtures.Failure.invalid("Download \(record.state): \(record.error ?? "no reason")")
                }
                return record
            }
            if Date() >= deadline { throw NativePlaybackFixtures.Failure.invalid("Download did not complete before deadline") }
        }
        throw NativePlaybackFixtures.Failure.invalid("Download observation ended")
    }

    private func play(_ url: URL, video: Bool) async throws {
        #if os(iOS) || os(tvOS)
        try AVAudioSession.sharedInstance().setCategory(.playback, mode: video ? .moviePlayback : .default)
        try AVAudioSession.sharedInstance().setActive(true)
        defer {
            do { try AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation) }
            catch { XCTFail("Audio session deactivation failed: \(error)") }
        }
        #endif
        let item = AVPlayerItem(url: url)
        let player = AVPlayer(playerItem: item)
        let output = AVPlayerItemVideoOutput(pixelBufferAttributes: [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
        if video { item.add(output) }
        let ready = expectation(description: "AVPlayerItem ready or failed: \(url.lastPathComponent)")
        var observedStatus = false; var observedTime = false; var observedFrame = false
        let observation = item.observe(\.status, options: [.initial, .new]) { item, _ in
            if item.status != .unknown && !observedStatus { observedStatus = true; ready.fulfill() }
        }
        defer {
            player.pause(); observation.invalidate()
            player.replaceCurrentItem(with: nil)
            XCTAssertNil(player.currentItem)
        }
        await fulfillment(of: [ready], timeout: 10)
        if let error = item.error {
            let events = item.errorLog()?.events.map { String($0.errorStatusCode) + ":" + ($0.errorComment ?? "") } ?? []
            print("Native media failure suffix=\(url.pathExtension), file=\(url.isFileURL), events=\(events)")
            throw error
        }
        guard item.status == .readyToPlay else { throw NativePlaybackFixtures.Failure.invalid("AVPlayer not ready: \(item.status.rawValue)") }
        let advanced = expectation(description: "AVPlayer media clock advanced beyond 350ms")
        let decoded = video ? expectation(description: "AVPlayer decoded a 160x90 frame") : nil
        let time = player.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 30), queue: .main) { time in
            if time.seconds >= 0.35 && !observedTime { observedTime = true; advanced.fulfill() }
            if video && !observedFrame, let frame = output.copyPixelBuffer(forItemTime: time, itemTimeForDisplay: nil) {
                XCTAssertEqual(CVPixelBufferGetWidth(frame), 160); XCTAssertEqual(CVPixelBufferGetHeight(frame), 90)
                observedFrame = true; decoded?.fulfill()
            }
        }
        defer { player.removeTimeObserver(time) }
        player.play()
        await fulfillment(of: [advanced] + (decoded.map { [$0] } ?? []), timeout: 10)
        if let error = item.error { throw error }
        XCTAssertGreaterThan(player.currentTime().seconds, 0.35)
    }
    private func availableBytes() -> Int64 {
        let values = try? FileManager.default.attributesOfFileSystem(forPath: NSTemporaryDirectory())
        return (values?[.systemFreeSize] as? NSNumber)?.int64Value ?? -1
    }
}


// Only room transport is controlled here. NativeRoomStoreHost, LibraryStore,
// the Rust playback planner and AVQueuePlayer are the production implementations.
@MainActor private final class NativeListeningFixture {
    let group = UUID()
    let item: UUID
    private var current: NativeRoomTimeline?
    init(item: UUID) { self.item = item }
    func rooms(_ store: LibraryStore) -> NativeRoomSession {
        let entry = NativeRoomItem(itemID: item, playlistItemID: UUID())
        let timeline = NativeRoomTimeline(groupID: group, state: .waiting, item: entry,
            positionTicks: 0, anchorTime: "2026-11-28T12:00:00Z",
            queue: NativeRoomQueue(version: 1, revision: UUID(), playbackID: UUID(),
                playlist: [entry], playingItemIndex: 0, repeatMode: .off, shuffleMode: .sorted))
        let api = NativeRoomAPI(list: { _ in [] }, enter: { [self] _, _ in
            current = timeline; return timeline
        }, current: { [self] _ in current },
        clock: { _ in NativeRoomClock(received: "2026-11-28T12:00:00Z", sent: "2026-11-28T12:00:00Z") },
        control: { [self] _, request in if case .leave = request { current = nil } },
        project: { NativeRoomTarget(positionTicks: $0.positionTicks, serverNowMs: 1_796_256_000_000,
                                     paused: true, seek: $0.playerTicks != $0.positionTicks) })
        let rooms = NativeRoomSession(api: api, gate: NativeSharingGate(), automaticPolling: false)
        rooms.connect(to: store)
        return rooms
    }
}

final class NativeResumeOverlayTests: XCTestCase {
    func testStaleSelectionAndInFlightReadsCannotUndoStopOrManualRewind() {
        let id = UUID()
        var item = MediaItem(Id: id.uuidString, Type: "Episode")
        item.UserData = UserData(PlaybackPositionTicks: 110_000_000, IsFavorite: true)
        var progress = NativeResumeOverlay()
        let requested = progress.revision
        progress.observe(item, ticks: 270_000_000, event: 0)
        progress.reconcile([item], issuedAt: requested, keeping: nil)
        XCTAssertEqual(progress.applying(to: item).resumeTicks, 270_000_000)
        XCTAssertEqual(progress.applying(to: item).UserData?.IsFavorite, true)
        let alias = MediaItem(Id: MediaItem.identityKey(id.uuidString), Type: "Episode")
        progress.observe(alias, ticks: 90_000_000, event: 0)
        XCTAssertEqual(progress.applying(to: item).resumeTicks, 90_000_000)
        progress.reconcile([item], issuedAt: progress.revision, keeping: item.Id)
        XCTAssertEqual(progress.applying(to: alias).resumeTicks, 90_000_000)
        progress.observe(item, ticks: 300_000_000, event: 1)
        XCTAssertEqual(progress.applying(to: item).resumeTicks, 0)
        XCTAssertEqual(progress.applying(to: item).UserData?.Played, true)
    }

    func testFreshServerPositionAndIncompleteResponses() {
        var item = MediaItem(Id: UUID().uuidString, Type: "Movie")
        var overlay = NativeResumeOverlay()
        overlay.observe(item, ticks: 100_000_000, event: 0)
        let requested = overlay.revision
        item.UserData = UserData(IsFavorite: true)
        overlay.reconcile([item], issuedAt: requested, keeping: nil)
        XCTAssertEqual(overlay.applying(to: item).resumeTicks, 100_000_000)
        item.UserData?.PlaybackPositionTicks = 200_000_000
        overlay.reconcile([item], issuedAt: requested, keeping: nil)
        item.UserData?.PlaybackPositionTicks = 150_000_000
        overlay.reconcile([item], issuedAt: requested, keeping: nil)
        XCTAssertEqual(overlay.applying(to: item).resumeTicks, 200_000_000)
        XCTAssertEqual(NativeResumeOverlay().applying(to: item).resumeTicks, 150_000_000)
    }
}
