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
        if let directory = TopShelfSnapshot.directory,
           let children = try? FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil) {
            for file in children where UUID(uuidString: file.lastPathComponent).map({ $0 != snapshot.generation }) == true {
                try? FileManager.default.removeItem(at: file)
            }
        }
        #endif
        let items = snapshot.cards.compactMap { card -> TVTopShelfCarouselItem? in
            guard let image = snapshot.imageURL(for: card),
                  let url = snapshot.launchURL(for: card) else { return nil }
            let item = TVTopShelfCarouselItem(identifier: card.id)
            item.title = card.title
            item.contextTitle = card.context ?? "Recently added"
            item.expirationDate = snapshot.expires
            item.setImageURL(image, for: .screenScale1x)
            item.setImageURL(image, for: .screenScale2x)
            item.previewVideoURL = snapshot.previewURL(for: card)
            item.displayAction = TVTopShelfAction(url: url)
            if card.playable == true, let action = snapshot.launchURL(for: card, play: true) {
                item.playAction = TVTopShelfAction(url: action)
            }
            return item
        }
        completionHandler(items.isEmpty ? nil : TVTopShelfCarouselContent(style: .actions, items: items))
    }
}
