#if os(tvOS)
import SwiftUI
import TVServices
import UIKit
import AVFoundation

struct TVTopShelfSync: View {
    @EnvironmentObject private var store: LibraryStore
    @ObservedObject var sports: SportsStore
    @AppStorage(TopShelfSnapshot.preference) private var enabled = true

    @AppStorage(TopShelfSnapshot.previewPreference) private var libraryClips = false
    private struct Request: Equatable {
        let clips: Bool
        let account: UUID
        let enabled: Bool
        let titles: [String]
    }

    var body: some View {
        let requested = enabled && !store.preview && sports.saved?.preferences.sports_only != true
        let candidates = Self.candidates(store.home)
        let request = Request(clips: libraryClips, account: store.accountContext, enabled: requested,
                              titles: candidates.map { candidate in
            let item = candidate.0
            return [candidate.1, item.Id, item.displayTitle, item.ImageTags?["Primary"] ?? "", item.BackdropImageTags?.first ?? ""].joined(separator: "|")
        })
        Color.clear.task(id: request) {
            if !requested {
                TopShelfSnapshot.clear()
            } else if let session = store.session, !candidates.isEmpty {
                await publish(candidates, session: session, account: request.account)
            }
        }
    }

    static func candidates(_ home: HomePage) -> [(MediaItem, String)] {
        var seen = Set<String>()
        var result: [(MediaItem, String)] = []
        let sources = [(home.resume, "Continue watching"), (home.nextUp, "Up next"), (home.latest, "Recently added")]
            + home.recommendations.prefix(5).map { ($0.items, "Recommended") }
        for (list, context) in sources {
            for item in list where ["Movie", "Episode", "Series", "Video"].contains(item.Type ?? "") {
                guard seen.insert(MediaItem.identityKey(item.SeriesId ?? item.Id)).inserted else { continue }
                result.append((item, context))
            }
        }
        return result
    }

    static func widescreen(_ image: UIImage) -> Data? {
        guard image.size.height > 0, image.size.width > 0 else { return nil }
        #if BLUEFIN_SHELF_KEYCHAIN
        let width: CGFloat = 1152
        #else
        let width: CGFloat = 1920
        #endif
        let size = CGSize(width: width, height: width * 9 / 16)
        let wide = image.size.width / image.size.height > 1.22
        let scale = wide ? max(width / image.size.width, size.height / image.size.height)
                         : min(width / image.size.width, size.height / image.size.height)
        let w = image.size.width * scale, h = image.size.height * scale
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        let result = UIGraphicsImageRenderer(size: size, format: format).image { _ in
            if !wide {
                UIColor(red: 0.045, green: 0.09, blue: 0.16, alpha: 1).setFill()
                UIRectFill(CGRect(origin: .zero, size: size))
            }
            image.draw(in: CGRect(x: (width-w)/2, y: (size.height-h)/2, width: w, height: h))
        }
        #if BLUEFIN_SHELF_KEYCHAIN
        for quality in [0.78, 0.59, 0.42] {
            if let jpeg = result.jpegData(compressionQuality: quality), jpeg.count <= 128 * 1024 { return jpeg }
        }
        return nil
        #else
        return result.jpegData(compressionQuality: 0.85)
        #endif
    }

    private enum PreviewError: Error { case unavailable }

    @MainActor private func preview(for item: MediaItem, file: URL, session: AccountSession, account: UUID) async throws {
        let owner = item.SeriesId ?? item.Id
        let detail: TrailersDetail? = try? await store.authenticated("trailersDetail", fields: ["itemId": owner])
        let trailer = detail?.localTrailers.first.flatMap { detail?.local(id: $0.Id, ownerID: owner) }
        let clip = trailer ?? (libraryClips && item.playsVideoOnSelection ? item : nil)
        guard let clip, store.accountContext == account, !store.startingPlayback, store.playback == nil else {
            throw PreviewError.unavailable
        }
        try Task.checkCancellation()
        let fields: [String: Any] = ["itemId": clip.Id, "mediaType": "Video", "startTicks": 0,
            "fullVideoTimeline": true, "videoCapabilities": try VideoDeviceCapabilities.current().jsonDictionary()]
        let plan: PlaybackPlan = try await RustBridge.call("playback", session: session, fields: fields)
        do {
            try Task.checkCancellation()
            guard plan.proxyId != nil, plan.playMethod == "DirectPlay", let url = URL(string: plan.url),
                  url.scheme == "http", url.host == "127.0.0.1", url.port != nil,
                  store.accountContext == account else { throw PreviewError.unavailable }
            try await Self.exportPreview(asset: AVURLAsset(url: url), file: file)
        } catch {
            await Task { try? await RustBridge.cleanupPlaybackPlan(plan, session: session) }.value
            throw error
        }
        try await Task { try await RustBridge.cleanupPlaybackPlan(plan, session: session) }.value
    }

    static func exportPreview(asset: AVURLAsset, file: URL) async throws {
        #if BLUEFIN_SHELF_KEYCHAIN
        let preset = AVAssetExportPreset640x480
        let requested = 4.0
        #else
        let preset = AVAssetExportPreset1280x720
        let requested = 10.0
        #endif
        guard try await !asset.load(.hasProtectedContent), try await asset.load(.isExportable),
              let video = try await asset.loadTracks(withMediaType: .video).first else { throw PreviewError.unavailable }
        let duration = try await asset.load(.duration).seconds
        let size = try await video.load(.naturalSize)
        guard duration.isFinite, duration >= 2, size.width > size.height else { throw PreviewError.unavailable }
        let length = min(requested, duration)
        let start = min(duration * 0.12, 12, duration - length)
        let range = CMTimeRange(start: CMTime(seconds: start, preferredTimescale: 600),
                                duration: CMTime(seconds: length, preferredTimescale: 600))
        let composition = AVMutableComposition()
        guard let track = composition.addMutableTrack(withMediaType: .video, preferredTrackID: kCMPersistentTrackID_Invalid)
        else { throw PreviewError.unavailable }
        try track.insertTimeRange(range, of: video, at: .zero)
        track.preferredTransform = try await video.load(.preferredTransform)
        guard let export = AVAssetExportSession(asset: composition, presetName: preset),
              export.supportedFileTypes.contains(.mp4) else { throw PreviewError.unavailable }
        export.outputURL = file
        export.outputFileType = .mp4
        export.metadata = []
        export.fileLengthLimit = Int64(TopShelfSnapshot.maximumVideoSize)
        try Task.checkCancellation()
        await withTaskCancellationHandler {
            await export.export()
        } onCancel: { export.cancelExport() }
        guard export.status == .completed else { throw PreviewError.unavailable }
    }

    @MainActor private func publish(_ titles: [(MediaItem, String)], session: AccountSession, account: UUID) async {
        guard let directory = TopShelfSnapshot.directory else { return }
        let generation = UUID()
        let folder = directory.appendingPathComponent(generation.uuidString, isDirectory: true)
        var cards: [TopShelfSnapshot.Card] = []
        var seen = Set<String>()
        var published = false
        defer { if !published { try? FileManager.default.removeItem(at: folder) } }

        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            for (title, context) in titles.prefix(18) where seen.insert(title.Id).inserted {
                var artwork = await Artwork.nativeImage(for: title, session: session, backdrop: true, thumbnailWidth: 1920)
                try Task.checkCancellation()
                if artwork == nil && title.ImageTags?["Primary"] != nil {
                    artwork = await Artwork.nativeImage(for: title, session: session, thumbnailWidth: 640)
                }
                guard let image = artwork else { continue }
                try Task.checkCancellation()
                guard account == store.accountContext else { return }
                let jpeg = Self.widescreen(image)
                try Task.checkCancellation()
                guard account == store.accountContext else { return }
                guard let jpeg, jpeg.count <= 2 * 1024 * 1024 else { continue }
                let id = UUID()
                try jpeg.write(to: folder.appendingPathComponent(id.uuidString + ".jpg"), options: .atomic)
                cards.append(.init(id: title.Id, title: String(title.displayTitle.prefix(200)), image: id, context: context, playable: title.playsVideoOnSelection))
                if cards.count == TopShelfSnapshot.maximumCards { break }
            }
            try Task.checkCancellation()
            guard account == store.accountContext, !cards.isEmpty else { return }
            let previous = TopShelfSnapshot.read(now: .distantPast)
            var snapshot = TopShelfSnapshot(generation: generation, expires: .now.addingTimeInterval(7 * 86400), cards: cards, videoPreviews: libraryClips)
            #if BLUEFIN_SHELF_KEYCHAIN
            snapshot.bank = previous?.bank != true
            #endif
            snapshot.libraryIdentity = OfflineLibrary.identity(session)
            if previous?.libraryIdentity == snapshot.libraryIdentity {
                snapshot.previousGeneration = previous?.generation
            }
            try snapshot.publish()
            published = true
            #if DEBUG && BLUEFIN_SHELF_KEYCHAIN
            if ProcessInfo.processInfo.arguments.contains("--bluefin-library-check") {
                let copy = TopShelfSnapshot.read()
                let ready = copy?.generation == generation && copy?.cards.allSatisfy { card in
                    guard let data = copy?.sharedImage(for: card), UIImage(data: data) != nil,
                          let url = copy?.launchURL(for: card) else { return false }
                    return TopShelfSnapshot.itemID(for: url) == card.id
                } == true
                let result = "Bluefin shelf check: shared artwork and actions ready=\(ready), cards=\(cards.count)\n"
                try? FileHandle.standardOutput.write(contentsOf: Data(result.utf8))
            }
            #endif
            TVTopShelfContentProvider.topShelfContentDidChange()
            snapshot.pruneArtwork()
            guard libraryClips else { return }
            // Publish stills immediately. Video preparation is opportunistic, serial,
            // and never delays a library action or replaces a working still on failure.
            for index in cards.indices {
                guard !Task.isCancelled, account == store.accountContext, store.playback == nil, !store.startingPlayback,
                      let match = titles.first(where: { $0.0.Id == cards[index].id }) else { return }
                let file = folder.appendingPathComponent(cards[index].image.uuidString + ".mp4")
                do {
                    try await preview(for: match.0, file: file, session: session, account: account)
                    try Task.checkCancellation()
                    guard account == store.accountContext, TopShelfSnapshot.read()?.generation == generation else { return }
                    try snapshot.attachPreview(file, index: index)
                    try snapshot.publish(previewsOnly: true)
                    TVTopShelfContentProvider.topShelfContentDidChange()
                } catch { try? FileManager.default.removeItem(at: file) }
            }
        } catch {
            #if DEBUG
            if ProcessInfo.processInfo.arguments.contains("--bluefin-library-check") && !Task.isCancelled {
                let result = "Bluefin shelf check: publish failed, code=\((error as NSError).code)\n"
                try? FileHandle.standardOutput.write(contentsOf: Data(result.utf8))
            }
            #endif
        }
    }
}
#endif
