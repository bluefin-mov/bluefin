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
        // Publish one ordered snapshot after the parallel Home requests
        // finish. Keep the previous shelf intact throughout a refresh.
        let candidates = store.loading ? [] : Self.candidates(store.home)
        let request = Request(clips: libraryClips, account: store.accountContext, enabled: requested,
                              titles: candidates.map { candidate in
            let item = candidate.0
            let minute = item.resumeTicks / 600_000_000
            let tags = [item.ImageTags?["Primary"], item.BackdropImageTags?.first, item.ImageTags?["Logo"]]
            let values = [candidate.1, item.Id, item.displayTitle, item.displaySubtitle, String(minute)]
            return (values + tags.compactMap { $0 }).joined(separator: "|")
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
        // Reserve space for next episodes and new releases. A long resume
        // history (especially end credits) should not crowd out the library.
        let groups = [
            (home.resume.filter { $0.progress < 0.95 }, "Continue watching"),
            (home.nextUp, "Up next"),
            (home.latest, "Recently added")
        ]
        var queues = groups.map { entries, context in
            entries.filter { ["Movie", "Episode", "Series", "Video"].contains($0.Type ?? "") }
                .map { ($0, context) }.makeIterator()
        }
        func append(_ item: MediaItem, context: String) -> Bool {
            guard seen.insert(MediaItem.identityKey(item.SeriesId ?? item.Id)).inserted else { return false }
            result.append((item, context))
            return true
        }
        while result.count < 18 {
            let before = result.count
            for index in queues.indices {
                while let (item, context) = queues[index].next() {
                    if append(item, context: context) { break }
                }
            }
            if before == result.count { break }
        }
        let fallback = [(home.resume.filter { $0.progress >= 0.95 }, "Continue watching")]
            + home.recommendations.prefix(5).map { ($0.items, "Recommended") }
        for (list, context) in fallback {
            for item in list where ["Movie", "Episode", "Series", "Video"].contains(item.Type ?? "") {
                guard result.count < 18 else { return result }
                _ = append(item, context: context)
            }
        }
        return result
    }

    // Home crops the lower part of a 16:9 image until the carousel expands.
    // Keep the title and playback context inside the shared safe area.
    @MainActor static func widescreen(_ image: UIImage, item: MediaItem? = nil, context: String = "",
                                      logo: UIImage? = nil) -> Data? {
        guard image.size.height > 0, image.size.width > 0 else { return nil }
        let size = CGSize(width: 1920, height: 1080)
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        format.preferredRange = .standard
        let bounds = CGRect(origin: .zero, size: size)
        let wide = image.size.width / image.size.height > 1.22
        let result = UIGraphicsImageRenderer(size: size, format: format).image { renderer in
            let cg = renderer.cgContext
            UIColor(red: 0.035, green: 0.072, blue: 0.135, alpha: 1).setFill()
            cg.fill(bounds)
            let ratio = wide ? max(size.width / image.size.width, size.height / image.size.height)
                             : min(900 / image.size.width, 850 / image.size.height)
            let w = image.size.width * ratio, h = image.size.height * ratio
            let center = wide || item == nil ? bounds.midX : 1420
            image.draw(in: CGRect(x: center - w / 2, y: bounds.midY - h / 2, width: w, height: h))
            guard let item else { return }
            let ink = UIColor(red: 0.02, green: 0.04, blue: 0.09, alpha: 1)
            let colors = [0.97, 0.82, 0.0].map { ink.withAlphaComponent($0).cgColor }
            if let gradient = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(),
                                         colors: colors as CFArray, locations: [0, 0.49, 1]) {
                cg.drawLinearGradient(gradient, start: .zero, end: CGPoint(x: 1370, y: 0), options: [])
            }
            let accent = UIColor(red: 0.73, green: 0.79, blue: 1.0, alpha: 1)
            // Expanded Home shows a round navigation arrow at x = 128.
            let x: CGFloat = 198
            func label(_ value: String, y: CGFloat, width: CGFloat = 815, size: CGFloat,
                       weight: UIFont.Weight, lines: Int = 1, color: UIColor = .white, spacing: CGFloat = 0) {
                let text = UILabel()
                text.font = .systemFont(ofSize: size, weight: weight)
                text.textColor = color
                text.numberOfLines = lines
                text.lineBreakMode = .byTruncatingTail
                text.attributedText = NSAttributedString(string: String(value.prefix(230)), attributes: [.kern: spacing])
                let height = ceil(text.font.lineHeight * CGFloat(lines)) + 2
                text.drawText(in: CGRect(x: x, y: y, width: width, height: height))
            }
            let resumed = item.resumeTicks > 0 && item.progress > 0 && item.progress < 1
            var eyebrow = context
            if item.Type == "Episode", let season = item.ParentIndexNumber, let episode = item.IndexNumber {
                eyebrow += "   ·   S\(season) E\(episode)"
            }
            label(eyebrow.uppercased(), y: 189, size: 29, weight: .bold, color: accent, spacing: 2.0)
            if let logo, logo.size.width > 0, logo.size.height > 0 {
                let scale = min(598 / logo.size.width, 166 / logo.size.height)
                let width = logo.size.width * scale, height = logo.size.height * scale
                cg.saveGState()
                cg.setShadow(offset: CGSize(width: 0, height: 3), blur: 10, color: UIColor.black.cgColor)
                logo.draw(in: CGRect(x: x, y: 346 - height / 2, width: width, height: height))
                cg.restoreGState()
            } else {
                label(item.displayTitle, y: 241, size: 79, weight: .bold, lines: 2, spacing: -1.4)
            }
            if item.Type == "Episode" {
                if let name = item.Name, name != item.displayTitle {
                    label(name, y: 455, size: 39, weight: .semibold, lines: 2)
                }
            } else {
                let fields = [item.ProductionYear.map(String.init), item.OfficialRating, item.Genres?.first,
                              item.RunTimeTicks.map { "\(max(1, $0 / 600_000_000)) min" }]
                label(fields.compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: "  ·  "),
                      y: 458, size: 36, weight: .medium)
            }
            if resumed, let duration = item.RunTimeTicks {
                let minutes = Int(ceil(Double(duration - item.resumeTicks) / 600_000_000))
                let rail = CGRect(x: x, y: 614, width: 390, height: 10)
                UIColor.white.withAlphaComponent(0.28).setFill()
                UIBezierPath(roundedRect: rail, cornerRadius: 5).fill()
                accent.setFill()
                var fill = rail
                fill.size.width = max(10, rail.width * item.progress)
                UIBezierPath(roundedRect: fill, cornerRadius: 5).fill()
                cg.saveGState()
                cg.translateBy(x: 416, y: 0)
                label("\(minutes) min left", y: 598, width: 335, size: 31, weight: .medium)
                cg.restoreGState()
            }
        }
        // Preserve fine detail before trading resolution for compression.
        for width: CGFloat in [1920, 1440, 1152, 896] {
            let target = CGSize(width: width, height: width * 9 / 16)
            let scaled = width == size.width ? result :
                UIGraphicsImageRenderer(size: target, format: format).image { _ in
                    result.draw(in: CGRect(origin: .zero, size: target))
                }
            for quality: CGFloat in [0.84, 0.68, 0.52, 0.39] {
                if let jpeg = scaled.jpegData(compressionQuality: quality),
                   jpeg.count <= TopShelfSnapshot.maximumImageSize { return jpeg }
            }
        }
        return nil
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
                // Replace low-resolution or pillarboxed episode stills with
                // a better series backdrop, keeping the exact episode action.
                if let still = artwork, title.Type == "Episode", let id = title.SeriesId,
                   still.size.width < 1000 || still.size.width < still.size.height * 1.55 {
                    let series = MediaItem(Id: id, Type: "Series", BackdropImageTags: title.ParentBackdropImageTags)
                    if let alternate = await Artwork.nativeImage(for: series, session: session, backdrop: true, thumbnailWidth: 1920),
                       alternate.size.width >= still.size.width, alternate.size.width >= alternate.size.height * 1.55 {
                        artwork = alternate
                    }
                    try Task.checkCancellation()
                }
                if artwork == nil && title.ImageTags?["Primary"] != nil {
                    artwork = await Artwork.nativeImage(for: title, session: session, thumbnailWidth: 640)
                }
                guard let image = artwork else { continue }
                try Task.checkCancellation()
                guard account == store.accountContext else { return }
                let logo = await Artwork.nativeImage(for: title, session: session, thumbnailWidth: 720, titleLogo: true)
                try Task.checkCancellation()
                let jpeg = Self.widescreen(image, item: title, context: context, logo: logo)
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
