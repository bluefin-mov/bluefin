import Foundation
import SwiftUI

struct PersonalBookFile: Decodable {
    let itemId: String
    let mimeType: String
    let bytes: String

    func content(for item: MediaItem) throws -> Data {
        guard item.Type == "Book", !item.isContainer,
              MediaItem.matchesID(itemId, item.Id),
              ["text/plain", "application/pdf"].contains(mimeType),
              bytes.utf8.count <= 6_990_508,
              let data = Data(base64Encoded: bytes), !data.isEmpty,
              data.count <= 5 * 1024 * 1024 else {
            throw BluefinError.message("The library did not return the selected readable book.")
        }
        if mimeType == "application/pdf" {
            guard data.starts(with: Data("%PDF-".utf8)) else {
                throw BluefinError.message("The library returned an invalid PDF.")
            }
        } else {
            guard let text = String(data: data, encoding: .utf8), text.count <= 2_000_000,
                  !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                  !data.starts(with: Data("%PDF-".utf8)) else {
                throw BluefinError.message("The library returned an invalid text book.")
            }
        }
        return data
    }
}

struct PersonalBookReader: View {
    let item: MediaItem
    @EnvironmentObject private var store: LibraryStore
    @StateObject private var model = FreeBookReaderModel()
    private var scope: String { store.session.map(OfflineLibrary.identity) ?? "disconnected" }
    private var textKey: String { NativeBookProgress.key(scope: scope, item: item.Id, kind: "text") }
    private var pdfKey: String { NativeBookProgress.key(scope: scope, item: item.Id, kind: "pdf") }

    var body: some View {
        Group {
            if let sections = model.text {
                NativeBookText(sections: sections, title: item.title, creator: "", attribution: "",
                    progressKey: textKey).accessibilityIdentifier("personalBookText")
            } else if let page = model.pageImage {
                VStack(spacing: 16) {
                    Image(decorative: page, scale: 1).resizable().scaledToFit()
                        .accessibilityLabel("Book page \(model.pageNumber)")
                    HStack(spacing: 24) {
                        Button { model.showPage(model.pageNumber - 1) } label: { Label("Previous", systemImage: "chevron.left") }
                            .disabled(model.pageNumber <= 1)
                        Text("\(model.pageNumber) of \(model.pageCount)").monospacedDigit()
                        Button { model.showPage(model.pageNumber + 1) } label: { Label("Next", systemImage: "chevron.right") }
                            .disabled(model.pageNumber >= model.pageCount)
                    }
                }.padding(20).accessibilityIdentifier("personalBookPDF")
            } else if model.loading {
                ProgressView("Opening " + item.title)
            } else {
                VStack(spacing: 16) {
                    Text(model.failure ?? "This book could not be opened.")
                    Button("Try again") { Task { await model.loadPersonal(item, store: store) } }
                }.padding(24)
            }
        }
        .foregroundStyle(BluefinStyle.text)
        .navigationTitle(item.title).bluefinScreenSurface().bluefinBackNavigation()
        #if os(iOS)
        .toolbar(.hidden, for: .tabBar)
        #endif
        .task(id: store.accountContext) { await model.loadPersonal(item, store: store) }
        .onChange(of: model.pageNumber) { _, page in
            if page > 0 { UserDefaults.standard.set(page - 1, forKey: pdfKey) }
        }
        .onDisappear { model.cancel() }
    }
}
