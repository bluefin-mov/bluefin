import Foundation

struct ArtworkSource: Hashable, Sendable {
    let id: String
    let kind: String
    let tag: String?
}

/// Selects art for the title represented by a card, retaining playback's item ID.
enum ArtworkPlan {
    static func sources(for item: MediaItem, backdrop: Bool, titleLogo: Bool = false) -> [ArtworkSource] {
        var result: [ArtworkSource] = []
        func append(_ id: String?, _ kind: String, _ tag: String?, allowUntagged: Bool = false) {
            guard let id, !id.isEmpty, id.utf8.count <= 128,
                  id.utf8.allSatisfy({ (48...57).contains($0) || (65...90).contains($0) || (97...122).contains($0) || $0 == 45 || $0 == 95 }) else { return }
            if let tag {
                guard !tag.isEmpty, tag.utf8.count <= 128,
                      !tag.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) }) else { return }
            } else if !allowUntagged { return }
            // A tagged request already represents this image. Do not retry the same
            // source without its version if the server rejects it.
            guard !result.contains(where: { $0.id == id && $0.kind == kind }) else { return }
            result.append(ArtworkSource(id: id, kind: kind, tag: tag))
        }
        if titleLogo {
            // Clear logos are never substituted with a poster or a station logo.
            switch item.Type {
            case "Episode", "Season":
                append(item.SeriesId, "Logo", nil, allowUntagged: true)
            case "Movie", "Series":
                append(item.Id, "Logo", item.ImageTags?["Logo"], allowUntagged: true)
            default: break
            }
            return result
        }
        if item.Type == "Episode" || item.Type == "Season" {
            func belongsToSeries(_ parent: String?) -> Bool {
                guard let parent else { return false }
                guard let series = item.SeriesId else { return true }
                return MediaItem.matchesID(parent, series)
            }
            if backdrop {
                // The playback item owns its still. Keep series artwork for portrait cards.
                if item.Type == "Episode" {
                    // Older libraries can advertise only inherited art. Avoid a
                    // speculative download when the server already supplied it.
                    let probeStill = item.SeriesId != nil || item.ParentBackdropImageTags?.first == nil
                    append(item.Id, "Primary", item.ImageTags?["Primary"], allowUntagged: probeStill)
                    append(item.Id, "Thumb", item.ImageTags?["Thumb"])
                    append(item.Id, "Backdrop/0", item.BackdropImageTags?.first)
                }
                if belongsToSeries(item.ParentThumbItemId) {
                    append(item.ParentThumbItemId, "Thumb", item.ParentThumbImageTag)
                }
                append(item.SeriesId, "Thumb", nil, allowUntagged: true)
                if belongsToSeries(item.ParentBackdropItemId) {
                    append(item.ParentBackdropItemId, "Backdrop/0", item.ParentBackdropImageTags?.first)
                }
                append(item.SeriesId, "Backdrop/0", nil, allowUntagged: true)
            }
            append(item.SeriesId, "Primary", item.SeriesPrimaryImageTag, allowUntagged: true)
            if belongsToSeries(item.ParentPrimaryImageItemId) {
                append(item.ParentPrimaryImageItemId, "Primary", item.ParentPrimaryImageTag)
            }
            return result
        }
        if ["Movie", "Program", "TvChannel", "Series", "Video", "BoxSet", "Studio", "Trailer"].contains(item.Type ?? "") {
            if backdrop {
                append(item.Id, "Backdrop/0", item.BackdropImageTags?.first)
                append(item.Id, "Thumb", item.ImageTags?["Thumb"])
                if item.Type == "Program" || item.Type == "TvChannel" {
                    append(item.Id, "Primary", item.ImageTags?["Primary"], allowUntagged: true)
                }
                append(item.Id, "Backdrop/0", nil, allowUntagged: true)
                append(item.Id, "Thumb", nil, allowUntagged: true)
            }
            append(item.Id, "Primary", item.ImageTags?["Primary"], allowUntagged: true)
            return result
        }
        if backdrop {
            append(item.Id, "Thumb", item.ImageTags?["Thumb"])
            append(item.Id, "Backdrop/0", item.BackdropImageTags?.first)
            append(item.ParentThumbItemId, "Thumb", item.ParentThumbImageTag)
            append(item.ParentBackdropItemId, "Backdrop/0", item.ParentBackdropImageTags?.first)
        }
        append(item.Id, "Primary", item.ImageTags?["Primary"], allowUntagged: item.Type == "MusicAlbum")
        if item.Type == "Audio" {
            // NAS listings can retain AlbumId while omitting image tags. Ask for
            // the known album once instead of probing the song's absent cover.
            append(item.AlbumId, "Primary", item.AlbumPrimaryImageTag, allowUntagged: true)
        }
        append(item.ParentPrimaryImageItemId, "Primary", item.ParentPrimaryImageTag,
               allowUntagged: item.Type == "Audio" || item.Type == "MusicAlbum")
        if result.isEmpty { append(item.Id, "Primary", nil, allowUntagged: true) }
        return result
    }

    static func pixelWidth(_ requested: Int?, backdrop: Bool) -> Int {
        min(1920, max(96, requested ?? (backdrop ? 1600 : 500)))
    }
}

/// Only artwork changes invalidate the image subtree. Playback progress and
/// unrelated app publications still update their own labels and controls.
struct ArtworkRenderInput: Equatable {
    let account: UUID
    let session: AccountSession?
    let preview: Bool
    let itemID: String
    let title: String
    let credit: String
    let kind: String
    let sources: [ArtworkSource]
    let sourceKey: String

    init(item: MediaItem, backdrop: Bool, account: UUID, session: AccountSession?, preview: Bool) {
        self.account = account
        self.session = session
        self.preview = preview
        itemID = item.Id
        title = item.title
        credit = item.Artists?.first ?? ""
        kind = item.Type ?? ""
        sources = ArtworkPlan.sources(for: item, backdrop: backdrop)
        sourceKey = sources.map { "\($0.id)/\($0.kind)/\($0.tag ?? "")" }.joined(separator: "/")
    }
}
