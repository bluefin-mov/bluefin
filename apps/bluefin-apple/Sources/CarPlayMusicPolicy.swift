import Foundation

/// An index represents a particular occurrence in the displayed queue, including
/// duplicates. A stale CarPlay list cannot act on a different live queue.
enum CarPlayQueueSelection {
    static func index<ID: Equatable>(snapshot: [ID], current: [ID], selected: Int) -> Int? {
        guard snapshot.indices.contains(selected), snapshot == current else { return nil }
        return selected
    }

    /// A library page can mix playable rows and containers. Track IDs can repeat.
    static func audioIndex<Item>(in page: [Item], selected: Int, isAudio: (Item) -> Bool) -> Int? {
        guard page.indices.contains(selected), isAudio(page[selected]) else { return nil }
        return page[..<selected].reduce(0) { $0 + (isAudio($1) ? 1 : 0) }
    }
}

#if os(iOS) && BLUEFIN_CARPLAY
import CarPlay

/// The real scene and the entitlement-free test host construct the same SDK lists.
/// Only a connected scene can present them on a vehicle display.
@MainActor enum CarPlayMusicTemplates {
    enum Destination: String {
        case appleMusic = "Apple Music"
        case playlists = "Playlists"
        case artists = "Artists"
        case albums = "Albums"
        case songs = "Songs"
        case downloads = "Downloaded songs"

        var symbol: String {
            switch self {
            case .appleMusic, .songs: "music.note"
            case .playlists: "music.note.list"
            case .artists: "music.mic"
            case .albums: "square.stack"
            case .downloads: "arrow.down.circle"
            }
        }
    }

    enum Library {
        case bluefin(signedIn: Bool, appleConnected: Bool)
        case appleMusic
    }

    static func library(_ source: Library, select: @escaping @MainActor (Destination) -> Void) -> CPListTemplate {
        let categories: [Destination] = [.playlists, .artists, .albums, .songs]
        let title: String
        let destinations: [Destination]
        let details: [Destination: String]
        switch source {
        case .bluefin(let signedIn, let connected):
            title = "Library"
            destinations = [.appleMusic] + (signedIn ? categories : [])
            details = [.appleMusic: connected ? "Your library, downloads and imported playlists" : "Connect in Music services on your iPhone"]
        case .appleMusic:
            title = Destination.appleMusic.rawValue
            destinations = categories + [.downloads]
            details = [.playlists: "Includes playlists imported into Apple Music"]
        }
        let rows = destinations.map { destination in
            let row = CPListItem(text: destination.rawValue, detailText: details[destination],
                                 image: UIImage(systemName: destination.symbol))
            row.accessoryType = .disclosureIndicator
            row.handler = { _, complete in
                defer { complete() }
                select(destination)
            }
            return row
        }
        return CPListTemplate(title: title, sections: [CPListSection(items: rows)])
    }

    static func tabs(home: CPListTemplate, favorites: CPListTemplate, library: CPListTemplate,
                     radio: CPListTemplate, video: CPListTemplate? = nil) -> [CPListTemplate] {
        var entries = [(home, "Home", "house.fill"), (favorites, "Favorites", "star.fill"),
                       (library, "Library", "music.note.list"), (radio, "Radio", "dot.radiowaves.left.and.right")]
        if let video { entries.append((video, "Video", "play.tv")) }
        return entries.map { template, title, symbol in
            template.tabTitle = title
            template.tabImage = UIImage(systemName: symbol)
            return template
        }
    }

    /// Resolve the displayed occurrence against the live queue when queued work
    /// runs. The absolute index includes history hidden from the list.
    typealias Resolve<Item> = ([Item]) -> Int?

    static func playingNext<Item, ID: Equatable>(_ queue: [Item], current: Int,
        identity: @escaping (Item) -> ID, label: (Item) -> (String, String?),
        select: @escaping @MainActor (@escaping Resolve<Item>, @escaping @MainActor () -> Void) -> Void
    ) -> CPListTemplate {
        let snapshot = queue.map(identity)
        let rows = queue.indices.dropFirst(max(0, current)).prefix(CPListTemplate.maximumItemCount).map { index in
            let (title, detail) = label(queue[index])
            let row = CPListItem(text: title, detailText: detail)
            row.isPlaying = index == current
            row.handler = { _, complete in
                select({ live in
                    CarPlayQueueSelection.index(snapshot: snapshot, current: live.map(identity), selected: index)
                }, complete)
            }
            return row
        }
        return CPListTemplate(title: "Playing Next", sections: [CPListSection(items: rows)])
    }
}
#endif
