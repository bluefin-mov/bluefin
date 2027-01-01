import XCTest
#if !SPORTS_STANDALONE
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif
#endif

final class SportsPresentationTests: XCTestCase {
    func testGuideAndUnknownNeverImplyLiveGameOrScores() {
        for kind in ["ON_NOW", "UNKNOWN"] {
            let item = SportsFixtures.game(kind: kind, state: "IN")
            XCTAssertEqual(item.status, .unknown)
            XCTAssertFalse(item.showsScores)
        }
        XCTAssertFalse(SportsFixtures.game(kind: "UNKNOWN").canOpenChannel)
    }
    func testFinalUpcomingAndDelayedStates() {
        XCTAssertEqual(SportsFixtures.game(state: "POST").status, .final)
        XCTAssertTrue(SportsFixtures.game(state: "POST").showsScores)
        XCTAssertEqual(SportsFixtures.game(kind: "UPCOMING", state: "PRE").status, .upcoming)
        XCTAssertFalse(SportsFixtures.game(kind: "UPCOMING", state: "PRE").showsScores)
        XCTAssertEqual(SportsFixtures.game(state: "POSTPONED").status, .postponed)
        XCTAssertEqual(SportsFixtures.game(state: "CANCELED").status, .cancelled)
    }
    func testWatchChannelRequiresAChannelAndCurrentGuideWindow() throws {
        var item = SportsFixtures.game(kind: "ON_NOW")
        item.native_start = "2026-11-08T00:00:00Z"
        item.native_end = "2026-11-08T01:00:00Z"
        let start = try XCTUnwrap(SportsSchedule.date(item.native_start))
        let end = try XCTUnwrap(SportsSchedule.date(item.native_end))
        XCTAssertFalse(item.isAiring(on: start.addingTimeInterval(-1)))
        XCTAssertTrue(item.isAiring(on: start))
        XCTAssertFalse(item.isAiring(on: end))
        item.channel_id = nil
        XCTAssertFalse(item.isAiring(on: start))
    }
    func testUnavailableSignalKeepsScheduleButCannotWatch() throws {
        for state in ["pending", "unavailable", " PENDING "] {
            var item = SportsFixtures.game(kind: "UNKNOWN")
            item.signal_state = state
            item.native_start = "2026-11-08T00:00:00Z"
            item.native_end = "2026-11-08T01:00:00Z"
            XCTAssertTrue(item.canOpenChannel)
            XCTAssertNotNil(item.channelUnavailableReason)
            XCTAssertFalse(item.isAiring(on: try XCTUnwrap(SportsSchedule.date(item.native_start))))
        }
    }
    func testLegacySignalPlaceholderCannotWatch() throws {
        var item = SportsFixtures.game(kind: "ON_NOW")
        item.native_start = "2026-11-08T00:00:00Z"
        item.native_end = "2026-11-08T01:00:00Z"
        let now = try XCTUnwrap(SportsSchedule.date(item.native_start))
        for label in ["Example sports · Checking for signal", "CHECKING  FOR  SIGNAL"] {
            item.channel_name = label
            XCTAssertEqual(item.channelSignalState, "pending")
            XCTAssertFalse(item.isAiring(on: now))
        }
        item.channel_name = "Example sports"
        item.native_title = "Checking for signal"
        XCTAssertFalse(item.isAiring(on: now))
        item.native_title = nil
        item.title = "Checking for signal"
        XCTAssertFalse(item.isAiring(on: now))
    }
    func testUnverifiedOTAAndUpstreamListingsRemainPlayable() throws {
        for channel in ["Example OTA", "Example upstream"] {
            var item = SportsFixtures.game(kind: "ON_NOW")
            item.channel_name = channel
            item.native_start = "2026-11-08T00:00:00Z"
            item.native_end = "2026-11-08T01:00:00Z"
            item.playback_verified = false
            item.signal_state = "unknown"
            XCTAssertNil(item.channelUnavailableReason)
            XCTAssertTrue(item.isAiring(on: try XCTUnwrap(SportsSchedule.date(item.native_start))))
        }
    }
    func testSignalStateDecodesWithoutRequiringItForOlderFeeds() throws {
        let current = Data(#"{"kind":"ON_NOW","item_id":"example","channel_id":"example-channel","signal_state":"pending","IsLive":false}"#.utf8)
        let pending = try JSONDecoder().decode(SportsOption.self, from: current)
        XCTAssertEqual(pending.channelSignalState, "pending")
        XCTAssertNotNil(pending.channelUnavailableReason)
        let older = Data(#"{"kind":"ON_NOW","item_id":"example","channel_id":"example-channel","playback_verified":false,"IsLive":false,"native_start":"2026-11-08T00:00:00Z","native_end":"2026-11-08T01:00:00Z"}"#.utf8)
        let available = try JSONDecoder().decode(SportsOption.self, from: older)
        XCTAssertNil(available.channelUnavailableReason)
        XCTAssertTrue(available.isAiring(on: try XCTUnwrap(SportsSchedule.date(available.native_start))))
    }
    func testWatchNeedsFreshEvidenceInTheExactAiring() throws {
        var item = SportsFixtures.game(kind: "ON_NOW")
        item.native_start = "2026-11-08T00:00:00Z"
        item.native_end = "2026-11-08T01:00:00Z"
        let now = try XCTUnwrap(SportsSchedule.date(item.native_start))
        XCTAssertTrue(item.isAiring(on: now))
        XCTAssertFalse(item.canWatch(on: now))
        item.playback_verified = true
        XCTAssertFalse(item.canWatch(on: now))
        item.verified_until = Int64(now.timeIntervalSince1970) + 170
        XCTAssertTrue(item.canWatch(on: now))
        XCTAssertFalse(item.canWatch(on: now.addingTimeInterval(170)))
        item.signal_state = "pending"
        XCTAssertFalse(item.canWatch(on: now))
    }
    func testMissingGuideWindowDoesNotClaimAnOutage() {
        let item = SportsFixtures.game(kind: "ON_NOW")
        XCTAssertNil(item.channelUnavailableReason)
        XCTAssertTrue(item.canOpenChannel)
        XCTAssertFalse(item.isAiring(on: Date()))
    }

    func testHomeScheduleDeduplicatesGuideSlotsAndDropsExpiredGames() throws {
        var game = SportsFixtures.game()
        game.native_start = "2026-11-08T00:00:00Z"
        game.native_end = "2026-11-08T01:00:00Z"
        var duplicate = game
        duplicate.kind = "ON_NOW"
        duplicate.item_id = "other-listing"
        var future = game
        future.item_id = "later"
        future.kind = "UPCOMING"
        future.event?.state = "PRE"
        future.native_start = "2026-11-08T02:00:00Z"
        future.native_end = "2026-11-08T03:00:00Z"
        let feed = SportsFeed(schema: 1, sports_only: true, games: [future, game],
                              local_broadcasts: [duplicate], presentation_only: true)
        let now = try XCTUnwrap(SportsSchedule.date(game.native_start))
        XCTAssertEqual(SportsSchedule.broadcasts(feed, now: now).map(\.id), [game.id, future.id])
        XCTAssertEqual(SportsSchedule.broadcasts(feed, now: now.addingTimeInterval(3600)).map(\.id), [future.id])
    }

    func testLocalDayIncludesGameAcrossUTCMidnight() throws {
        let zone = try XCTUnwrap(TimeZone(identifier: "America/Los_Angeles"))
        let game = try XCTUnwrap(SportsFixtures.game().scheduleDate)
        let selected = try XCTUnwrap(SportsSchedule.date("2026-11-07T12:00:00-08:00"))
        XCTAssertTrue(SportsSchedule.sameDay(game, as: selected, timeZone: zone))
        XCTAssertFalse(SportsSchedule.sameDay(game, as: selected, timeZone: TimeZone(secondsFromGMT: 0)!))
    }
    func testDSTDayUsesCalendarRatherThan24Hours() throws {
        let zone = try XCTUnwrap(TimeZone(identifier: "America/Los_Angeles"))
        let start = try XCTUnwrap(SportsSchedule.date("2026-11-01T00:00:00-07:00"))
        let end = try XCTUnwrap(SportsSchedule.calendar(timeZone: zone).date(byAdding: .day, value: 1, to: start))
        XCTAssertEqual(end.timeIntervalSince(start), 25 * 3600)
        XCTAssertNotNil(SportsSchedule.date("2026-11-08T00:30:00.123Z"))
        XCTAssertNil(SportsSchedule.date("unknown"))
    }
    func testFavoritesUseStableTeamIDs() {
        XCTAssertTrue(SportsFixtures.game().matchesFavorites(SportsFixtures.preferences))
        var preferences = SportsFixtures.preferences; preferences.teams = ["Harbor Herons"]
        XCTAssertFalse(SportsFixtures.game().matchesFavorites(preferences))
    }

    #if !SPORTS_STANDALONE
    func testIndependentSportsCachesCannotRollAStartedOrCompletedGameBackward() {
        let old = "2026-12-15T12:00:00Z", new = "2026-12-15T12:00:30Z"
        XCTAssertFalse(SportsObservation.canReplace(date: new, state: "in", with: old, state: "in"))
        XCTAssertFalse(SportsObservation.canReplace(date: old, state: "in", with: new, state: "pre"))
        XCTAssertFalse(SportsObservation.canReplace(date: old, state: "post", with: new, state: "in"))
        XCTAssertFalse(SportsObservation.canReplace(date: old, state: "in", with: new, state: "unknown"))
        XCTAssertFalse(SportsObservation.canReplace(date: "unknown", state: "in", with: new, state: "in"))
        XCTAssertTrue(SportsObservation.canReplace(date: old, state: "pre", with: new, state: "in"))
        XCTAssertTrue(SportsObservation.canReplace(date: old, state: "in", with: new, state: "post"))
        XCTAssertTrue(SportsObservation.canReplace(date: new, state: "in", with: new, state: "in"))
    }

    func testSupplementRequiresTheExactGameAndAFreshObservation() throws {
        func detail(at date: String, id: String = "99", home: String = "10", league: String = "nfl",
                    stale: Bool = false) throws -> SportsScoreDetail {
            let json: [String: Any] = ["schema": 1, "provider": "ESPN", "league": league,
                "fetchedAt": date, "stale": stale, "event": ["id": id, "league": league, "name": "Game",
                    "status": ["state": "in"], "home": ["id": home, "name": "Home"],
                    "away": ["id": "20", "name": "Away"]]]
            return try JSONDecoder().decode(SportsScoreDetail.self, from: JSONSerialization.data(withJSONObject: json))
        }
        let current = try detail(at: "2026-12-15T12:00:30Z")
        XCTAssertTrue(try detail(at: "2026-12-15T12:01:00Z").canSupplement(current))
        XCTAssertFalse(try detail(at: "2026-12-15T12:00:00Z").canSupplement(current))
        XCTAssertFalse(try detail(at: "2026-12-15T12:01:00Z", id: "100").canSupplement(current))
        XCTAssertFalse(try detail(at: "2026-12-15T12:01:00Z", home: "11").canSupplement(current))
        XCTAssertFalse(try detail(at: "2026-12-15T12:01:00Z", league: "nba").canSupplement(current))
        XCTAssertFalse(try detail(at: "2026-12-15T12:01:00Z", stale: true).canSupplement(current))
    }

    func testManageFollowingUsesStableTeamAndLeagueIdentities() throws {
        let first = SportsScoreTeam(id: "1", name: "Wolves", shortName: nil, abbreviation: nil,
                                    logo: nil, color: nil, score: nil, record: nil)
        let second = SportsScoreTeam(id: "2", name: "Mountaineers", shortName: nil, abbreviation: nil,
                                     logo: nil, color: nil, score: nil, record: nil)
        let group = SportsScoreStandings.Group(id: "east", name: "East", entries: [first, second, first].map {
            .init(team: $0, rank: nil, stats: [:])
        })
        let directory = SportsScoreStandings(schema: 1, provider: "ESPN", fetchedAt: "",
                                             stale: false, league: "nhl", groups: [group])
        XCTAssertEqual(directory.followedTeamChoices(for: .nhl).map(\.id), ["2", "1"])
        XCTAssertTrue(directory.followedTeamChoices(for: .nfl).isEmpty)

        let event = SportsScoreEvent(id: "123", league: "nhl", name: "Game", shortName: nil, date: nil,
                                    status: .init(state: nil, detail: nil, period: nil, clock: nil),
                                    home: first, away: second, venue: nil, broadcasts: nil, stats: nil, plays: nil)
        var preferences = SportsFixtures.preferences
        preferences.teams = []
        preferences.leagues = [SportsScoreLeague.nfl.preferenceKey]
        XCTAssertFalse(event.isFollowed(in: preferences))
        preferences.teams = [first.preferenceKey(league: "nhl")]
        XCTAssertTrue(event.isFollowed(in: preferences))
        preferences.teams = []
        preferences.leagues = [SportsScoreLeague.nhl.preferenceKey]
        XCTAssertTrue(event.isFollowed(in: preferences))
    }
    #endif
}

#if os(iOS) && !targetEnvironment(macCatalyst) && canImport(ActivityKit) && !SPORTS_STANDALONE
@available(iOS 17.0, *)
extension SportsPresentationTests {
    @MainActor
    func testUnavailablePushKeepsForegroundTrackingUntilFollowedTeamOptOut() throws {
        let event = foregroundScoreEvent()
        let live = SportsLiveActivity(activitiesEnabled: { true })
        let followed: Set<String> = [event.home.preferenceKey(league: event.league)]
        XCTAssertTrue(live.canAutomaticallyTrack(event, teams: followed))
        live.toggle(event, automatic: true)
        let owner = try XCTUnwrap(live.trackingID)
        XCTAssertTrue(live.includes(event))
        XCTAssertNotNil(live.playbackScore)

        // This is the production registration-failure transition, after local
        // tracking has already started. It must not retire that local owner.
        live.stopBackground(.unavailable)
        XCTAssertEqual(live.backgroundState, .unavailable)
        XCTAssertEqual(live.trackingID, owner)
        XCTAssertTrue(live.includes(event))
        XCTAssertNotNil(live.playbackScore)
        live.retireAutomatic(unless: followed)
        XCTAssertEqual(live.trackingID, owner)
        live.retireAutomatic(unless: [])
        XCTAssertNil(live.trackingID)
        XCTAssertNil(live.event)
        XCTAssertNil(live.playbackScore)
    }

    @MainActor
    func testForegroundTrackingStillRequiresSystemPermissionAndExactFollowedIdentity() {
        let event = foregroundScoreEvent()
        let live = SportsLiveActivity(activitiesEnabled: { false })
        live.toggle(event, automatic: true)
        XCTAssertNil(live.event)
        XCTAssertNil(live.trackingID)
        XCTAssertFalse(live.canAutomaticallyTrack(event, teams: [event.home.preferenceKey(league: "nfl")]))
        XCTAssertFalse(live.canAutomaticallyTrack(event, teams: [event.home.displayName]))
    }

    private func foregroundScoreEvent() -> SportsScoreEvent {
        let home = SportsScoreTeam(id: "10", name: "Home", shortName: nil, abbreviation: "HOM",
                                   logo: nil, color: nil, score: "2", record: nil)
        let away = SportsScoreTeam(id: "20", name: "Away", shortName: nil, abbreviation: "AWY",
                                   logo: nil, color: nil, score: "1", record: nil)
        return SportsScoreEvent(id: "123", league: "nhl", name: "Away at Home", shortName: nil,
                                date: nil, status: .init(state: "in", detail: "2nd", period: 2, clock: "4:12"),
                                home: home, away: away, venue: nil, broadcasts: nil, stats: nil, plays: nil)
    }
}
#endif
