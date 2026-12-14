import SwiftUI

struct MediaRelationshipsSection: View {
    let item: MediaItem
    @EnvironmentObject private var store: LibraryStore
    @StateObject private var model = MediaRelationshipsModel()
    @State private var retry = UUID()
    private struct LoadKey: Hashable { let request: MediaRelationshipRequest; let retry: UUID }
    private var request: MediaRelationshipRequest {
        .init(itemID: item.Id, type: item.Type ?? "", account: store.accountContext)
    }

    var body: some View {
        Group {
            if ["Episode", "Season"].contains(item.Type ?? "") {
                VStack(alignment: .leading, spacing: 12) {
                    if model.request == request, let series = model.series {
                        MediaNavigationLink(destination: .detail(series)) {
                            Label("View series", systemImage: "tv")
                        }.buttonStyle(.bordered)
                            .accessibilityHint("Open all seasons and episodes of \(series.title)")
                            .accessibilityIdentifier("viewSeries")
                    } else if model.loading || model.request != request {
                        ProgressView("Finding series")
                    } else if let problem = model.seriesProblem {
                        MediaLoadingRow(message: problem, retry: { retry = UUID() })
                    } else {
                        Text("Series information is not available for this title.").font(.callout).foregroundStyle(.secondary)
                    }
                }
            } else if item.Type == "Movie" {
                movieRelationships
            }
        }
        .task(id: LoadKey(request: request, retry: retry)) { await load() }
        .onDisappear { model.cancel() }
    }

    private var movieRelationships: some View {
        VStack(alignment: .leading, spacing: 18) {
            if model.request == request {
                if !model.collections.isEmpty {
                    Text("Collections").font(.title2.bold()).accessibilityAddTraits(.isHeader)
                    ForEach(model.collections) { collection in
                        MediaNavigationLink(destination: .detail(collection)) {
                            Label(collection.title, systemImage: "rectangle.stack")
                        }.buttonStyle(.bordered)
                    }
                    if model.collectionTotal > model.collections.count {
                        MediaNavigationLink(destination: .related(title: "Collections",
                            list: .collections(item: item.Id))) { Text("All collections") }
                            .buttonStyle(.bordered)
                    }
                    if let first = model.collections.first {
                        RelatedMediaShelf(title: "Other films", browseTitle: first.title,
                            list: .collectionMovies(collection: first.Id, excluding: item.Id))
                    }
                }
                if let reference = model.franchise {
                    MediaNavigationLink(destination: .movieFranchise(reference, item)) {
                        Label(reference.title, systemImage: "film.stack")
                    }.buttonStyle(.bordered).accessibilityIdentifier("viewFilmSeries")
                    if model.collections.isEmpty {
                        RelatedMediaShelf(title: "Other films in your library", browseTitle: reference.title,
                            list: .franchiseMovies(collection: reference.collectionID, excluding: item.Id))
                    }
                }
                if let problem = model.collectionsProblem {
                    MediaLoadingRow(message: "Collections: \(problem)", retry: { retry = UUID() })
                }
                if let problem = model.franchiseProblem {
                    MediaLoadingRow(message: "Film series: \(problem)", retry: { retry = UUID() })
                }
            }
            if model.loading || model.request != request { ProgressView("Finding related films") }
        }
    }

    private func load() async {
        await model.load(request, api: store.mediaRelationshipsAPI)
    }
}

/// First-page shelf plus an explicit route to the full paged list.
struct RelatedMediaShelf: View {
    let title: String
    let browseTitle: String
    let list: RelatedMediaList
    var emptyMessage: String?
    @EnvironmentObject private var store: LibraryStore
    @State private var page: ItemPage?
    @State private var problem: String?
    @State private var retry = UUID()
    @State private var owner: UUID?
    private var identity: String { "\(list)|\(store.accountContext)|\(retry)" }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            if owner == store.accountContext, let page {
                if !page.Items.isEmpty {
                    MediaShelf(title: title, items: page.Items)
                    if (page.TotalRecordCount ?? page.Items.count) > page.Items.count {
                        MediaNavigationLink(destination: .related(title: browseTitle, list: list)) {
                            Text("View all \(title.lowercased())")
                        }.buttonStyle(.bordered)
                    }
                } else if let emptyMessage {
                    Text(emptyMessage).font(.callout).foregroundStyle(.secondary)
                }
            } else if let problem {
                MediaLoadingRow(message: problem, retry: { retry = UUID() })
            } else {
                ProgressView("Loading \(title.lowercased())")
            }
        }.task(id: identity) {
            page = nil; problem = nil; owner = nil
            let context = store.accountContext
            do {
                let loaded = try await store.relatedItems(list)
                try Task.checkCancellation()
                guard context == store.accountContext else { return }
                page = loaded; owner = context
            } catch is CancellationError {} catch {
                guard context == store.accountContext, !Task.isCancelled else { return }
                problem = error.localizedDescription
            }
        }
    }
}

/// Shared by phones, tablets and TV. Canonical endpoints retain aired order and specials.
struct SeriesContents: View {
    let parent: MediaItem
    @EnvironmentObject private var store: LibraryStore
    @State private var series: MediaItem?
    @State private var seasons: ItemPage?
    @State private var problem: String?
    @State private var owner: UUID?
    @State private var retry = UUID()
    private var identity: String { "\(parent.Id)|\(store.accountContext)|\(retry)" }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            if owner == store.accountContext, let series {
                if parent.Type == "Series", let seasons, !seasons.Items.isEmpty {
                    MediaShelf(title: "Seasons", items: seasons.Items)
                    if (seasons.TotalRecordCount ?? seasons.Items.count) > seasons.Items.count {
                        MediaNavigationLink(destination: .related(title: "\(series.title) · Seasons",
                            list: .seasons(series: series.Id))) { Text("All seasons") }.buttonStyle(.bordered)
                    }
                    MediaNavigationLink(destination: .related(title: "\(series.title) · Episodes",
                        list: .episodes(series: series.Id, season: nil))) {
                        Label("All episodes", systemImage: "list.bullet")
                    }.buttonStyle(.bordered)
                } else {
                    RelatedMediaShelf(title: "Episodes", browseTitle: parent.title,
                        list: .episodes(series: series.Id, season: parent.Type == "Season" ? parent.Id : nil),
                        emptyMessage: "No episodes are available to this account.")
                }
            } else if let problem {
                MediaLoadingRow(message: problem, retry: { retry = UUID() })
            } else {
                ProgressView("Loading series")
            }
        }.task(id: identity) {
            series = nil; seasons = nil; problem = nil; owner = nil
            let context = store.accountContext
            do {
                let canonical: MediaItem?
                if parent.Type == "Series" { canonical = parent }
                else { canonical = try await store.seriesRelationship(itemID: parent.Id).Series }
                guard let canonical else {
                    throw BluefinError.message("The series for this season is no longer available.")
                }
                let page: ItemPage?
                if parent.Type == "Series" { page = try await store.relatedItems(.seasons(series: canonical.Id)) }
                else { page = nil }
                try Task.checkCancellation()
                guard context == store.accountContext else { return }
                series = canonical; seasons = page; owner = context
            } catch is CancellationError {} catch {
                guard context == store.accountContext, !Task.isCancelled else { return }
                problem = error.localizedDescription
            }
        }
    }
}

struct MovieFranchiseView: View {
    let reference: MovieFranchiseReference
    let current: MediaItem
    @EnvironmentObject private var store: LibraryStore
    @StateObject private var model = MovieFranchiseModel()
    private var request: MovieFranchiseModel.Request {
        .init(reference: reference, account: store.accountContext, excludingTMDB: current.ProviderIds?["Tmdb"])
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 22) {
                Text(model.title ?? reference.title).font(.largeTitle.bold()).accessibilityAddTraits(.isHeader)
                RelatedMediaShelf(title: "In your library", browseTitle: model.title ?? reference.title,
                    list: .franchiseMovies(collection: reference.collectionID, excluding: current.Id),
                    emptyMessage: "No other films in this series are currently available in your library.")
                Text("All films in this series").font(.title2.bold()).accessibilityAddTraits(.isHeader)
                Text("Catalog titles open their library matches and available sources.").font(.callout).foregroundStyle(.secondary)
                if model.request == request {
                    ForEach(model.films, id: \.id) { film in
                        MediaNavigationLink(destination: .catalogMovie(film)) {
                            HStack(alignment: .top, spacing: 16) {
                                Image(systemName: "film").font(.title2)
                                VStack(alignment: .leading, spacing: 6) {
                                    Text(film.title).font(.headline)
                                    if let year = film.year { Text(String(year)).font(.subheadline) }
                                    Text("Catalog · Check availability").font(.caption).foregroundStyle(.secondary)
                                }
                                Spacer()
                                Image(systemName: "chevron.forward").accessibilityHidden(true)
                            }.frame(maxWidth: .infinity, alignment: .leading).padding(12)
                        }.buttonStyle(.bordered)
                    }
                    if let problem = model.problem {
                        MediaLoadingRow(message: problem, retry: { Task { await model.loadMore() } })
                    } else if model.nextStart != nil, !model.loading {
                        Button("More films") { Task { await model.loadMore() } }.buttonStyle(.bordered)
                    }
                }
                if model.loading || model.request != request { ProgressView("Loading film series") }
            }.padding(24)
        }
        .task(id: request) {
            let context = store.accountContext
            await model.load(request) { id, start, limit in
                guard context == store.accountContext else { throw CancellationError() }
                return try await store.franchiseFilms(collectionID: id, start: start, limit: limit)
            }
        }
        .onDisappear { model.cancel() }
    }
}
