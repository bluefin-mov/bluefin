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
    private var pdf: NativeBookDocument?
    private var turn: Task<Void, Never>?
    private var generation = UUID()
    private var resource: FreeLibraryResourceRequest?
    private let maximumBytes = 8 * 1024 * 1024

    func load(_ item: FreeLibraryItem, configuration: FreeLibraryConfiguration,
              preferences: UserDefaults = .standard) async {
        cancel()
        let token = generation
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
            let key = NativeBookProgress.key(scope: item.sourceId, item: item.id, kind: "pdf")
            try await prepare(mime == "text/plain" ? .publicText(data) : .publicPDF(data),
                              key: key, token: token) {
                configuration == FreeLibraryPreferences.current(in: preferences)
            }
        } catch {
            if generation == token && !Task.isCancelled {
                failure = error.localizedDescription
            }
        }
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
            let key = NativeBookProgress.key(scope: scope, item: item.Id, kind: "pdf")
            try await prepare(.personal(file, selected: item), key: key, token: token) {
                store.accountContext == account
            }
        } catch {
            if generation == token && !Task.isCancelled { failure = error.localizedDescription }
        }
    }
    private func prepare(_ file: NativeBookDocument.Source, key: String, token: UUID,
                         authorized: () -> Bool) async throws {
        let document = NativeBookDocument()
        let first = try await document.open(file, saved: UserDefaults.standard.integer(forKey: key))
        try Task.checkCancellation()
        guard generation == token, authorized() else { throw CancellationError() }
        switch first {
        case .text(let blocks):
            text = blocks
        case let .pdf(image, number, count):
            pdf = document
            pageCount = count
            pageImage = image
            pageNumber = number
        }
    }

    func showPage(_ number: Int) {
        guard let pdf, !loading, (1...pageCount).contains(number), number != pageNumber else { return }
        let token = generation
        loading = true
        failure = nil
        turn = Task {
            defer {
                if generation == token { loading = false; turn = nil }
            }
            do {
                let image = try await pdf.render(number)
                guard !Task.isCancelled, generation == token else { return }
                pageImage = image
                pageNumber = number
            } catch {
                if generation == token && !Task.isCancelled { failure = error.localizedDescription }
            }
        }
    }
    func cancel() {
        turn?.cancel(); turn = nil
        generation = UUID(); resource?.cancel(); resource = nil; loading = false
        text = nil; pdf = nil; pageImage = nil; pageNumber = 0; pageCount = 0
    }
}

/// One owner for a book's Core Graphics handles. The main actor only
/// receives immutable pages or finite text blocks, never the mutable PDF.
actor NativeBookDocument {
    enum Source: Sendable {
        case publicText(Data), publicPDF(Data)
        case personal(PersonalBookFile, selected: MediaItem)
    }

    enum FirstPage: Sendable {
        case text([NativeBookSection])
        case pdf(CGImage, number: Int, count: Int)
    }

    private var pdf: CGPDFDocument?

    func open(_ source: Source, saved: Int) throws -> FirstPage {
        try Task.checkCancellation()
        let bytes: Data
        switch source {
        case .publicText(let data):
            return try text(data)
        case .publicPDF(let data):
            bytes = data
        case .personal(let file, let item):
            let content = try file.content(for: item)
            switch content {
            case .text(let string):
                return try split(string)
            case .pdf(let data):
                bytes = data
            }
        }
        guard let provider = CGDataProvider(data: bytes as CFData), let document = CGPDFDocument(provider),
              !document.isEncrypted, (1...2000).contains(document.numberOfPages) else {
            throw BluefinError.message("This PDF cannot be opened in Bluefin.")
        }
        pdf = document
        let page = min(max(saved, 0), document.numberOfPages - 1) + 1
        return try .pdf(render(page), number: page, count: document.numberOfPages)
    }

    private func text(_ bytes: Data) throws -> FirstPage {
        guard let content = String(data: bytes, encoding: .utf8), content.count <= 2_000_000,
              !content.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw BluefinError.message("This text needs the publisher's reader.")
        }
        return try split(content)
    }

    private func split(_ content: String) throws -> FirstPage {
        try Task.checkCancellation()
        let sections = NativeBookSection.split(content)
        try Task.checkCancellation()
        return .text(sections)
    }

    func render(_ number: Int) throws -> CGImage {
        try Task.checkCancellation()
        guard let pdf, (1...pdf.numberOfPages).contains(number), let page = pdf.page(at: number) else {
            throw BluefinError.message("This page is unavailable.")
        }
        let box = page.getBoxRect(.cropBox)
        let rotated = page.rotationAngle % 180 != 0
        let w = rotated ? box.height : box.width
        let h = rotated ? box.width : box.height
        let scale = min(1600 / w, 2200 / h)
        guard w.isFinite, h.isFinite, w > 0, h > 0, scale.isFinite, scale > 0,
              box.origin.x.isFinite, box.origin.y.isFinite else {
            throw BluefinError.message("This page has an invalid size.")
        }
        let width = max(1, Int(w * scale)), height = max(1, Int(h * scale))
        guard let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
            bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
            throw BluefinError.message("This PDF page could not be drawn.")
        }
        context.setFillColor(CGColor(red: 204.0 / 255, green: 208.0 / 255, blue: 211.0 / 255, alpha: 1))
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        context.concatenate(page.getDrawingTransform(.cropBox, rect: CGRect(x: 0, y: 0, width: width, height: height), rotate: 0, preserveAspectRatio: true))
        context.drawPDFPage(page)
        try Task.checkCancellation()
        guard let image = context.makeImage() else { throw BluefinError.message("This page could not be drawn.") }
        return image
    }
}

struct NativeBookPage: View {
    @ObservedObject var model: FreeBookReaderModel
    let image: CGImage
    var body: some View {
        VStack(spacing: 8) {
            Image(decorative: image, scale: 1).resizable().scaledToFit()
                .accessibilityLabel("Book page " + String(model.pageNumber))
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            if let failure = model.failure { Text(failure).font(.footnote) }
            HStack(spacing: 12) {
                Button { model.showPage(model.pageNumber - 1) } label: {
                    Label("Previous", systemImage: "chevron.left").frame(minWidth: 44, minHeight: 44)
                }.disabled(model.loading || model.pageNumber <= 1)
                Text("\(model.pageNumber) of \(model.pageCount)").monospacedDigit().lineLimit(1).minimumScaleFactor(0.7)
                Button { model.showPage(model.pageNumber + 1) } label: {
                    Label("Next", systemImage: "chevron.right").frame(minWidth: 44, minHeight: 44)
                }.disabled(model.loading || model.pageNumber >= model.pageCount)
            }
            .labelStyle(.iconOnly)
            .padding(.horizontal, 8)
            .modifier(BluefinGlassSurface())
        }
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
                NativeBookPage(model: model, image: page).accessibilityIdentifier("publicBookPDF")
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
