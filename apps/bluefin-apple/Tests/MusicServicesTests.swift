import XCTest
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

final class MusicServicesTests: XCTestCase {
    private let configuration = SpotifyClientConfiguration(
        clientID: "0123456789abcdef0123456789abcdef",
        redirectURI: "https://music.example/spotify/return")
    private let now = Date(timeIntervalSince1970: 1_800_000_000)

    func testBluefinReviewRequiresEveryEntryAndPreservesRepeatedSongs() {
        let track = MusicServiceTrack(id: "source-song", title: "Fixture", artists: ["Fixture artist"])
        let playlist = SpotifyPlaylistReference(id: "fixture", title: "Owned playlist", count: 2, readable: true, snapshot: nil)
        let source = SpotifySourceSnapshot(playlist: playlist, accountID: "source-account", tracks: [track, track], revision: "first")
        let id = UUID().uuidString
        let rows = (0..<2).map { MusicLibraryTransferReview.Row(id: $0, track: track, match: .init(kind: .matched, id: id)) }
        let review = MusicLibraryTransferReview(source: source, rows: rows)
        XCTAssertTrue(review.complete)
        XCTAssertEqual(review.ids, [id, id], "Repeated occurrences must survive in source order")
        XCTAssertTrue(review.confirms(source))
        XCTAssertFalse(MusicLibraryTransferReview(source: source, rows: Array(rows.prefix(1))).complete)
        XCTAssertFalse(MusicLibraryTransferReview(source: source, rows: [rows[0], .init(id: 1, track: track, match: .init(kind: .ambiguous, id: nil))]).complete)
        XCTAssertFalse(MusicLibraryTransferReview(source: source, rows: [rows[0], .init(id: 1, track: track, match: .init(kind: .missing, id: nil))]).complete)
        XCTAssertFalse(review.confirms(.init(playlist: playlist, accountID: "other-account", tracks: [track, track], revision: "first")))
        XCTAssertFalse(review.confirms(.init(playlist: playlist, accountID: "source-account", tracks: [track, track], revision: "changed")))
        XCTAssertFalse(review.confirms(.init(playlist: playlist, accountID: "source-account", tracks: [track], revision: "first")))
    }

    func testBluefinTransferScopeRejectsChangedAccountCredentialsAndServer() {
        let epoch = UUID()
        let session = AccountSession(server: "https://library.example", token: "fixture-token", userId: "fixture-user", username: "Fixture", deviceId: "fixture-device", allowHttp: false)
        let scope = MusicLibraryTransferScope(account: epoch, session: session)
        XCTAssertTrue(scope.accepts(account: epoch, session: session))
        XCTAssertFalse(scope.accepts(account: UUID(), session: session))
        XCTAssertFalse(scope.accepts(account: epoch, session: nil))
        var replacement = session; replacement.server = "https://other.example"
        XCTAssertFalse(scope.accepts(account: epoch, session: replacement))
        replacement = session; replacement.userId = "other-user"
        XCTAssertFalse(scope.accepts(account: epoch, session: replacement))
        replacement = session; replacement.token = "replacement-token"
        XCTAssertFalse(scope.accepts(account: epoch, session: replacement))
    }

    func testTransferRequiresPlaylistOwnership() {
        let shared: [String: Any] = ["owner": ["id": "creator"], "collaborative": true]
        XCTAssertFalse(SpotifyPlaylistReference.owned(shared, by: "listener"))
        XCTAssertFalse(SpotifyPlaylistReference.owned([:], by: nil))
        XCTAssertFalse(SpotifyPlaylistReference.owned([:], by: "listener"))
        XCTAssertTrue(SpotifyPlaylistReference.owned(shared, by: "creator"))
    }

    private func attempt() -> SpotifyAuthorizationAttempt {
        SpotifyAuthorizationAttempt(state: "bluefin-native-test-state",
            verifier: "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
            configuration: configuration, expiresAt: now.addingTimeInterval(600))
    }

    private func returned(state: String = "bluefin-native-test-state", code: String = "single-use-code") -> String {
        var url = URLComponents(string: configuration.redirectURI)!
        url.queryItems = [URLQueryItem(name: "code", value: code), URLQueryItem(name: "state", value: state)]
        return url.url!.absoluteString
    }

    func testPKCEChallengeUsesSHA256AndReadonlyScopes() throws {
        let query = try XCTUnwrap(URLComponents(url: attempt().authorizationURL, resolvingAgainstBaseURL: false)?.queryItems)
        func value(_ name: String) -> String? { query.first { $0.name == name }?.value }
        XCTAssertEqual(value("code_challenge"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM")
        XCTAssertEqual(value("code_challenge_method"), "S256")
        XCTAssertEqual(value("response_type"), "code")
        XCTAssertEqual(value("redirect_uri"), configuration.redirectURI)
        XCTAssertEqual(Set((value("scope") ?? "").split(separator: " ")),
                       Set(["playlist-read-private", "user-library-read"]))
        XCTAssertNil(value("client_secret"))
        XCTAssertNil(value("access_token"))
    }

    func testOAuthAcceptsOnlyExactRegisteredReturnAndState() throws {
        XCTAssertEqual(try attempt().authorizationCode(from: returned(), now: now), "single-use-code")
        for value in [
            returned(state: "another-attempt"),
            returned().replacingOccurrences(of: "music.example", with: "music.example.evil.test"),
            returned().replacingOccurrences(of: "/spotify/return", with: "/other"),
            returned().replacingOccurrences(of: "https://", with: "http://"),
            returned() + "&state=bluefin-native-test-state",
            returned() + "&code=another-code",
            returned() + "#fragment",
            returned().replacingOccurrences(of: "https://", with: "https://user@")
        ] {
            XCTAssertThrowsError(try attempt().authorizationCode(from: value, now: now))
        }
    }

    func testExpiredOrDeniedOAuthCannotBeExchanged() {
        XCTAssertThrowsError(try attempt().authorizationCode(from: returned(), now: now.addingTimeInterval(601)))
        XCTAssertThrowsError(try attempt().authorizationCode(from: returned() + "&error=access_denied", now: now))
        XCTAssertThrowsError(try attempt().authorizationCode(from: returned(code: ""), now: now))
    }

    func testOAuthRegistrationRequiresPublicIDAndHTTPSDestination() {
        XCTAssertTrue(configuration.isValid)
        for redirect in [
            "http://music.example/return", "bluefin://spotify-return", "https://music.example",
            "https://user@music.example/return", "https://music.example/return#fragment",
            "https://music.example/return?secret=value"
        ] {
            XCTAssertFalse(SpotifyClientConfiguration(clientID: configuration.clientID, redirectURI: redirect).isValid)
        }
        XCTAssertFalse(SpotifyClientConfiguration(clientID: "not-a-client-secret", redirectURI: configuration.redirectURI).isValid)
    }

    func testSpotifyPagingCannotForwardCredentialsToAnotherHostOrRoute() throws {
        let path = "/v1/playlists/abc123/items"
        let valid = "https://api.spotify.com" + path + "?offset=50&limit=50"
        XCTAssertEqual(try SpotifyLibraryConnection.next(valid, expectedPath: path), valid)
        XCTAssertNil(try SpotifyLibraryConnection.next(NSNull(), expectedPath: path))
        for value in [
            "https://api.spotify.com.evil.test" + path,
            "https://user@api.spotify.com" + path,
            "http://api.spotify.com" + path,
            "https://api.spotify.com:443" + path,
            "https://api.spotify.com/v1/me",
            valid + "#fragment"
        ] {
            XCTAssertThrowsError(try SpotifyLibraryConnection.next(value, expectedPath: path))
        }
    }

    func testProviderIDsCannotBecomePathsOrQueries() {
        XCTAssertTrue(SpotifyLibraryConnection.validID("abcDEF123"))
        for value in ["", "../me", "abc/def", "abc?access_token=x", "abc#fragment", "abc%2fdef"] {
            XCTAssertFalse(SpotifyLibraryConnection.validID(value))
        }
        XCTAssertTrue(AppleMusicTransferAPI.validID("p.ABC-123"))
        XCTAssertFalse(AppleMusicTransferAPI.validID("../songs"))
    }

    func testUnknownAppendRequiresTheExactPreviouslyObservedSequence() {
        XCTAssertTrue(MusicServicesModel.confirmsAppend(before: ["1", "2"], intended: ["2", "3"], actual: ["1", "2", "2", "3"]))
        XCTAssertFalse(MusicServicesModel.confirmsAppend(before: ["1", "2"], intended: ["2", "3"], actual: ["1", "2", "3"]))
        XCTAssertFalse(MusicServicesModel.confirmsAppend(before: ["1", "2"], intended: ["2", "3"], actual: ["1", "2", "2", "3", "4"]))
        XCTAssertFalse(MusicServicesModel.confirmsAppend(before: ["1", "2"], intended: ["2", "3"], actual: ["2", "1", "2", "3"]))
        XCTAssertFalse(MusicServicesModel.confirmsAppend(before: ["1"], intended: [], actual: ["1"]))
    }

    func testHighWaterPreservesDuplicateOccurrencesAndNeverBecomesASet() {
        let record = MusicTransferRecord(id: UUID(), sourceProvider: "spotify", spotifyAccountID: "owner",
            sourceID: "playlist", sourceName: "Example", sourceRevision: "revision", destinationID: "p.one",
            destinationName: "Example", highWater: ["A": 3, "B": 1], pending: nil, keepAdditions: true,
            lastCompletedAt: nil, lastProblem: nil)
        XCTAssertEqual(record.previousIDs, ["A", "A", "A", "B"])
    }

    func testPendingEffectSurvivesEncodingWithFullDuplicateEvidence() throws {
        let pending = MusicTransferPending(kind: .append, before: ["1", "2"], intended: ["2", "3"],
            highWaterAfter: ["A": 2, "B": 1], createdAt: now)
        let encoded = try JSONEncoder().encode(pending)
        XCTAssertEqual(try JSONDecoder().decode(MusicTransferPending.self, from: encoded), pending)
    }

    func testMalformedISRCIsOmittedRatherThanInvented() {
        let valid = MusicServiceTrack(id: "one", title: "Song", artists: ["Artist"], isrc: "us-abc-12-34567")
        XCTAssertEqual(valid.fields["isrc"] as? String, "USABC1234567")
        let invalid = MusicServiceTrack(id: "two", title: "Song", artists: ["Artist"], isrc: "not-an-isrc")
        XCTAssertNil(invalid.fields["isrc"])
    }

    func testUnavailableAndIncompleteSpotifyRowsStaySkippedWithoutRejectingThePlaylist() {
        XCTAssertFalse(SpotifyLibraryConnection.track(nil, ordinal: 0).canMatch)
        XCTAssertFalse(SpotifyLibraryConnection.track(["id": "abc", "type": "track", "name": "Removed", "artists": []], ordinal: 1).canMatch)
        XCTAssertFalse(SpotifyLibraryConnection.track(["id": "abc", "type": "track", "name": "Unavailable", "artists": [["name": "Artist"]], "is_playable": false], ordinal: 2).canMatch)
        let manyArtists = (0..<17).map { ["name": "Artist \($0)"] }
        let overLimit = SpotifyLibraryConnection.track(["id": "abc", "type": "track", "name": "Song", "artists": manyArtists], ordinal: 3)
        XCTAssertFalse(overLimit.canMatch)
        XCTAssertEqual(overLimit.playable, false)
        let valid = SpotifyLibraryConnection.track(["id": "abc", "type": "track", "name": "Song", "artists": [["name": "Artist"]], "duration_ms": 180000], ordinal: 4)
        XCTAssertTrue(valid.canMatch)
        XCTAssertNil(valid.playable, "Missing provider availability must require review, not imply a playable match.")
        let playable = SpotifyLibraryConnection.track(["id": "abc", "type": "track", "name": "Song",
            "artists": [["name": "Artist"]], "is_playable": true], ordinal: 5)
        XCTAssertEqual(playable.playable, true)
    }

    func testAppleCatalogAvailabilityComesFromTheProviderResponse() {
        let rows: [[String: Any]] = [
            ["id": "123", "attributes": ["name": "Song", "artistName": "Artist", "playParams": ["id": "123"], "contentRating": "explicit"]],
            ["id": "456", "attributes": ["name": "Other", "artistName": "Artist"]],
            ["id": "../songs", "attributes": ["name": "Invalid", "artistName": "Artist"]]
        ]
        let tracks = AppleMusicTransferAPI.tracks(rows)
        XCTAssertEqual(tracks.count, 1)
        XCTAssertEqual(tracks[0].playable, true)
        XCTAssertEqual(tracks[0].explicit, true)

    }
    func testTransferDestinationRequiresCurrentLocalConsentAndAccountEpoch() throws {
        let account = UUID(), epoch = UUID()
        XCTAssertNil(MusicTransferDestinationScope(account: account, contentEpoch: epoch, connected: false, authorized: true))
        XCTAssertNil(MusicTransferDestinationScope(account: account, contentEpoch: epoch, connected: true, authorized: false))
        let scope = try XCTUnwrap(MusicTransferDestinationScope(account: account, contentEpoch: epoch, connected: true, authorized: true))
        XCTAssertTrue(scope.accepts(account: account, contentEpoch: epoch, connected: true, authorized: true))
        XCTAssertFalse(scope.accepts(account: account, contentEpoch: epoch, connected: false, authorized: true))
        XCTAssertFalse(scope.accepts(account: account, contentEpoch: UUID(), connected: true, authorized: true))
        XCTAssertFalse(scope.accepts(account: UUID(), contentEpoch: epoch, connected: true, authorized: true))
        XCTAssertFalse(scope.accepts(account: account, contentEpoch: epoch, connected: true, authorized: false))
    }

}
