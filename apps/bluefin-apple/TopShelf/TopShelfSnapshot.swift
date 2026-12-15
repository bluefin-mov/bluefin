#if os(tvOS)
import Foundation
import TVServices
import Security

struct TopShelfSnapshot: Codable {
    struct Card: Codable {
        let id: String
        let title: String
        let image: UUID
        var context: String? = nil
        var playable: Bool? = nil
    }

    let generation: UUID
    let expires: Date
    let cards: [Card]

    static let group = "group.org.glopyglerky.bluefin.topshelf"
    static let preference = "bluefin.showLibraryInTopShelf"
    static let maximumCards = 6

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
              group.hasSuffix(".org.glopyglerky.bluefin.shelf-preview") else { return nil }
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

    func publish() throws {
        let manifest = try JSONEncoder().encode(self)
        guard let root = Self.directory, let folder, manifest.count <= 16 * 1024 else { throw CocoaError(.fileWriteUnknown) }
        #if BLUEFIN_SHELF_KEYCHAIN
        // Alternating slots keep the prior generation readable during replacement.
        for (index, card) in cards.enumerated() {
            let jpeg = try Data(contentsOf: folder.appendingPathComponent(card.image.uuidString + ".jpg"))
            guard jpeg.count <= 128 * 1024 else { throw CocoaError(.fileWriteOutOfSpace) }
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

    func imageURL(for card: Card) -> URL? {
        guard let folder else { return nil }
        let image = folder.appendingPathComponent(card.image.uuidString + ".jpg")
        #if BLUEFIN_SHELF_KEYCHAIN
        if !FileManager.default.isReadableFile(atPath: image.path) {
            guard let index = cards.firstIndex(where: { $0.image == card.image }),
                  let bytes = Self.value(slot(index)), bytes.starts(with: card.image.uuidString.utf8) else { return nil }
            do {
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                try bytes.dropFirst(36).write(to: image, options: .atomic)
            } catch { return nil }
        }
        #endif
        return FileManager.default.isReadableFile(atPath: image.path) ? image : nil
    }

    func launchURL(for card: Card, play: Bool = false) -> URL? {
        URL(string: "bluefin-shelf://\(play ? "play" : "item")/\(generation.uuidString)/\(card.image.uuidString)")
    }

    static func itemID(for url: URL) -> String? {
        guard url.scheme == "bluefin-shelf", ["item","play"].contains(url.host ?? ""), url.user == nil,
              url.password == nil, url.port == nil, url.query == nil, url.fragment == nil,
              let snapshot = read() else { return nil }
        let path = url.pathComponents
        guard path.count == 3, UUID(uuidString: path[1]) == snapshot.generation,
              let image = UUID(uuidString: path[2]) else { return nil }
        guard let card = snapshot.cards.first(where: { $0.image == image }),
              url.host != "play" || card.playable == true else { return nil }
        return card.id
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
