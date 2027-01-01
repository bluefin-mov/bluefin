import Foundation

enum SportsScoreLeague: String, CaseIterable, Identifiable, Codable, Sendable {
    case nhl, nfl, nba, mlb, wnba, epl, mls
    var id: String { rawValue }
    var title: String { rawValue.uppercased() }
    var preferenceKey: String { "espn:" + rawValue }
    var sport: String {
        switch self {
        case .nfl: return "football"
        case .nhl: return "hockey"
        case .nba, .wnba: return "basketball"
        case .mlb: return "baseball"
        case .epl, .mls: return "soccer"
        }
    }
    func summaryURL(id: String) -> URL? {
        guard eventURL(id: id) != nil else { return nil }
        let path: String
        switch self {
        case .nfl: path = "football/nfl"
        case .nhl: path = "hockey/nhl"
        case .nba: path = "basketball/nba"
        case .wnba: path = "basketball/wnba"
        case .mlb: path = "baseball/mlb"
        case .epl: path = "soccer/eng.1"
        case .mls: path = "soccer/usa.1"
        }
        return URL(string: "https://site.api.espn.com/apis/site/v2/sports/\(path)/summary?event=\(id)")
    }
    func eventURL(id: String) -> URL? {
        guard (1...20).contains(id.utf8.count), id.utf8.allSatisfy({ (48...57).contains($0) }) else { return nil }
        let path = sport == "soccer" ? "soccer/match" : "\(rawValue)/game"
        return URL(string: "https://www.espn.com/\(path)/_/gameId/\(id)")
    }
    var standingsColumns: [(key: String, label: String)] {
        switch self {
        case .nhl: return [("gamesPlayed", "GP"), ("wins", "W"), ("losses", "L"), ("overtimeLosses", "OTL"), ("points", "PTS")]
        case .nfl: return [("wins", "W"), ("losses", "L"), ("ties", "T"), ("winPercent", "PCT")]
        case .epl, .mls: return [("gamesPlayed", "GP"), ("wins", "W"), ("ties", "D"), ("losses", "L"), ("points", "PTS")]
        case .nba, .wnba, .mlb: return [("wins", "W"), ("losses", "L"), ("winPercent", "PCT")]
        }
    }
}

struct SportsScoreTeam: Decodable, Identifiable, Sendable {
    let id: String
    let name: String
    let shortName: String?
    let abbreviation: String?
    let logo: String?
    let color: String?
    let score: String?
    let record: String?
    var displayName: String { shortName?.isEmpty == false ? shortName! : name }
    func preferenceKey(league: String) -> String { "espn:\(league):\(id)" }
    func isFollowed(league: String, preferences: SportsPreferences?) -> Bool {
        preferences?.teams.contains(preferenceKey(league: league)) == true || preferences?.teams.contains(id) == true
    }
}

struct SportsScoreEvent: Decodable, Identifiable, Sendable {
    struct Status: Decodable, Sendable {
        let state: String?
        let detail: String?
        let period: Int?
        let clock: String?
    }
    struct Statistic: Decodable, Sendable {
        let name: String
        let label: String
        let home: String?
        let away: String?
    }
    struct Play: Decodable, Identifiable, Equatable, Sendable {
        let id: String
        let text: String
        let period: Int?
        let clock: String?
        let homeScore: String?
        let awayScore: String?
        let scoring: Bool
        let teamId: String?
        var location: [Int]? = nil
        var surfacePoint: CGPoint? {
            guard let location, location.count == 2, location.allSatisfy({ (0...1000).contains($0) }) else { return nil }
            return CGPoint(x: CGFloat(location[0]) / 1000, y: CGFloat(location[1]) / 1000)
        }
    }
    let id: String
    let league: String
    let name: String
    let shortName: String?
    let date: String?
    let status: Status
    let home: SportsScoreTeam
    let away: SportsScoreTeam
    let venue: String?
    let broadcasts: [String]?
    let stats: [Statistic]?
    let plays: [Play]?
    func isFollowed(in preferences: SportsPreferences?) -> Bool {
        if let scoreLeague = SportsScoreLeague(rawValue: league),
           preferences?.leagues.contains(scoreLeague.preferenceKey) == true { return true }
        return home.isFollowed(league: league, preferences: preferences)
            || away.isFollowed(league: league, preferences: preferences)
    }
    var isLive: Bool { status.state == "in" }
    var isScheduled: Bool { status.state == "pre" }
    var dateValue: Date? { date.flatMap(SportsScoreDate.parse) }
    var statusLabel: String {
        if let detail = status.detail, !detail.isEmpty { return detail }
        switch status.state {
        case "in": return "Live"
        case "post": return "Final"
        case "pre": return "Scheduled"
        default: return "Game"
        }
    }
}

struct SportsScoreboard: Decodable, Sendable {
    let schema: Int
    let provider: String
    let fetchedAt: String
    let stale: Bool
    let league: String
    let events: [SportsScoreEvent]
}

struct SportsScorePlayer: Decodable, Identifiable, Sendable {
    let id: String
    let name: String
    let teamId: String
    let followKey: String

    func matches(_ event: SportsScoreEvent) -> Bool {
        !id.isEmpty && id.utf8.count <= 20 && id.utf8.allSatisfy { (48...57).contains($0) }
            && [event.home.id, event.away.id].contains(teamId)
            && followKey == "espn:\(event.league):\(id)"
    }
}

// Public provider reads and normalization are owned by the existing Rust core.
// Account fallback decisions remain in native stores; no account fields enter
// this request and no write operation can use this path.
enum PublicSportsScoreboard {
    static func fields(league: SportsScoreLeague, date: Date,
                       timeZone: TimeZone = .autoupdatingCurrent) -> [String: String] {
        ["league": league.rawValue, "date": SportsScoreDate.key(date, timeZone: timeZone)]
    }

    static func load(league: SportsScoreLeague, date: Date,
                     fetch: (@Sendable ([String: String]) async throws -> SportsScoreboard)? = nil) async throws -> SportsScoreboard {
        try Task.checkCancellation()
        let request = fields(league: league, date: date)
        let board: SportsScoreboard
        if let fetch {
            board = try await fetch(request)
        } else {
            board = try await RustBridge.call("publicSportsScoreboard", fields: request.mapValues { $0 as Any })
        }
        try Task.checkCancellation()
        guard board.schema == 1, board.provider == "ESPN", board.league == league.rawValue,
              board.events.allSatisfy({ $0.league == league.rawValue }) else {
            throw BluefinError.message("The sports feed returned a different schedule.")
        }
        return board
    }

    struct TeamDirectory: Decodable, Sendable {
        let schema: Int
        let provider: String
        let league: String
        let teams: [SportsScoreTeam]
    }

    static func teams(_ league: SportsScoreLeague,
                      fetch: (@Sendable ([String: String]) async throws -> TeamDirectory)? = nil) async throws -> [SportsScoreTeam] {
        try Task.checkCancellation()
        let request = ["league": league.rawValue]
        let directory: TeamDirectory
        if let fetch {
            directory = try await fetch(request)
        } else {
            directory = try await RustBridge.call("publicSportsTeams", fields: request.mapValues { $0 as Any })
        }
        try Task.checkCancellation()
        guard directory.schema == 1, directory.provider == "ESPN", directory.league == league.rawValue,
              directory.teams.count <= 100 else {
            throw BluefinError.message("The sports feed returned a different team directory.")
        }
        // Localized display ordering belongs to the native presentation layer.
        return directory.teams.sorted { $0.displayName.localizedStandardCompare($1.displayName) == .orderedAscending }
    }

    private static func validID(_ id: String) -> Bool {
        (1...20).contains(id.utf8.count) && id.utf8.allSatisfy { (48...57).contains($0) }
    }

    static func detailFields(_ event: SportsScoreEvent, league: SportsScoreLeague) -> [String: Any] {
        var selected: [String: Any] = [
            "id": event.id, "league": event.league, "name": event.name,
            "homeId": event.home.id, "awayId": event.away.id, "broadcasts": event.broadcasts ?? []
        ]
        if let value = event.shortName { selected["shortName"] = value }
        if let value = event.date { selected["date"] = value }
        if let value = event.venue { selected["venue"] = value }
        return ["league": league.rawValue, "event": selected]
    }

    static func detail(_ event: SportsScoreEvent, league: SportsScoreLeague,
                       fetch: (@Sendable (SportsScoreEvent, SportsScoreLeague) async throws -> SportsScoreDetail)? = nil) async throws -> SportsScoreDetail {
        try Task.checkCancellation()
        guard event.league == league.rawValue, validID(event.id),
              validID(event.home.id), validID(event.away.id), event.home.id != event.away.id else {
            throw BluefinError.message("The selected game does not match this league.")
        }
        let response: SportsScoreDetail
        if let fetch {
            response = try await fetch(event, league)
        } else {
            response = try await RustBridge.call("publicSportsEvent", fields: detailFields(event, league: league))
        }
        try Task.checkCancellation()
        guard response.schema == 1, response.provider == "ESPN", response.league == league.rawValue,
              response.event.league == league.rawValue, response.event.id == event.id,
              response.event.home.id == event.home.id, response.event.away.id == event.away.id else {
            throw BluefinError.message("The scores feed returned a different game.")
        }
        return response
    }

    static func standings(_ league: SportsScoreLeague,
                          fetch: (@Sendable (SportsScoreLeague) async throws -> SportsScoreStandings)? = nil) async throws -> SportsScoreStandings {
        try Task.checkCancellation()
        let response: SportsScoreStandings
        if let fetch {
            response = try await fetch(league)
        } else {
            response = try await RustBridge.call("publicSportsStandings", fields: ["league": league.rawValue])
        }
        try Task.checkCancellation()
        guard response.schema == 1, response.provider == "ESPN", response.league == league.rawValue else {
            throw BluefinError.message("The scores feed returned different standings.")
        }
        return response
    }
}


struct SportsScoreDetail: Decodable, Sendable {
    let schema: Int
    let provider: String
    let fetchedAt: String
    let stale: Bool
    let league: String
    let event: SportsScoreEvent
    let players: [SportsScorePlayer]?
    let progression: SportsGameProgression?
    let drives: [SportsFootballDrive]?
    var capability: SportsCompetitionCapability? = nil
    var coverage: SportsCoverageEvidence? = nil

    func canSupplement(_ current: SportsScoreDetail) -> Bool {
        schema == 1 && current.schema == 1 && provider == "ESPN" && current.provider == provider
            && league == current.league && event.league == league && current.event.league == league
            && event.id == current.event.id && event.home.id == current.event.home.id
            && event.away.id == current.event.away.id && !stale
            && SportsObservation.canReplace(date: current.fetchedAt, state: current.event.status.state,
                with: fetchedAt, state: event.status.state)
    }
}

/// Independent provider caches can arrive out of order. A richer summary may
/// replace the scoreboard only when its observation is at least as recent.
enum SportsObservation {
    static func canReplace(date currentDate: String, state currentState: String?,
                           with incomingDate: String, state incomingState: String?) -> Bool {
        guard let current = SportsScoreDate.parse(currentDate),
              let incoming = SportsScoreDate.parse(incomingDate), incoming >= current else { return false }
        let phases = ["pre": 0, "in": 1, "post": 2]
        if let phase = currentState.flatMap({ phases[$0] }) {
            guard let next = incomingState.flatMap({ phases[$0] }), next >= phase else { return false }
        }
        return true
    }
}

struct SportsFootballDrive: Decodable, Identifiable, Sendable {
    let id: String
    let teamId: String?
    let description: String?
    let result: String?
    let scoring: Bool?
    let playIds: [String]
}

struct SportsGameProgression: Decodable, Sendable {
    struct Period: Decodable, Sendable {
        let away: String?
        let home: String?
    }
    struct Football: Decodable, Sendable {
        struct FirstDown: Decodable, Sendable {
            let yardsToGain: Int
            let yardsToEndzone: Int
        }

        let possessionTeamId: String
        let yardsToEndzone: Int
        let downAndDistance: String
        let firstDown: FirstDown?

        func fieldPosition(in event: SportsScoreEvent) -> Double? {
            position(yardsToEndzone, in: event)
        }

        func firstDownPosition(in event: SportsScoreEvent) -> Double? {
            guard (1...100).contains(yardsToEndzone),
                  let firstDown, (1...yardsToEndzone).contains(firstDown.yardsToGain),
                  yardsToEndzone - firstDown.yardsToGain == firstDown.yardsToEndzone else { return nil }
            return position(firstDown.yardsToEndzone, in: event)
        }

        private func position(_ yards: Int, in event: SportsScoreEvent) -> Double? {
            guard (0...100).contains(yards) else { return nil }
            if possessionTeamId == event.away.id { return Double(100 - yards) / 100 }
            if possessionTeamId == event.home.id { return Double(yards) / 100 }
            return nil
        }
    }
    struct State: Decodable, Sendable {
        struct Baseball: Decodable, Sendable, Equatable {
            let playId: String
            let inning: Int?
            let half: String?
            let balls: Int?
            let strikes: Int?
            let outs: Int?
            let onFirst: Bool?
            let onSecond: Bool?
            let onThird: Bool?

            var valid: Bool {
                (1...20).contains(playId.utf8.count) && playId.utf8.allSatisfy { (48...57).contains($0) }
                    && (inning.map { (1...50).contains($0) } ?? true)
                    && (half.map { ["top", "bottom"].contains($0) } ?? true)
                    && (balls.map { (0...4).contains($0) } ?? true)
                    && (strikes.map { (0...3).contains($0) } ?? true)
                    && (outs.map { (0...3).contains($0) } ?? true)
            }
            var countLabel: String {
                var parts: [String] = []
                if let inning { parts.append("\(half?.capitalized ?? "Inning") \(inning)") }
                if let balls, let strikes { parts.append("\(balls) balls · \(strikes) strikes") }
                else if let balls { parts.append("\(balls) balls") }
                else if let strikes { parts.append("\(strikes) strikes") }
                if let outs { parts.append("\(outs) \(outs == 1 ? "out" : "outs")") }
                return parts.joined(separator: " · ")
            }
        }
        let sport: String
        let phase: String
        let possessionTeamId: String?
        let latestPlay: SportsScoreEvent.Play?
        let metrics: [SportsScoreEvent.Statistic]?
        let baseball: Baseball?

        func matches(_ event: SportsScoreEvent) -> Bool {
            let reportedPhase = event.status.state ?? "unknown"
            let expectedPhase = ["pre", "in", "post"].contains(reportedPhase) ? reportedPhase : "unknown"
            guard SportsScoreLeague(rawValue: event.league)?.sport == sport,
                  phase == expectedPhase,
                  possessionTeamId.map({ event.isLive && [event.away.id, event.home.id].contains($0) }) ?? true,
                  latestPlay.map({ play in
                      (1...20).contains(play.id.utf8.count) && play.id.utf8.allSatisfy { (48...57).contains($0) }
                          && (play.teamId.map { [event.away.id, event.home.id].contains($0) } ?? true)
                          && play == event.plays?.last
                  }) ?? true,
                  (metrics?.count ?? 0) <= 6,
                  baseball.map({ sport == "baseball" && $0.valid && $0.playId == latestPlay?.id }) ?? true else { return false }
            return true
        }
        func possession(in event: SportsScoreEvent) -> SportsScoreTeam? {
            guard matches(event) else { return nil }
            if possessionTeamId == event.away.id { return event.away }
            if possessionTeamId == event.home.id { return event.home }
            return nil
        }

        #if os(iOS) && !targetEnvironment(macCatalyst) && canImport(ActivityKit) && !SPORTS_STANDALONE
        @available(iOS 17.0, *)
        func activityState(in event: SportsScoreEvent) -> BluefinActivityGameState? {
            guard matches(event) else { return nil }
            let team = possession(in: event)
            let bases = baseball.map {
                BluefinActivityGameState.Baseball(inning: $0.inning, half: $0.half, balls: $0.balls,
                    strikes: $0.strikes, outs: $0.outs, onFirst: $0.onFirst,
                    onSecond: $0.onSecond, onThird: $0.onThird)
            }
            return BluefinActivityGameState(sport: sport, period: event.status.period,
                clock: event.status.clock, possession: team.map { $0.abbreviation ?? $0.displayName },
                latestPlay: latestPlay?.text, baseball: bases)
        }
        #endif
    }
    let periods: [Period]
    let football: Football?
    let state: State?
}

struct SportsCompetitionCapability: Decodable, Sendable {
    let providerId: String
    let competition: String
    let sport: String
    let scoreboard: Bool
    let details: Bool
    let standings: Bool
    let playByPlay: String
    let dataAuthorization: String
    let termsUrl: String

    func matches(_ event: SportsScoreEvent) -> Bool {
        providerId == "espn" && competition == event.league
            && SportsScoreLeague(rawValue: event.league)?.sport == sport
    }
}

protocol SportsBroadcastOffer {
    var broadcaster: String { get }
    var medium: String { get }
    var reportedCountry: String? { get }
    var watchUrl: String? { get }
}

/// External handoffs only. The server matches the event against the provider
/// schedule. A broadcaster name alone can identify a channel, never a title.
struct SportsPrimeLinks: Sendable {
    static let channel = "https://www.twitch.tv/primevideo"
    let detail: URL?
    let twitch: URL?

    static func detailURL(_ raw: String) -> URL? {
        guard raw.utf8.count <= 80,
              raw.range(of: #"\Ahttps://www\.(?:primevideo\.com/detail/[A-Z0-9]{26}|amazon\.com/gp/video/detail/B0[A-Z0-9]{8})\z"#,
                        options: .regularExpression) != nil else { return nil }
        return URL(string: raw)
    }

    init?<Offer: SportsBroadcastOffer>(offers: [Offer], live: Bool) {
        let prime = offers.filter { offer in
            guard let country = offer.reportedCountry, country == "US" || country == "us",
                  ["television", "online", "unknown"].contains(offer.medium) else { return false }
            let name = offer.broadcaster.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            return ["prime video", "amazon prime video", "amazon prime", "primevideo"].contains(name)
        }
        guard !prime.isEmpty else { return nil }
        let matches = Set(prime.compactMap { $0.watchUrl.flatMap(Self.detailURL) })
        detail = matches.count == 1 ? matches.first : nil
        twitch = live ? URL(string: Self.channel) : nil
    }
}

struct SportsCoverageEvidence: Decodable, Sendable {
    struct Event: Decodable, Sendable {
        let providerId: String
        let league: String
        let id: String
        let homeId: String
        let awayId: String
    }
    struct Offer: Decodable, Identifiable, Sendable, SportsBroadcastOffer {
        let watchUrl: String?
        let id: String
        let broadcaster: String
        let medium: String
        let market: String?
        let reportedCountry: String?
        let language: String?
        let territory: String
        let carriage: String
        let entitlement: String
        let playback: String
        let sourceUrl: String

        func sourceURL(for game: SportsScoreEvent) -> URL? {
            guard territory == "unverified", carriage == "providerListing",
                  entitlement == "unknown", playback == "sourceOnly",
                  let canonical = SportsScoreLeague(rawValue: game.league)?.eventURL(id: game.id),
                  sourceUrl == canonical.absoluteString else { return nil }
            return canonical
        }
    }
    let event: Event
    let sourceUrl: String
    let observedAt: String
    let offers: [Offer]

    func matches(_ game: SportsScoreEvent) -> Bool {
        event.providerId == "espn" && event.league == game.league && event.id == game.id
            && event.homeId == game.home.id && event.awayId == game.away.id
            && sourceUrl == SportsScoreLeague(rawValue: game.league)?.summaryURL(id: game.id)?.absoluteString
            && offers.count <= 32 && Set(offers.map(\.id)).count == offers.count
            && SportsScoreDate.parse(observedAt) != nil
    }
    func primeLinks(for game: SportsScoreEvent, stale: Bool) -> SportsPrimeLinks? {
        guard game.league == "nfl", matches(game) else { return nil }
        return SportsPrimeLinks(offers: offers.filter { $0.sourceURL(for: game) != nil },
                                live: game.isLive && !stale)
    }

    func listings(for game: SportsScoreEvent, medium: String) -> [Offer] {
        guard matches(game) else { return [] }
        return offers.filter { $0.medium == medium && $0.sourceURL(for: game) != nil }
    }
}

struct SportsScoreStandings: Decodable, Sendable {
    struct Entry: Decodable, Identifiable, Sendable {
        let team: SportsScoreTeam
        let rank: Int?
        let stats: [String: String]
        var id: String { team.id }
    }
    struct Group: Decodable, Identifiable, Sendable {
        let id: String
        let name: String
        let entries: [Entry]
    }
    let schema: Int
    let provider: String
    let fetchedAt: String
    let stale: Bool
    let league: String
    let groups: [Group]
    func followedTeamChoices(for selection: SportsScoreLeague) -> [SportsScoreTeam] {
        guard schema == 1, provider == "ESPN", league == selection.rawValue else { return [] }
        var seen = Set<String>()
        return groups.lazy.flatMap(\.entries).map(\.team)
            .filter { !$0.id.isEmpty && seen.insert($0.id).inserted }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }
}

enum SportsScoreDate {
    static func parse(_ value: String) -> Date? {
        (try? Date.ISO8601FormatStyle(includingFractionalSeconds: true).parse(value))
            ?? (try? Date.ISO8601FormatStyle().parse(value))
    }
    static func key(_ value: Date, timeZone: TimeZone = .autoupdatingCurrent) -> String {
        let formatter = DateFormatter()
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = timeZone
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter.string(from: value)
    }
}

/// Separate server content addresses from ESPN's public team PNG catalog.
enum SportsLogoResource {
    static func publicURL(_ raw: String?) -> URL? {
        guard let raw, raw.utf8.count <= 256, let parts = URLComponents(string: raw),
              parts.scheme == "https", parts.host == "a.espncdn.com", parts.port == nil,
              parts.user == nil, parts.password == nil, parts.query == nil, parts.fragment == nil,
              parts.percentEncodedPath.hasPrefix("/i/teamlogos/"), parts.path.hasSuffix(".png"),
              !parts.path.contains(".."), parts.percentEncodedPath == parts.path else { return nil }
        return parts.url
    }

    static func hash(_ raw: String?) -> String? {
        guard let raw, raw.hasPrefix("/sports/api/v1/logos/") else { return nil }
        let hash = String(raw.dropFirst("/sports/api/v1/logos/".count))
        guard hash.utf8.count == 64,
              hash.utf8.allSatisfy({ (48...57).contains($0) || (97...102).contains($0) }) else { return nil }
        return hash
    }
}


/// Stable competition IDs keep similarly named leagues, tours and divisions distinct.
struct ScoreCompetition: Codable, Identifiable, Equatable {
    let id: String
    let title: String
    var legacy: SportsScoreLeague? {
        SportsScoreLeague.allCases.first { ScoreCompetition($0).id == id }
    }
    var sport: String { id.split(separator: ":").dropFirst().first.map(String.init) ?? "" }
    init(_ league: SportsScoreLeague) {
        let slug = league == .mls ? "usa.1" : league == .epl ? "eng.1" : league.rawValue
        self.init(league.sport, slug, league.title)
    }
    init(_ sport: String, _ slug: String, _ title: String) {
        self.id = "espn:\(sport):\(slug)"
        self.title = title
    }
    init(_ record: SportsDiscoveryRecord) {
        id = record.id
        title = Self.suggestions.first { $0.id == record.id }?.title ?? record.name
    }

    // Instant shortcuts even while the full, paginated directory is loading.
    static let suggestions = SportsScoreLeague.allCases.map(ScoreCompetition.init) + [
        Self("football", "college-football", "College football"),
        Self("basketball", "womens-college-basketball", "Women’s college basketball"),
        Self("basketball", "mens-college-basketball", "Men’s college basketball"),
        Self("soccer", "uefa.champions", "Champions League"),
        Self("hockey", "pwhl", "PWHL"), Self("racing", "f1", "Formula 1"),
        Self("racing", "nascar-premier", "NASCAR Cup"),
        Self("golf", "pga", "PGA Tour"), Self("golf", "lpga", "LPGA"),
        Self("tennis", "atp", "ATP"), Self("tennis", "wta", "WTA"),
        Self("baseball", "college-baseball", "College baseball"),
        Self("baseball", "college-softball", "College softball"),
        Self("volleyball", "womens-college-volleyball", "Women’s college volleyball"),
        Self("volleyball", "mens-college-volleyball", "Men’s college volleyball"),
        Self("hockey", "mens-college-hockey", "Men’s college hockey"),
        Self("hockey", "womens-college-hockey", "Women’s college hockey"),
        Self("lacrosse", "pll", "PLL"), Self("mma", "ufc", "UFC"), Self("football", "cfl", "CFL")
    ]
    static let initial = Array(suggestions.prefix(7))
    static var storageKey: String {
        let key = "bluefin.sports.competitions.v1"
        #if os(tvOS) && targetEnvironment(simulator)
        return key + TVNavigationLayout.storageKey
        #else
        return key
        #endif
    }
    static func order(_ data: Data) -> [Self] {
        guard data.count <= 65536, let decoded = try? JSONDecoder().decode([Self].self, from: data) else { return initial }
        var seen = Set<String>()
        let rows = decoded.prefix(128).filter {
            SportsDiscoveryValidation.competition($0.id) && SportsDiscoveryValidation.text($0.title, limit: 256)
                && seen.insert($0.id).inserted
        }
        return rows.isEmpty ? initial : rows
    }
    static func visible(_ order: [Self], count: Int, active: Self) -> [Self] {
        var row = Array(order.prefix(max(1, count)))
        if !row.contains(where: { $0.id == active.id }) {
            if !row.isEmpty { row.removeLast() }
            row.append(active)
        }
        return row
    }
}
