#if os(tvOS)
import Foundation
import TVServices
import Security
import CryptoKit

struct TopShelfSnapshot: Codable {
    struct Card: Codable {
        let id: String
        let title: String
        let image: UUID
        var context: String? = nil
        var playable: Bool? = nil
        var previewLength: Int? = nil
    }

    let generation: UUID
    let expires: Date
    var cards: [Card]
    var videoPreviews: Bool? = nil
    var previousGeneration: UUID? = nil
    // Already pseudonymous. The server address and account never enter the URL.
    var libraryIdentity: String? = nil

    static let group = "group.mov.bluefin.app.topshelf"
    static let preference = "bluefin.showLibraryInTopShelf"
    static let maximumCards = 6
    static let maximumImageSize = 128 * 1024
    static let previewPreference = "bluefin.topShelf.libraryClips"
    #if BLUEFIN_SHELF_KEYCHAIN
    static let maximumVideoSize = 512 * 1024
    private static let partSize = 96 * 1024
    #else
    static let maximumVideoSize = 4 * 1024 * 1024
    #endif

    static var directory: URL? {
        #if BLUEFIN_SHELF_KEYCHAIN
        return FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first?
            .appendingPathComponent("TopShelf", isDirectory: true)
        #else
        return FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?
            .appendingPathComponent("Library/Caches/TopShelf", isDirectory: true)
        #endif
    }

    var folder: URL? { Self.directory?.appendingPathComponent(generation.uuidString, isDirectory: true) }

    #if BLUEFIN_SHELF_KEYCHAIN
    // Development fallback only. This access group contains a bounded, expiring
    // preview. Never include a server URL, credential, or the user's playback state.
    private static func key(_ name: String? = nil) -> [CFString: Any]? {
        guard let group = Bundle.main.object(forInfoDictionaryKey: "BluefinShelfGroup") as? String,
              !group.contains("$"), group.hasSuffix(".shelf-preview") else { return nil }
        var query: [CFString: Any] = [kSecClass: kSecClassGenericPassword,
            kSecAttrService: "bluefin.shelf.v1", kSecAttrAccessGroup: group]
        if let name { query[kSecAttrAccount] = name }
        return query
    }
    private static func value(_ name: String) -> Data? {
        guard var query = key(name) else { return nil }
        query[kSecReturnData] = true
        var data: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &data) == errSecSuccess else { return nil }
        return data as? Data
    }
    private static func write(_ data: Data, name: String) throws {
        guard var query = key(name) else { throw CocoaError(.fileWriteNoPermission) }
        let fields: [CFString: Any] = [kSecValueData: data,
            kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly]
        var status = SecItemUpdate(query as CFDictionary, fields as CFDictionary)
        if status == errSecItemNotFound {
            query.merge(fields) { _, new in new }
            status = SecItemAdd(query as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw NSError(domain: NSOSStatusErrorDomain, code: Int(status)) }
    }
    #endif

    static func read(now: Date = .now) -> Self? {
        #if BLUEFIN_SHELF_KEYCHAIN
        guard let data = value("snapshot") else { return nil }
        #else
        guard let file = directory?.appendingPathComponent("shelf.json"),
              let length = try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize, length <= 16 * 1024,
              let data = try? Data(contentsOf: file) else { return nil }
        #endif
        guard data.count <= 16 * 1024, let result = try? JSONDecoder().decode(Self.self, from: data),
              result.expires > now, !result.cards.isEmpty, result.cards.count <= maximumCards else { return nil }
        return result
    }

    func publish(previewsOnly: Bool = false) throws {
        let manifest = try JSONEncoder().encode(self)
        guard let root = Self.directory, let folder, manifest.count <= 16 * 1024 else { throw CocoaError(.fileWriteUnknown) }
        #if BLUEFIN_SHELF_KEYCHAIN
        // Alternating slots keep the prior generation readable during replacement.
        for (index, card) in cards.enumerated() where !previewsOnly {
            let jpeg = try Data(contentsOf: folder.appendingPathComponent(card.image.uuidString + ".jpg"))
            guard jpeg.count <= Self.maximumImageSize else { throw CocoaError(.fileWriteOutOfSpace) }
            try Self.write(Data(card.image.uuidString.utf8) + jpeg, name: slot(index))
        }
        try Self.write(manifest, name: "snapshot")
        #else
        try manifest.write(to: root.appendingPathComponent("shelf.json"), options: .atomic)
        #endif
    }
    #if BLUEFIN_SHELF_KEYCHAIN
    var bank: Bool? = nil
    private func slot(_ index: Int) -> String { (bank == true ? "a" : "b") + String(index) }
    #endif

    // A successful local JPEG read in the host is insufficient. The extension
    // has its own sandbox and must be able to reconstruct each image.
    #if BLUEFIN_SHELF_KEYCHAIN
    func sharedImage(for card: Card) -> Data? {
        guard let index = cards.firstIndex(where: { $0.image == card.image }),
              let bytes = Self.value(slot(index)), bytes.starts(with: card.image.uuidString.utf8),
              (37...(Self.maximumImageSize + 36)).contains(bytes.count) else { return nil }
        return bytes.dropFirst(36)
    }
    #endif

    // Home renders artwork in a separate sandbox. A readable file URL in the
    // provider can still produce a black shelf. Inline the bounded JPEG so
    // Home needs neither filesystem access nor a signed library URL.
    func imageURL(for card: Card) -> URL? {
        guard let folder else { return nil }
        let file = folder.appendingPathComponent(card.image.uuidString + ".jpg")
        func localJPEG() -> Data? {
            guard let attrs = try? file.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey, .isSymbolicLinkKey]),
                  attrs.isRegularFile == true, attrs.isSymbolicLink != true,
                  let size = attrs.fileSize, (1...Self.maximumImageSize).contains(size) else { return nil }
            return try? Data(contentsOf: file)
        }
        #if BLUEFIN_SHELF_KEYCHAIN
        let bytes = localJPEG() ?? sharedImage(for: card)
        #else
        let bytes = localJPEG()
        #endif
        guard let jpeg = bytes, jpeg.count <= Self.maximumImageSize,
              jpeg.starts(with: [0xff, 0xd8, 0xff]), jpeg.suffix(2).elementsEqual([0xff, 0xd9]) else { return nil }
        return URL(string: "data:image/jpeg;base64," + jpeg.base64EncodedString())
    }

    // Only local, size-bounded previews can cross the extension boundary.
    // The extension never receives an authenticated playback URL or a token.
    func previewURL(for card: Card) -> URL? {
        guard let folder, let count = card.previewLength, (1...Self.maximumVideoSize).contains(count),
              let index = cards.firstIndex(where: { $0.image == card.image }),
              cards[index].previewLength == count, expires > .now else { return nil }
        let url = folder.appendingPathComponent(card.image.uuidString + ".mp4")
        #if BLUEFIN_SHELF_KEYCHAIN
        if !FileManager.default.isReadableFile(atPath: url.path) {
            let prefix = Data(card.image.uuidString.utf8)
            var data = Data()
            for part in 0..<((count + Self.partSize - 1) / Self.partSize) {
                guard let chunk = Self.value(slot(index) + "-video-\(part)"),
                      chunk.starts(with: prefix), chunk.count == prefix.count + min(Self.partSize, count - data.count)
                else { return nil }
                data.append(chunk.dropFirst(prefix.count))
            }
            do {
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                try data.write(to: url, options: .atomic)
            } catch { return nil }
        }
        #endif
        guard let values = try? url.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey, .isSymbolicLinkKey]),
              values.fileSize == count, values.isRegularFile == true, values.isSymbolicLink != true else { return nil }
        return url
    }

    mutating func attachPreview(_ url: URL, index: Int) throws {
        guard cards.indices.contains(index), let folder, url.isFileURL,
              url == folder.appendingPathComponent(cards[index].image.uuidString + ".mp4"),
              let size = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize,
              (1...Self.maximumVideoSize).contains(size) else { throw CocoaError(.fileReadCorruptFile) }
        #if BLUEFIN_SHELF_KEYCHAIN
        let bytes = try Data(contentsOf: url)
        guard bytes.count == size else { throw CocoaError(.fileReadCorruptFile) }
        let prefix = Data(cards[index].image.uuidString.utf8)
        for offset in stride(from: 0, to: size, by: Self.partSize) {
            let chunk = bytes[offset..<min(size, offset + Self.partSize)]
            try Self.write(prefix + chunk, name: slot(index) + "-video-\(offset / Self.partSize)")
        }
        #endif
        cards[index].previewLength = size
    }

    // tvOS retains items and can launch a previously returned action while
    // the app restores its session. Key actions by library and title, never by
    // the lifetime of a particular JPEG or the item's position on Home.
    func identifier(for card: Card) -> String {
        let key = (libraryIdentity ?? generation.uuidString) + "\u{0}" + card.id
        return SHA256.hash(data: Data(key.utf8)).map { String(format: "%02x", $0) }.joined()
    }

    func launchURL(for card: Card, play: Bool = false) -> URL? {
        URL(string: "bluefin-shelf://\(play ? "play" : "item")/\(identifier(for: card))")
    }

    static func itemID(for url: URL) -> String? { read()?.resolve(url) }

    func resolve(_ url: URL) -> String? {
        guard expires > .now, url.scheme == "bluefin-shelf", ["item","play"].contains(url.host ?? ""),
              url.user == nil, url.password == nil, url.port == nil, url.query == nil, url.fragment == nil,
              let card = cards.first(where: { launchURL(for: $0, play: url.host == "play") == url }),
              url.host != "play" || card.playable == true else { return nil }
        return card.id
    }

    // Give Home time to read the previous result after a replacement.
    // Sign-out and disabling previews still clear both generations at once.
    func pruneArtwork() {
        guard let directory = Self.directory,
              let children = try? FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)
        else { return }
        for file in children {
            guard let id = UUID(uuidString: file.lastPathComponent),
                  id != generation, id != previousGeneration else { continue }
            try? FileManager.default.removeItem(at: file)
        }
    }

    func content() -> TVTopShelfCarouselContent? {
        guard expires > .now else { return nil }
        let items = cards.compactMap { card -> TVTopShelfCarouselItem? in
            guard let image = imageURL(for: card), let url = launchURL(for: card) else { return nil }
            let item = TVTopShelfCarouselItem(identifier: identifier(for: card))
            item.title = card.title
            item.contextTitle = card.context ?? "Recently added"
            item.expirationDate = expires
            item.setImageURL(image, for: .screenScale1x)
            item.setImageURL(image, for: .screenScale2x)
            item.displayAction = TVTopShelfAction(url: url)
            if card.playable == true, let play = launchURL(for: card, play: true) {
                item.playAction = TVTopShelfAction(url: play)
            }
            if videoPreviews == true { item.previewVideoURL = previewURL(for: card) }
            return item
        }
        return items.isEmpty ? nil : TVTopShelfCarouselContent(style: .actions, items: items)
    }

    static func clear() {
        #if BLUEFIN_SHELF_KEYCHAIN
        if let query = key() { SecItemDelete(query as CFDictionary) }
        #endif
        guard let directory else { return }
        try? FileManager.default.removeItem(at: directory)
        TVTopShelfContentProvider.topShelfContentDidChange()
    }
}
#endif
