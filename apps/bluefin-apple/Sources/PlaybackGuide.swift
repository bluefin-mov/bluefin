import Foundation
import AVFoundation
import SwiftUI

/// ABR variants stay under AVPlayer's control. For a stalled single-file
/// stream, use the existing one-shot, position-preserving renegotiation.
enum VideoNetworkPolicy {
    // Give the native direct stream a small lead over the one-second
    // immediate-play threshold. AVPlayer still chooses when it is safe to
    // start. Segmented conversion needs its original fragment-sized window.
    static func startupSeconds(playMethod: String?, localRemux: Bool) -> Double {
        playMethod == "DirectPlay" && !localRemux ? 1.25 : 4
    }

    static func hasStartupBuffer(at position: CMTime, in ranges: [NSValue]) -> Bool {
        guard position.isNumeric else { return false }
        return ranges.contains {
            let range = $0.timeRangeValue
            return range.containsTime(position) && (range.end - position).seconds >= 1
        }
    }

    static func canAccelerateResume(status: AVPlayer.TimeControlStatus, reason: AVPlayer.WaitingReason?,
                                    rate: Float) -> Bool {
        status == .waitingToPlayAtSpecifiedRate && rate > 0 &&
            (reason == .toMinimizeStalls || reason == .evaluatingBufferingRate)
    }

    static func recoveryLimit(quality: VideoQualityPreference, source: Int?, throughput: Double?) -> Int? {
        guard quality == .automatic else { return nil }
        // The final hop can be a very fast localhost proxy. Its transfer
        // rate must never cause a quality increase during stall recovery.
        let current = min(200_000_000, max(0, source ?? 0))
        let stepDown = current > 0 ? current * 2 / 3 : 8_000_000
        guard let rate = throughput, rate.isFinite, rate > 0 else { return max(320_000, stepDown) }
        return max(320_000, min(stepDown, Int(min(rate, 200_000_000) * 0.75)))
    }

    static func forwardSeconds(bitrate: Int?, lowMemory: Bool) -> Double {
        // Budget compressed media rather than committing 30 seconds of a
        // UHD remux on a small device. This is a hint, not a cache quota.
        let budget = lowMemory ? 32_000_000.0 : 96_000_000.0
        let bits = Double(max(1, bitrate ?? 0))
        return min(lowMemory ? 15 : 30, max(5, budget * 8 / bits))
    }
}

/// A periodic media time observer stops firing when the network goes quiet.
/// Use a monotonic wall clock and forget the wait whenever the playhead moves.
struct PlaybackWaitPolicy {
    enum Action { case wait, start, recover }
    private var since: TimeInterval?
    private var last = 0.0
    private var nudged = false
    private var lastBytes: Int64 = 0
    private var lastBuffer = 0.0
    private var advancingSince: TimeInterval?
    private var sample: (at: TimeInterval, bytes: Int64, updates: Int)?
    private(set) var deliveryRate: Double?

    mutating func poll(waiting: Bool, at now: TimeInterval, position: Double, buffered: Double, received: Int64 = 0,
                       directAutoBitrate: Int? = nil) -> Action {
        guard waiting else { self = Self(); return .wait }
        let seconds = position.isFinite ? position : 0
        // Fragmented MP4 may not publish a buffered range until a full
        // fragment arrives. Never throw away a healthy transfer at 12s.
        if since == nil || abs(seconds - last) > 0.15 {
            since = now
            last = seconds
            nudged = false
            advancingSince = now
            sample = nil
            deliveryRate = nil
        } else if received > lastBytes || buffered > lastBuffer + 0.1 {
            since = now
        }
        // An occasional trickle can keep resetting the inactivity timeout.
        // Compare actual bytes over wall time only for a single direct file.
        // The local proxy's burst rate can be many times the source rate.
        if let bitrate = directAutoBitrate, bitrate > 0, received > 0, buffered < 1 {
            if var window = sample, received >= lastBytes {
                if received > lastBytes { window.updates += 1 }
                sample = window
                let span = now - window.at
                if span >= 6, window.updates >= 3 {
                    let rate = Double(received - window.bytes) * 8 / span
                    if rate < Double(bitrate) * 0.65 {
                        self = Self()
                        deliveryRate = rate
                        return .recover
                    }
                    sample = (now, received, 0)
                }
            } else {
                sample = (now, received, 0)
            }
        } else {
            sample = nil
        }
        lastBytes = received
        lastBuffer = buffered
        let elapsed = now - (since ?? now)
        if elapsed >= 12 || now - (advancingSince ?? now) >= 45 { self = Self(); return .recover }
        if !nudged && now - (advancingSince ?? now) >= 1.5 && buffered >= 2 {
            nudged = true
            return .start
        }
        return .wait
    }
}

enum PlayerEpisodes {
    static let autoplayKey = "bluefin.video.autoplayNext"
    static var autoplay: Bool { UserDefaults.standard.object(forKey: autoplayKey) as? Bool ?? true }

    static func belongs(_ other: MediaItem, to current: MediaItem) -> Bool {
        guard current.Type == "Episode", other.Type == "Episode",
              let series = current.SeriesId, let candidate = other.SeriesId,
              !series.isEmpty, !other.Id.isEmpty, !MediaItem.matchesID(current.Id, other.Id) else { return false }
        return MediaItem.matchesID(series, candidate)
    }

    static func neighbors(of current: MediaItem, in rows: [MediaItem]) -> (previous: MediaItem?, next: MediaItem?) {
        // Retain the server's positions. Filtering before indexing could
        // silently jump over an invalid episode or a season boundary.
        guard rows.count <= 3, !current.Id.isEmpty, current.Type == "Episode",
              let series = current.SeriesId, !series.isEmpty,
              Set(rows.map { MediaItem.identityKey($0.Id) }).count == rows.count,
              let index = rows.firstIndex(where: { MediaItem.matchesID($0.Id, current.Id) }),
              rows[index].Type == "Episode", let anchorSeries = rows[index].SeriesId,
              MediaItem.matchesID(series, anchorSeries) else { return (nil, nil) }
        func neighbor(at i: Int) -> MediaItem? {
            guard rows.indices.contains(i), belongs(rows[i], to: current) else { return nil }
            return rows[i]
        }
        return (neighbor(at: index - 1), neighbor(at: index + 1))
    }
}

#if os(iOS) || os(tvOS)
@MainActor final class PlaybackGuide: ObservableObject {
    @Published var logo: UIImage?
    @Published var seasons = [MediaItem]()
    @Published var episodes = [MediaItem]()
    @Published var credits = [PlayerCredit]()
    @Published var seasonID: String?
    @Published var notice: String?
    @Published var audio: AVMediaSelectionGroup?
    @Published var captions: AVMediaSelectionGroup?
    @Published var stats = false
    @Published var menu = ""
    @Published var cursor = ""
    @Published var selectedCredit: Int?
    @Published var canLoadMore = false
    weak var playback: PlaybackController?
    private var page = UUID()
    private var fetch: Task<Void, Never>?
    private var offset = 0

    func connect(_ controller: PlaybackController?, player: AVPlayer) async {
        playback = controller
        if let session = controller?.videoAccount, let item = controller?.item, item.Type != "TvChannel" {
            logo = await Artwork.nativeImage(for: item, session: session, thumbnailWidth: 500, titleLogo: true)
        }
        guard let native = player.currentItem, !Task.isCancelled else { return }
        let audible = try? await native.asset.loadMediaSelectionGroup(for: .audible)
        let legible = try? await native.asset.loadMediaSelectionGroup(for: .legible)
        guard !Task.isCancelled, native === player.currentItem else { return }
        audio = audible
        captions = legible
    }

    func show(_ name: String) {
        fetch?.cancel()
        page = UUID()
        menu = name
        selectedCredit = nil
        notice = nil
        guard let playback, let session = playback.videoAccount else { return }
        let item = playback.item
        if name == "cast" && credits.isEmpty {
            notice = "Loading cast and crew…"
            fetch = Task { [weak self] in
                var people = [PlayerCredit]()
                var seen = Set<String>()
                for id in [item.Id, item.SeriesId].compactMap({ $0 }) {
                    guard !Task.isCancelled else { return }
                    let detail: MediaItem? = try? await RustBridge.call("item", session: session,
                        fields: ["itemId": id, "playerDetails": true])
                    guard let detail, MediaItem.matchesID(detail.Id, id) else { continue }
                    for person in detail.People ?? [] {
                        guard let name = person.Name, !name.isEmpty,
                              seen.insert((person.Id ?? name) + "|" + (person.Role ?? person.Type ?? "")).inserted else { continue }
                        people.append(person)
                    }
                }
                guard !Task.isCancelled, let self else { return }
                self.credits = Array(people.prefix(128))
                self.notice = people.isEmpty ? "No credits available for this title." : nil
                self.cursor = "person-0"
            }
        } else if name == "episodes", let series = item.SeriesId {
            if !episodes.isEmpty { return }
            notice = "Loading seasons…"
            fetch = Task { [weak self] in
                let list: ItemPage? = try? await RustBridge.call("seriesSeasons", session: session,
                    fields: ["seriesId": series, "limit": 200])
                guard !Task.isCancelled, let self else { return }
                self.seasons = list?.Items ?? []
                let current = self.seasons.first { row in
                    if let id = item.SeasonId { return MediaItem.matchesID(id, row.Id) }
                    return row.IndexNumber != nil && row.IndexNumber == item.ParentIndexNumber
                }
                self.load(current?.Id ?? self.seasons.first?.Id)
            }
        }
    }

    func load(_ season: String?, append: Bool = false) {
        guard let playback, let series = playback.item.SeriesId, let session = playback.videoAccount else { return }
        fetch?.cancel()
        let token = UUID()
        page = token
        seasonID = season
        notice = "Loading episodes…"
        if !append { episodes = []; offset = 0 }
        canLoadMore = false
        var fields: [String: Any] = ["seriesId": series, "startIndex": offset, "limit": 100, "playerPage": true]
        if let season { fields["seasonId"] = season }
        fetch = Task { [weak self, weak playback] in
            let result: ItemPage? = try? await RustBridge.call("seriesEpisodes", session: session, fields: fields)
            guard let self, let playback, !Task.isCancelled, self.page == token else { return }
            guard let result else { self.notice = "Couldn’t load episodes."; return }
            var ids = Set(self.episodes.map(\.Id))
            let rows = result.Items.filter { row in
                row.Type == "Episode" && row.SeriesId.map { MediaItem.matchesID($0, series) } == true &&
                    ids.insert(row.Id).inserted
            }
            let start = self.episodes.count
            self.episodes += rows
            self.offset += result.Items.count
            self.canLoadMore = !rows.isEmpty && self.offset < (result.TotalRecordCount ?? 0)
            self.notice = self.episodes.isEmpty ? "No episodes available." : nil
            if let row = rows.first(where: { MediaItem.matchesID($0.Id, playback.item.Id) }) ?? rows.first {
                self.cursor = "episode-" + row.Id
            } else if start == 0 { self.cursor = "season-" + (season ?? "") }
        }
    }
}

struct PlaybackImage: View {
    let item: MediaItem
    let session: AccountSession?
    var portrait = false
    @State private var image: UIImage?
    var body: some View {
        ZStack {
            Color.white.opacity(0.13)
            if let image { Image(uiImage: image).resizable().scaledToFill() }
            else { Image(systemName: portrait ? "person.fill" : "play.rectangle").font(.title).opacity(0.75) }
        }.task(id: item.Id) {
            image = nil
            guard let session else { return }
            let result = await Artwork.nativeImage(for: item, session: session, backdrop: !portrait, thumbnailWidth: 400)
            if !Task.isCancelled { image = result }
        }
    }
}
#endif
