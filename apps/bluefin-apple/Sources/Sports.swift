import SwiftUI

struct SportsHomeSection: View {
    @ObservedObject var sports: SportsStore
    var body: some View {
        if let feed = sports.feed {
            TimelineView(.periodic(from: .now, by: 60)) { timeline in
                let options = SportsSchedule.broadcasts(feed, now: timeline.date)
                if !options.isEmpty {
                    VStack(alignment: .leading, spacing: 12) {
                        HStack {
                            Text("Sports").font(.title2.bold()).accessibilityAddTraits(.isHeader)
                            Spacer()
                            NavigationLink("See all", destination: SportsDashboard(sports: sports).bluefinBackNavigation())
                                .bluefinActionStyle()
                        }.padding(.horizontal, 24)
                        ScrollView(.horizontal, showsIndicators: false) {
                            LazyHStack(alignment: .top, spacing: 24) {
                                ForEach(options.prefix(8)) { option in
                                    SportsWatchButton(option: option) {
                                        SportsHomeCard(option: option, now: timeline.date)
                                    }.bluefinMediaCardStyle()
                                }
                            }.padding(.horizontal, 24).padding(.vertical, 16)
                        }
                    }
                }
            }
        }
    }
}

private struct SportsHomeCard: View {
    let option: SportsOption
    let now: Date
    @Environment(\.timeZone) private var timeZone
    private var width: CGFloat {
        #if os(tvOS)
        490
        #else
        284
        #endif
    }
    var body: some View {
        let airing = option.isAiring(on: now)
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                if airing {
                    Label("On now", systemImage: "dot.radiowaves.left.and.right")
                } else if let date = option.scheduleDate {
                    Text(SportsSchedule.label(date, timeZone: timeZone))
                } else {
                    Text(option.broadcastLabel)
                }
                Spacer()
                if let league = option.event?.league_name { Text(league).foregroundStyle(.secondary) }
            }.font(.caption.bold()).lineLimit(1)
            Text(option.displayTitle).font(.headline).lineLimit(2)
            Label(airing ? "Watch " + (option.channel_name ?? "channel") : "Where to watch",
                  systemImage: airing ? "play.fill" : "tv")
                .font(.subheadline.weight(.medium)).lineLimit(1)
        }
        .padding(18).frame(width: width, alignment: .leading)
        .background(BluefinStyle.secondaryBackground, in: RoundedRectangle(cornerRadius: 16))
    }
}

/// Select can tune in only during the channel's scheduled broadcast window.
struct SportsWatchButton<Content: View>: View {
    let option: SportsOption
    @ViewBuilder let label: () -> Content
    @EnvironmentObject private var store: LibraryStore
    @State private var watching = false

    var body: some View {
        let context = store.accountContext
        Button {
            guard let id = option.channel_id, option.isAiring(on: Date()),
                  store.session != nil, !store.preview else { watching = true; return }
            Task {
                guard context == store.accountContext, !store.signingOut, store.session != nil else { return }
                guard option.isAiring(on: Date()) else { watching = true; return }
                await store.play(MediaItem(Id: id, Name: option.channel_name ?? "Live channel", Type: "TvChannel"))
            }
        } label: { label() }
        .disabled(store.startingPlayback)
        .contextMenu { Button("Where to watch") { watching = true } }
        .accessibilityAction(named: "Where to watch") { watching = true }
        .sheet(isPresented: $watching) { SportsWatchSheet(option: option).environmentObject(store) }
        .onChange(of: store.accountContext) { _ in watching = false }
    }
}

struct SportsBroadcastRow: View {
    let option: SportsOption
    @EnvironmentObject private var store: LibraryStore
    @State private var watching = false
    @Environment(\.timeZone) private var timeZone
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text(option.broadcastLabel).font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                if let league = option.event?.league_name { Text(league).font(.caption).foregroundStyle(.secondary) }
            }
            if let competitors = option.event?.competitors, !competitors.isEmpty {
                ForEach(competitors) { team in
                    HStack(spacing: 12) {
                        SportsTeamLogo(team: team).frame(width: 32, height: 32)
                        VStack(alignment: .leading, spacing: 3) {
                            Text(team.short_name ?? team.name).font(.headline)
                            if let record = team.record, !record.isEmpty { Text(record).font(.caption).foregroundStyle(.secondary) }
                        }
                        Spacer()
                        if option.showsScores, let score = team.score, !score.isEmpty { Text(score).font(.title2.weight(.semibold).monospacedDigit()) }
                    }.accessibilityElement(children: .combine)
                }
                if let detail = option.event?.detail, !detail.isEmpty { Text(detail).font(.caption).foregroundStyle(.secondary) }
            } else { Text(option.displayTitle).font(.headline) }
            if let broadcasters = option.event?.broadcasters, !broadcasters.isEmpty {
                Label(broadcasters.joined(separator: ", "), systemImage: "tv").font(.caption).foregroundStyle(.secondary)
            }
            if let date = option.scheduleDate {
                Text(SportsSchedule.label(date, timeZone: timeZone)).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
            }
            Button { watching = true } label: { Label("Where to watch", systemImage: "tv") }.buttonStyle(.bordered)
            if let channel = option.channel_name { Text(channel).font(.subheadline).foregroundStyle(.secondary) }
            if let status = option.recording_status { Text(status).font(.caption).foregroundStyle(.secondary) }
            if option.canOpenChannel, let id = option.channel_id {
                MediaNavigationLink(destination: .channel(MediaItem(Id: id, Name: option.channel_name ?? "Live channel", Type: "TvChannel"))) {
                    Label(option.kind == "UPCOMING" ? "View channel and schedule" : "Open channel", systemImage: "tv")
                }.buttonStyle(.bordered)
            } else if option.kind == "RECORDING" {
                NavigationLink(destination: DetailView(item: MediaItem(Id: option.item_id, Name: option.displayTitle, Type: "Recording"))) { Label("Open recording", systemImage: "play.rectangle") }.buttonStyle(.bordered)
            }
        }.sheet(isPresented: $watching) { SportsWatchSheet(option: option).environmentObject(store) }
        .padding(18).frame(maxWidth: .infinity, alignment: .leading).background(BluefinStyle.secondaryBackground, in: RoundedRectangle(cornerRadius: 16))
    }
}

private struct SportsTeamLogo: View {
    let team: SportsOption.Competitor
    private var url: URL? {
        guard let raw = team.logo, raw.count <= 1024, let p = URLComponents(string: raw),
              p.scheme == "https", p.host == "a.espncdn.com", p.user == nil,
              p.password == nil, p.port == nil, p.fragment == nil, p.query == nil else { return nil }
        return p.url
    }
    var body: some View {
        AsyncImage(url: url) { image in image.resizable().scaledToFit() } placeholder: {
            Text(String((team.abbreviation ?? team.name).prefix(3))).font(.caption2.bold())
                .frame(maxWidth: .infinity, maxHeight: .infinity).background(.secondary.opacity(0.1), in: Circle())
        }.accessibilityHidden(true)
    }
}
