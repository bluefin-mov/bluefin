import Foundation
import SwiftUI
import CryptoKit

/// One bounded layout unit. Never hand an entire novel to SwiftUI's Text renderer.
struct NativeBookSection: Identifiable, Equatable, Sendable {
    let id: Int
    let text: String

    static func split(_ text: String, maximumCharacters: Int = 1024) -> [Self] {
        precondition(maximumCharacters > 0)
        var sections: [Self] = []
        var start = text.startIndex
        while start < text.endIndex {
            if Task.isCancelled { return [] }
            var end = text.index(start, offsetBy: maximumCharacters, limitedBy: text.endIndex) ?? text.endIndex
            // Bound short lines as well as long paragraphs, including CRLF.
            var lines = 0
            var boundary: String.Index?
            for index in text[start..<end].indices where text[index].isNewline {
                lines += 1
                boundary = text.index(after: index)
                if lines == 32 { break }
            }
            if lines == 32 || end < text.endIndex, let boundary { end = boundary }
            sections.append(Self(id: sections.count, text: String(text[start..<end])))
            start = end
        }
        return sections
    }
}

/// Only a position is persisted, never book content, credentials or server addresses.
enum NativeBookProgress {
    static func key(scope: String, item: String, kind: String) -> String {
        let bytes = Data("bluefin-reader-v1\n\(scope.utf8.count):\(scope)\n\(item.utf8.count):\(item)\n\(kind)".utf8)
        return "nativeBookPosition." + SHA256.hash(data: bytes).map { String(format: "%02x", $0) }.joined()
    }
    static func position(key: String, count: Int, defaults: UserDefaults = .standard) -> Int {
        min(max(0, defaults.integer(forKey: key)), max(0, count - 1))
    }
}

/// Lazy, finite text blocks avoid the overlarge backing surface of a single book-sized Text.
struct NativeBookText: View {
    let sections: [NativeBookSection]
    let title: String
    let creator: String
    let attribution: String
    let progressKey: String
    @State private var position: Int?
    @State private var ready = false

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                Text(title).font(.largeTitle.bold()).padding(.bottom, 20)
                if !creator.isEmpty { Text(creator).font(.headline).padding(.bottom, 20) }
                ForEach(sections) { section in
                    Text(verbatim: section.text).font(.body).lineSpacing(7)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .id(section.id)
                }
                if !attribution.isEmpty { Text(attribution).font(.footnote).padding(.top, 20) }
            }
            .scrollTargetLayout()
            .frame(maxWidth: 780, alignment: .leading)
            .frame(maxWidth: .infinity).padding(24)
        }
        .scrollPosition(id: $position, anchor: .top)
        .task(id: progressKey) {
            let saved = NativeBookProgress.position(key: progressKey, count: sections.count)
            if saved > 0 { position = saved }
            ready = true
        }
        .onDisappear {
            if ready, let position { UserDefaults.standard.set(position, forKey: progressKey) }
        }
    }
}
