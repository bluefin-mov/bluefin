import Foundation
import CryptoKit

/// Presentation metadata never grants playback. The opaque action handle still
/// belongs to the current native account presentation.
struct MusicAudioProjection: Equatable {
    let musicID: String
    let favorite: Bool
    let playedAt: String?
    let appleMusicID: String?

    init(account: String, itemID: String, favorite: Bool, lastPlayed: String?, providerIDs: [String: String]) {
        let identity = "bluefin-music-item-v1\u{0}" + account + "\u{0}" + itemID
        musicID = SHA256.hash(data: Data(identity.utf8)).map { String(format: "%02x", $0) }.joined()
        self.favorite = favorite
        if let raw = lastPlayed, raw.utf8.count <= 64,
           let date = (try? Date(raw, strategy: .iso8601)) ??
                (try? Date(raw, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true))),
           date.timeIntervalSince1970 >= 0 {
            playedAt = date.ISO8601Format()
        } else { playedAt = nil }
        let identifiers = Set(providerIDs.compactMap { key, value -> String? in
            guard ["applemusic", "applemusiccatalog"].contains(key.lowercased()),
                  (1...20).contains(value.utf8.count),
                  value.utf8.allSatisfy({ (48...57).contains($0) }),
                  value.first != "0" else { return nil }
            return value
        })
        // Conflicting provider aliases are not evidence of one exact recording.
        appleMusicID = identifiers.count == 1 ? identifiers.first : nil
    }

    var fields: [String: String] {
        var result = ["musicId": musicID, "favorite": favorite ? "true" : "false", "source": "personalLibrary"]
        if let playedAt { result["playedAt"] = playedAt }
        if let appleMusicID { result["appleMusicId"] = appleMusicID }
        return result
    }
}
