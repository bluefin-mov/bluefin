import SwiftUI

struct SportsHomeSection: View {
    @ObservedObject var sports: SportsStore
    @EnvironmentObject private var store: LibraryStore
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
                                    }.bluefinMediaCardStyle().id(option.id + store.accountContext.uuidString)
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
        let airing = option.canWatch(on: now)
        VStack(alignment: .leading, spacing: 12) {
            ZStack {
                if let teams = option.event?.competitors, !teams.isEmpty {
                    LinearGradient(colors: [BluefinStyle.brand.opacity(0.38), BluefinStyle.deepNavy],
                                   startPoint: .topLeading, endPoint: .bottomTrailing)
                    HStack(spacing: width * 0.046) {
                        ForEach(Array(teams.prefix(2).enumerated()), id: \.offset) { index, team in
                            if index == 1 { Text("VS").font(.headline.bold()).foregroundStyle(BluefinStyle.moonSilver.opacity(0.7)) }
                            SportsTeamLogo(team: team)
                                .frame(width: width * 0.228, height: width * 0.228)
                                .foregroundStyle(BluefinStyle.moonSilver)
                        }
                    }
                } else {
                    BroadcastArtwork(option: option)
                }
            }
            .frame(width: width - 36, height: width * 0.36)
            .clipShape(RoundedRectangle(cornerRadius: 12))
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
    @State private var accountContext: UUID?

    var body: some View {
        Button {
            let context = accountContext
            guard context == store.accountContext, !store.signingOut else { return }
            guard let id = option.channel_id, option.canWatch(on: Date()),
                  store.session != nil, !store.preview else { watching = true; return }
            Task {
                guard context == store.accountContext, !store.signingOut, store.session != nil, !store.preview else { return }
                guard option.canWatch(on: Date()) else { watching = true; return }
                await store.play(MediaItem(Id: id, Name: option.channel_name ?? "Live channel", Type: "TvChannel"))
            }
        } label: { label() }
        .disabled(store.startingPlayback)
        .contextMenu {
            Button("Where to watch") {
                guard accountContext == store.accountContext, !store.signingOut else { return }
                watching = true
            }
        }
        .accessibilityAction(named: "Where to watch") {
            guard accountContext == store.accountContext, !store.signingOut else { return }
            watching = true
        }
        .sheet(isPresented: $watching) {
            if accountContext == store.accountContext, !store.signingOut {
                SportsWatchSheet(option: option).environmentObject(store)
            }
        }
        .onAppear { accountContext = store.accountContext }
        .onChange(of: store.accountContext) { _ in watching = false; accountContext = nil }
        .onChange(of: store.signingOut) { if $0 { watching = false; accountContext = nil } }
    }
}

struct SportsBroadcastRow: View {
    let option: SportsOption
    @EnvironmentObject private var store: LibraryStore
    @State private var watching = false
    @State private var accountContext: UUID?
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
            Button {
                guard accountContext == store.accountContext, !store.signingOut else { return }
                watching = true
            } label: { Label("Where to watch", systemImage: "tv") }.buttonStyle(.bordered)
            if let channel = option.channel_name { Text(channel).font(.subheadline).foregroundStyle(.secondary) }
            if let status = option.recording_status { Text(status).font(.caption).foregroundStyle(.secondary) }
            if option.canOpenChannel, let id = option.channel_id,
               accountContext == store.accountContext, store.session != nil, !store.signingOut, !store.preview {
                NavigationLink(destination: LiveChannelView(
                    channel: MediaItem(Id: id, Name: option.channel_name ?? "Live channel", Type: "TvChannel"),
                    sportsListing: option)) {
                    Label(option.kind == "UPCOMING" ? "View channel and schedule" : "Open channel", systemImage: "tv")
                }.buttonStyle(.bordered)
            } else if option.kind == "RECORDING" {
                NavigationLink(destination: DetailView(item: MediaItem(Id: option.item_id, Name: option.displayTitle, Type: "Recording"))) { Label("Open recording", systemImage: "play.rectangle") }.buttonStyle(.bordered)
            }
        }.sheet(isPresented: $watching) { SportsWatchSheet(option: option).environmentObject(store) }
        .onAppear { accountContext = store.accountContext }
        .onChange(of: store.accountContext) { _ in watching = false; accountContext = nil }
        .onChange(of: store.signingOut) { if $0 { watching = false; accountContext = nil } }
        .padding(18).frame(maxWidth: .infinity, alignment: .leading).background(BluefinStyle.secondaryBackground, in: RoundedRectangle(cornerRadius: 16))
    }
}

private struct SportsTeamLogo: View {
    let team: SportsOption.Competitor
    @EnvironmentObject private var store: LibraryStore
    @State private var logo: UIImage?
    private var url: URL? { SportsLogoResource.publicURL(team.logo) }
    var body: some View {
        Group {
            if let logo { Image(uiImage: logo).resizable().scaledToFit() }
            else if let url {
                AsyncImage(url: url) { image in image.resizable().scaledToFit() } placeholder: { initials }
            } else { initials }
        }.task(id: "\(store.accountContext)|\(team.logo ?? "")") {
            logo = nil
            guard let session = store.session, SportsLogoResource.hash(team.logo) != nil else { return }
            let result = await Artwork.nativeSportsLogo(resource: team.logo, session: session)
            if !Task.isCancelled { logo = result }
        }.accessibilityHidden(true)
    }
    private var initials: some View {
        Group {
            Text(String((team.abbreviation ?? team.name).prefix(3))).font(.caption2.bold())
                .frame(maxWidth: .infinity, maxHeight: .infinity).background(.secondary.opacity(0.1), in: Circle())
        }.accessibilityHidden(true)
    }
}


enum BroadcastSymbol {
    static func name(_ title: String) -> String {
        let text = " " + title.lowercased().split { !$0.isLetter && !$0.isNumber }.joined(separator: " ") + " "
        let sports = [
            ("basketball.fill", ["basketball", "nba", "wnba", "hoop", "hoops", "march madness"]),
            ("suit.spade.fill", ["poker", "wpt", "holdem", "blackjack"]),
            ("soccerball", ["soccer", "fifa", "epl", "mls", "premier league", "uefa"]),
            ("football.fill", ["football", "nfl", "fantasy life", "gridiron", "super bowl"]),
            ("baseball.fill", ["baseball", "mlb", "softball"]),
            ("hockey.puck.fill", ["hockey", "nhl"]), ("tennisball.fill", ["tennis", "wimbledon"]),
            ("flag.checkered", ["racing", "nascar", "formula", "indycar", "f1"]),
            ("figure.golf", ["golf", "pga"]), ("figure.boxing", ["boxing", "ufc", "mma"]),
            ("volleyball.fill", ["volleyball"]), ("figure.cricket", ["cricket"]),
            ("figure.rugby", ["rugby"]), ("bicycle", ["cycling"]), ("figure.skiing.downhill", ["skiing"])
        ]
        return sports.first { _, words in words.contains { text.contains(" " + $0 + " ") } }?.0 ?? "sportscourt"
    }
}

private struct BroadcastArtwork: View {
    let option: SportsOption
    @EnvironmentObject private var store: LibraryStore
    @State private var art: UIImage?
    @State private var channel = false
    @State private var resolved = false
    var body: some View {
        ZStack {
            LinearGradient(colors: [BluefinStyle.brand.opacity(0.45), BluefinStyle.deepNavy],
                           startPoint: .topTrailing, endPoint: .bottomLeading)
            if let art {
                if channel { Image(uiImage: art).resizable().scaledToFit().padding(15) }
                else { Color.clear.overlay(Image(uiImage: art).resizable().scaledToFill()).clipped() }
            } else if resolved {
                let symbol = BroadcastSymbol.name([option.displayTitle, option.channel_name ?? ""].joined(separator: " "))
                Image(systemName: UIImage(systemName: symbol) != nil ? symbol : "sportscourt")
                    .resizable().scaledToFit().padding(28).foregroundStyle(BluefinStyle.moonSilver)
            }
        }.accessibilityHidden(true)
        .task(id: "\(store.accountContext)|\(option.id)|\(option.channel_id ?? "")") {
            art = nil; resolved = false
            defer { if !Task.isCancelled { resolved = true } }
            guard let session = store.session else { return }
            for (id, type) in [(option.item_id, "Program"), (option.channel_id ?? "", "TvChannel")] where !id.isEmpty {
                let result = await Artwork.nativeImage(for: MediaItem(Id: id, Type: type), session: session,
                                                       backdrop: type == "Program", thumbnailWidth: 640)
                guard !Task.isCancelled else { return }
                if let result { channel = type == "TvChannel"; art = result; return }
            }
        }
    }
}
