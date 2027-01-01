import Foundation
import SwiftUI
import CoreGraphics

@MainActor final class FreeBookReaderModel: ObservableObject {
    @Published private(set) var text: [NativeBookSection]?
    @Published private(set) var pageImage: CGImage?
    @Published private(set) var pageNumber = 0
    @Published private(set) var pageCount = 0
    @Published private(set) var loading = false
    @Published private(set) var failure: String?
    private var pdf: CGPDFDocument?
    private var generation = UUID()
    private var resource: FreeLibraryResourceRequest?
    private let maximumBytes = 8 * 1024 * 1024

    func load(_ item: FreeLibraryItem, configuration: FreeLibraryConfiguration,
              preferences: UserDefaults = .standard) async {
        cancel()
        let token = generation
        text = nil; pdf = nil; pageImage = nil; pageCount = 0; pageNumber = 0
        failure = nil; loading = true
        defer { if generation == token { loading = false } }
        do {
            let (plan, current) = try await FreeLibraryAPI.preparePlayback(item, action: "read", preferences: preferences)
            guard current == configuration else { throw CancellationError() }
            let mime = (plan.mimeType ?? "").lowercased()
            guard ["text/plain", "application/pdf"].contains(mime),
                  FreeLibraryItem.webURL(plan.streamUrl) != nil else {
                throw BluefinError.message("This book opens at its original publisher.")
            }
            guard generation == token else { throw CancellationError() }
            let connection = FreeLibraryResourceRequest()
            resource = connection
            defer {
                connection.cancel()
                if generation == token { resource = nil }
            }
            let data = try await connection.load(plan, allowedTypes: ["text/plain", "application/pdf"],
                                                 maximumBytes: maximumBytes)
            try Task.checkCancellation()
            guard generation == token, configuration == FreeLibraryPreferences.current(in: preferences) else { throw CancellationError() }
            if mime == "text/plain" {
                guard let content = String(data: data, encoding: .utf8), content.count <= 2_000_000,
                      !content.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                    throw BluefinError.message("This text needs the publisher's reader.")
                }
                let sections = try await layout(content)
                guard generation == token, configuration == FreeLibraryPreferences.current(in: preferences) else { throw CancellationError() }
                text = sections
            } else {
                guard let provider = CGDataProvider(data: data as CFData), let document = CGPDFDocument(provider),
                      !document.isEncrypted, (1...2000).contains(document.numberOfPages) else {
                    throw BluefinError.message("This PDF needs the publisher's reader.")
                }
                pdf = document; pageCount = document.numberOfPages
                let key = NativeBookProgress.key(scope: item.sourceId, item: item.id, kind: "pdf")
                showPage(NativeBookProgress.position(key: key, count: pageCount) + 1)
            }
        } catch {
            if generation == token && !Task.isCancelled {
                failure = error.localizedDescription
            }
        }
    }
    private func layout(_ content: String) async throws -> [NativeBookSection] {
        let work = Task.detached(priority: .userInitiated) { NativeBookSection.split(content) }
        let sections = await withTaskCancellationHandler(operation: { await work.value },
                                                        onCancel: { work.cancel() })
        try Task.checkCancellation()
        return sections
    }

    /// Read the selected account-authorized file directly, never through AVPlayer.
    func loadPersonal(_ item: MediaItem, store: LibraryStore) async {
        cancel()
        let token = generation
        let account = store.accountContext
        loading = true
        failure = nil
        defer { if generation == token { loading = false } }
        do {
            guard let session = store.session, item.Type == "Book", !item.isContainer else {
                throw BluefinError.message("Connect your library and select a book to read.")
            }
            let scope = OfflineLibrary.identity(session)
            let file: PersonalBookFile = try await store.authenticated("readPersonalBook", fields: ["itemId": item.Id])
            try Task.checkCancellation()
            guard generation == token, store.accountContext == account else { throw CancellationError() }
            let data = try file.content(for: item)
            if file.mimeType == "text/plain" {
                guard let content = String(data: data, encoding: .utf8) else {
                    throw BluefinError.message("The book is not UTF-8 text.")
                }
                let sections = try await layout(content)
                guard generation == token, store.accountContext == account else { throw CancellationError() }
                text = sections
            } else {
                guard let provider = CGDataProvider(data: data as CFData), let document = CGPDFDocument(provider),
                      !document.isEncrypted, (1...2000).contains(document.numberOfPages) else {
                    throw BluefinError.message("This PDF needs an external reader.")
                }
                pdf = document; pageCount = document.numberOfPages
                let key = NativeBookProgress.key(scope: scope, item: item.Id, kind: "pdf")
                showPage(NativeBookProgress.position(key: key, count: pageCount) + 1)
            }
        } catch {
            if generation == token && !Task.isCancelled { failure = error.localizedDescription }
        }
    }
    func showPage(_ number: Int) {
        guard let document = pdf, (1...document.numberOfPages).contains(number),
              let page = document.page(at: number) else { return }
        let box = page.getBoxRect(.cropBox)
        guard box.width.isFinite, box.height.isFinite, box.width > 0, box.height > 0 else { return }
        let scale = min(1600 / box.width, 2200 / box.height)
        let width = max(1, Int(box.width * scale)), height = max(1, Int(box.height * scale))
        guard let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
            bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
            failure = "This PDF page could not be drawn."; return
        }
        context.setFillColor(CGColor(red: 204.0 / 255, green: 208.0 / 255, blue: 211.0 / 255, alpha: 1))
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        context.concatenate(page.getDrawingTransform(.cropBox, rect: CGRect(x: 0, y: 0, width: width, height: height), rotate: 0, preserveAspectRatio: true))
        context.drawPDFPage(page)
        pageImage = context.makeImage(); pageNumber = number
    }
    func cancel() {
        generation = UUID(); resource?.cancel(); resource = nil; loading = false
        text = nil; pdf = nil; pageImage = nil; pageNumber = 0; pageCount = 0
    }
}

struct FreeBookReader: View {
    let item: FreeLibraryItem
    @StateObject private var model = FreeBookReaderModel()
    @AppStorage(FreeLibraryPreferences.enabledKey) private var enabled = FreeLibraryPreferences.initialEnabled()
    @AppStorage(FreeLibraryPreferences.choicesKey) private var choices = "{}"
    @AppStorage(FreeLibraryPreferences.removedKey) private var removed = "[]"
    @AppStorage(ExternalLibraryPreferences.key) private var sources = "[]"
    @AppStorage("publicCatalogCountry") private var country = PublicCatalogRegion.initial
    @AppStorage(PreloadedSample.removedPreference) private var legacyRemoved = ""
    private var configuration: FreeLibraryConfiguration {
        .init(enabled: enabled, choices: choices,
              country: PublicCatalogRegion.codes.contains(country) ? country : "unselected",
              removed: removed, legacyRemoved: legacyRemoved, customSources: sources)
    }
    var body: some View {
        Group {
            if let text = model.text {
                NativeBookText(sections: text, title: item.title, creator: item.creator,
                    attribution: item.attribution,
                    progressKey: NativeBookProgress.key(scope: item.sourceId, item: item.id, kind: "text"))
                    .accessibilityIdentifier("publicBookText")
            } else if let page = model.pageImage {
                VStack(spacing: 16) {
                    Image(decorative: page, scale: 1).resizable().scaledToFit()
                        .accessibilityLabel("Book page " + String(model.pageNumber))
                    HStack(spacing: 24) {
                        Button { model.showPage(model.pageNumber - 1) } label: { Label("Previous", systemImage: "chevron.left") }
                            .disabled(model.pageNumber <= 1)
                        Text("\(model.pageNumber) of \(model.pageCount)").monospacedDigit()
                        Button { model.showPage(model.pageNumber + 1) } label: { Label("Next", systemImage: "chevron.right") }
                            .disabled(model.pageNumber >= model.pageCount)
                    }
                }.padding(20).accessibilityIdentifier("publicBookPDF")
            } else if model.loading {
                ProgressView("Opening " + item.title)
            } else {
                VStack(spacing: 16) {
                    Text(model.failure ?? "This book is unavailable with the current source settings.")
                    Text(item.attribution).font(.footnote)
                    #if os(tvOS)
                    Text(item.sourceUrl).font(.footnote)
                    #else
                    if let url = FreeLibraryItem.webURL(item.sourceUrl) { Link("Open original source", destination: url) }
                    #endif
                }.padding(24)
            }
        }
        #if os(iOS)
        .toolbar(.hidden, for: .tabBar)
        #endif
        .onChange(of: model.pageNumber) { _, page in
            guard page > 0 else { return }
            UserDefaults.standard.set(page - 1,
                forKey: NativeBookProgress.key(scope: item.sourceId, item: item.id, kind: "pdf"))
        }
        .foregroundStyle(BluefinStyle.text)
        .navigationTitle(item.title).bluefinScreenSurface().bluefinBackNavigation()
        .task(id: configuration.taskKey) { await model.load(item, configuration: configuration) }
        .onDisappear { model.cancel() }
    }
}
