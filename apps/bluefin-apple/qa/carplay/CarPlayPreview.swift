#if !targetEnvironment(simulator)
#error("CarPlayPreview is for iOS Simulator only.")
#endif

import CarPlay
import SwiftUI

@main struct CarPlayPreview: App {
    var body: some Scene {
        WindowGroup { LibraryPreview() }
    }
}

/// Only the SwiftUI renderer and these sample leaves are specific to the preview.
@MainActor @Observable private final class SampleLibrary {
    typealias Templates = CarPlayMusicTemplates
    private let songs = ["Breakwater", "Sea Glass", "Low Tide", "Sea Glass", "First Light"]
    private(set) var queue: [String] = []
    private(set) var position = 1
    private(set) var tabs: [CPListTemplate] = []
    var tab = 2
    var path: [CPListTemplate] = []
    var signedIn = true { didSet { reload() } }
    var appleConnected = true { didSet { reload() } }

    init() {
        queue = songs
        reload()
    }

    private func reload() {
        path = []
        let library = Templates.library(.bluefin(signedIn: signedIn, appleConnected: appleConnected)) {
            [weak self] in self?.open($0)
        }
        tabs = signedIn ? Templates.tabs(
            home: tracks("Home", songs), favorites: tracks("Favorites", ["Low Tide", "First Light"]),
            library: library, radio: tracks("Radio", ["Coastal FM", "Night Radio"])
        ) : [library]
        tab = signedIn ? 2 : 0
    }

    private func open(_ destination: Templates.Destination) {
        let title = destination.rawValue
        switch destination {
        case .appleMusic where appleConnected:
            path.append(Templates.library(.appleMusic) { [weak self] in self?.open($0) })
        case .appleMusic:
            let hint = CPListItem(text: "Connect Apple Music", detailText: "Use Music services in Bluefin on your iPhone.")
            hint.isEnabled = false
            path.append(CPListTemplate(title: title, sections: [CPListSection(items: [hint])]))
        case .songs: path.append(tracks(title, songs))
        case .downloads: path.append(tracks(title, ["Breakwater", "Low Tide"]))
        case .artists, .playlists, .albums:
            let name = destination == .artists ? "The Soundings" : destination == .albums ? "Estuary" : "Coast Drive"
            let row = CPListItem(text: name, detailText: nil)
            row.accessoryType = .disclosureIndicator
            row.handler = { [weak self] _, complete in
                defer { complete() }
                guard let self else { return }
                if destination == .artists { self.open(.albums) }
                else { self.path.append(self.tracks(name, self.songs)) }
            }
            path.append(CPListTemplate(title: title, sections: [CPListSection(items: [row])]))
        }
    }

    private func tracks(_ title: String, _ tracks: [String]) -> CPListTemplate {
        let rows = tracks.enumerated().map { index, track in
            let row = CPListItem(text: track, detailText: title == "Radio" ? "Sample station" : "The Soundings")
            row.handler = { [weak self] _, complete in
                defer { complete() }
                guard let self else { return }
                self.queue = tracks
                self.position = index
                self.showQueue()
            }
            return row
        }
        return CPListTemplate(title: title, sections: [CPListSection(items: rows)])
    }

    func showQueue() {
        path.append(Templates.playingNext(queue, current: position, identity: { $0 }, label: { ($0, nil) }) {
            [weak self] resolve, complete in
            defer { complete() }
            guard let self, let index = resolve(self.queue) else { return }
            self.position = index
            self.path.removeLast()
        })
    }
}

private struct LibraryPreview: View {
    @State private var sample = SampleLibrary()

    var body: some View {
        @Bindable var sample = sample
        NavigationStack(path: $sample.path) {
            TabView(selection: $sample.tab) {
                ForEach(sample.tabs.indices, id: \.self) { index in
                    let tab = sample.tabs[index]
                    page(tab).tag(index).tabItem {
                        if let icon = tab.tabImage { Image(uiImage: icon) }
                        Text(tab.tabTitle ?? "Library")
                    }
                }
            }
            .navigationTitle(sample.tabs[sample.tab].title ?? "Library")
            .navigationDestination(for: CPListTemplate.self) { list in
                page(list).navigationTitle(list.title ?? "")
            }
            .toolbar {
                Menu("Sample accounts", systemImage: "person.crop.circle") {
                    Toggle("Bluefin signed in", isOn: $sample.signedIn)
                    Toggle("Apple Music connected", isOn: $sample.appleConnected)
                }
            }
        }
    }

    private func page(_ template: CPListTemplate) -> some View {
        let items = template.sections.flatMap(\.items).compactMap { $0 as? CPListItem }
        return List {
            Section {
                ForEach(items, id: \.self) { item in
                    Button {
                        item.handler?(item) {}
                    } label: {
                        HStack(spacing: 14) {
                            if let icon = item.image { Image(uiImage: icon).frame(width: 26).foregroundStyle(.tint) }
                            VStack(alignment: .leading, spacing: 3) {
                                Text(item.text ?? "")
                                if let detail = item.detailText { Text(detail).font(.subheadline).foregroundStyle(Color.secondary) }
                            }
                            Spacer()
                            if item.isPlaying { Image(systemName: "waveform").foregroundStyle(.tint) }
                            if item.accessoryType == .disclosureIndicator {
                                Image(systemName: "chevron.right").font(.footnote.bold()).foregroundStyle(.tertiary)
                            }
                        }.padding(.vertical, 5).contentShape(Rectangle())
                    }.buttonStyle(.plain).disabled(!item.isEnabled)
                }
            } header: {
                Text("CarPlay preview · Samples only · No audio")
            }
            if template.title != "Playing Next" {
                Button(action: sample.showQueue) {
                    HStack {
                        Label("Playing Next", systemImage: "list.bullet")
                        Spacer()
                        Text("\(sample.queue[sample.position]) · \(sample.position + 1) of \(sample.queue.count)")
                            .font(.subheadline).foregroundStyle(Color.secondary)
                    }
                }
            }
        }
    }
}
