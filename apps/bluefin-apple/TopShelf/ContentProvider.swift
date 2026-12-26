import TVServices

final class ContentProvider: TVTopShelfContentProvider {
    override func loadTopShelfContent(completionHandler: @escaping ((any TVTopShelfContent)?) -> Void) {
        guard let snapshot = TopShelfSnapshot.read() else {
            #if BLUEFIN_SHELF_KEYCHAIN
            if let directory = TopShelfSnapshot.directory { try? FileManager.default.removeItem(at: directory) }
            #endif
            completionHandler(nil)
            return
        }
        #if BLUEFIN_SHELF_KEYCHAIN
        snapshot.pruneArtwork()
        #endif
        let content = snapshot.content()
        #if BLUEFIN_SHELF_KEYCHAIN
        // Only in the development keychain build. Count complete items at
        // the extension boundary without saving any titles or action URLs.
        if let folder = snapshot.folder, let content {
            let count = content.items.filter {
                $0.displayAction != nil && $0.imageURL(for: .screenScale1x) != nil &&
                $0.imageURL(for: .screenScale2x) != nil
            }.count
            let file = folder.appendingPathComponent("actions-carousel-\(count).ready")
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try? Data("ready".utf8).write(to: file, options: .atomic)
        }
        #endif
        completionHandler(content)
    }
}
