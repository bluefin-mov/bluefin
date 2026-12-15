#if os(tvOS)
import SwiftUI
import TVServices
import UIKit

struct TVTopShelfSync: View {
    @EnvironmentObject private var store: LibraryStore
    @ObservedObject var sports: SportsStore
    @AppStorage(TopShelfSnapshot.preference) private var enabled = true

    private struct Request: Equatable {
        let account: UUID
        let enabled: Bool
        let titles: [String]
    }

    var body: some View {
        let requested = enabled && !store.preview && sports.saved?.preferences.sports_only != true
        let candidates = Self.candidates(store.home)
        let request = Request(account: store.accountContext, enabled: requested,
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
        for (list, context) in [(home.resume, "Continue watching"), (home.nextUp, "Up next"), (home.latest, "Recently added")] {
            for item in list where ["Movie", "Episode", "Series", "Video"].contains(item.Type ?? "") {
                guard seen.insert(MediaItem.identityKey(item.SeriesId ?? item.Id)).inserted else { continue }
                result.append((item, context))
            }
        }
        return result
    }

    private static func widescreen(_ image: UIImage) -> Data? {
        guard image.size.height > 0, image.size.width / image.size.height > 1.22 else { return nil }
        #if BLUEFIN_SHELF_KEYCHAIN
        let width: CGFloat = 1152
        #else
        let width: CGFloat = 1920
        #endif
        let size = CGSize(width: width, height: width * 9 / 16)
        let scale = max(width / image.size.width, size.height / image.size.height)
        let w = image.size.width * scale, h = image.size.height * scale
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        let result = UIGraphicsImageRenderer(size: size, format: format).image { _ in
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
                guard let image = await Artwork.nativeImage(for: title, session: session, backdrop: true, thumbnailWidth: 1920) else { continue }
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
            var snapshot = TopShelfSnapshot(generation: generation, expires: .now.addingTimeInterval(7 * 86400), cards: cards)
            #if BLUEFIN_SHELF_KEYCHAIN
            snapshot.bank = previous?.bank != true
            #endif
            try snapshot.publish()
            published = true
            TVTopShelfContentProvider.topShelfContentDidChange()
            if let old = previous?.folder { try? FileManager.default.removeItem(at: old) }
        } catch {
            return
        }
    }
}
#endif
