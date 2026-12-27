import XCTest
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

final class UnifiedMusicTests: XCTestCase {
    func testIndexAdmissionReservesVisibleSlotsAndAlternatesArtwork() async throws {
        // A long index refresh keeps only one request in the ordinary pool.
        let indexing = CoreAdmission()
        let background = try await indexing.acquire(background: true)
        let backgroundQueued = Task { try await indexing.acquire(background: true) }
        while await indexing.waitingCount < 1 { await Task.yield() }
        let visibleArt = try await indexing.acquire(artwork: true)
        let visibleCatalog = try await indexing.acquire()
        let backgroundPending = await indexing.waitingCount
        XCTAssertEqual(backgroundPending, 1)
        await indexing.release(visibleCatalog)
        await indexing.release(visibleArt)
        let backgroundStillPending = await indexing.waitingCount
        XCTAssertTrue(backgroundStillPending == 1, "Background work occupied its reserved visible slots")
        await indexing.release(background)
        let nextBackground = try await backgroundQueued.value
        await indexing.release(nextBackground)

        // A stream of metadata requests cannot indefinitely bypass a queued image.
        let fairness = CoreAdmission()
        let occupiedA = try await fairness.acquire()
        let occupiedB = try await fairness.acquire()
        let occupiedC = try await fairness.acquire()
        let catalogA = Task { try await fairness.acquire() }
        while await fairness.waitingCount < 1 { await Task.yield() }
        let artworkA = Task { try await fairness.acquire(artwork: true) }
        while await fairness.waitingCount < 2 { await Task.yield() }
        let catalogB = Task { try await fairness.acquire() }
        while await fairness.waitingCount < 3 { await Task.yield() }
        await fairness.release(occupiedA)
        let grantedArtwork = try await artworkA.value
        let catalogRequestsPending = await fairness.waitingCount
        XCTAssertTrue(catalogRequestsPending == 2, "Visible artwork was bypassed by metadata")
        await fairness.release(grantedArtwork)
        let grantedCatalogA = try await catalogA.value
        let nextCatalogPending = await fairness.waitingCount
        XCTAssertTrue(nextCatalogPending == 1, "Foreground requests lost their FIFO order")
        await fairness.release(grantedCatalogA)
        let grantedCatalogB = try await catalogB.value
        await fairness.release(grantedCatalogB)
        await fairness.release(occupiedB)
        await fairness.release(occupiedC)
        let recoveredForeground = try await fairness.acquire()
        await fairness.release(recoveredForeground)
    }

    func testBrowseAvoidsDuplicateCatalogSweepAndCoalescesReindexing() {
        XCTAssertFalse(UnifiedMusicLibraryModel.needsServerIndex(apple: false, device: false, recommendations: false, intent: false))
        for flag in 0..<4 {
            XCTAssertTrue(UnifiedMusicLibraryModel.needsServerIndex(apple: flag == 0, device: flag == 1, recommendations: flag == 2, intent: flag == 3))
        }
        XCTAssertEqual((1...167).filter(UnifiedMusicLibraryModel.shouldPublishPreview), [1, 8, 16, 32, 64, 128])
    }

    private func observation(provider: String = "personalLibrary") -> UnifiedMusicObservation {
        UnifiedMusicObservation(kind: "track", source: UnifiedMusicSource(provider: provider, account: "account", id: "track"),
            title: "An observed song", artists: ["Observed artist"], available: true)
    }

    func testRestrictedProviderMetadataCannotEnterNativeUnifiedAdapter() {
        XCTAssertTrue(UnifiedMusicLibraryModel.validObservation(observation()))
        XCTAssertFalse(UnifiedMusicLibraryModel.validObservation(observation(provider: "spotify")))
        XCTAssertFalse(UnifiedMusicLibraryModel.validObservation(observation(provider: "tidal")))
    }

    func testMissingArtistMetadataIsPreservedWithoutInventingAnArtist() {
        var value = observation(provider: "fileImport")
        value.artists = []
        XCTAssertTrue(UnifiedMusicLibraryModel.validObservation(value))
    }

    func testOversizedOrConflictingMetadataIsRejectedBeforeSnapshotPublication() {
        var value = observation()
        value.artists = Array(repeating: "Artist", count: 17)
        XCTAssertFalse(UnifiedMusicLibraryModel.validObservation(value))
        value = observation()
        value.identities = [UnifiedMusicIdentity(namespace: "musicbrainzRecording", id: "one"),
                            UnifiedMusicIdentity(namespace: "musicbrainzRecording", id: "two")]
        XCTAssertFalse(UnifiedMusicLibraryModel.validObservation(value))
        value = observation()
        value.album = ""
        XCTAssertFalse(UnifiedMusicLibraryModel.validObservation(value))
        value = observation()
        value.durationMs = 0
        XCTAssertFalse(UnifiedMusicLibraryModel.validObservation(value))
    }

    func testOfficialAppleIdentityRequiresExactTypedURL() throws {
        func identity(_ value: String, kind: String) -> String? {
            UnifiedMusicLibraryModel.appleIdentity(URL(string: value), kind: kind).first?.id
        }
        XCTAssertEqual(identity("https://music.apple.com/us/song/example/456", kind: "track"), "456")
        XCTAssertEqual(identity("https://music.apple.com/us/album/example/123?i=456", kind: "track"), "456")
        XCTAssertEqual(identity("https://music.apple.com/us/artist/example/789", kind: "artist"), "789")
        XCTAssertEqual(identity("https://music.apple.com/us/album/example/123", kind: "album"), "123")
        XCTAssertNil(identity("https://music.apple.com/us/album/example/123", kind: "track"))
        XCTAssertNil(identity("https://music.apple.com.evil.test/us/song/example/456", kind: "track"))
        XCTAssertNil(identity("https://user@music.apple.com/us/song/example/456", kind: "track"))
        XCTAssertNil(identity("https://music.apple.com/us/album/example/123?i=456&i=789", kind: "track"))
        XCTAssertNil(identity("https://music.apple.com/us/artist/example/000", kind: "artist"))
    }

    func testMusicIntentInputContainsOnlyTheUsersQuery() {
        let input = LocalAssistanceInput.musicIntent(query: "studio jazz albums from the 1990s")
        XCTAssertEqual(Set(input.keys), Set(["task", "query"]))
        XCTAssertEqual(input["task"] as? String, "music_intent")
        XCTAssertEqual(input["query"] as? String, "studio jazz albums from the 1990s")
        XCTAssertNil(input["items"])
        XCTAssertNil(input["history"])
        XCTAssertNil(input["provider"])
    }

    func testPreparedAssistanceRemainsCompatibleAndDecodesTypedMusicFormat() throws {
        let base: [String: Any] = [
            "ticket": ["id": 1, "generation": 1], "instructions": "Bounded instructions",
            "prompt": "User query", "maximum_response_tokens": 256, "timeout_ms": 10000,
            "provenance": ["provider": "apple_system_language_model", "on_device": true, "no_tools": true, "no_training": true, "ephemeral": true]
        ]
        let old = try JSONDecoder().decode(LocalAssistancePrepared.self, from: JSONSerialization.data(withJSONObject: base))
        XCTAssertNil(old.response_format)
        var music = base
        music["response_format"] = "music_intent"
        let prepared = try JSONDecoder().decode(LocalAssistancePrepared.self, from: JSONSerialization.data(withJSONObject: music))
        XCTAssertEqual(prepared.response_format, "music_intent")
    }
    func testProviderIdentitiesDescribeOnlyTheActualEntityKind() {
        let recording = "22222222-2222-4222-8222-222222222222"
        let release = "33333333-3333-4333-8333-333333333333"
        let input = ["MusicBrainzTrack": "11111111-1111-4111-8111-111111111111",
            "MusicBrainzRecording": recording, "MusicBrainzAlbum": release,
            "MusicBrainzArtist": "44444444-4444-4444-8444-444444444444"]
        let tracks = UnifiedMusicLibraryModel.personalIdentities(input, kind: "track")
        XCTAssertEqual(tracks.map(\.namespace), ["musicbrainzRecording"])
        XCTAssertEqual(tracks.map(\.id), [recording])
        let albums = UnifiedMusicLibraryModel.personalIdentities(input, kind: "album")
        XCTAssertEqual(albums.map(\.namespace), ["musicbrainzRelease"])
        XCTAssertEqual(albums.map(\.id), [release])
        XCTAssertTrue(UnifiedMusicLibraryModel.personalIdentities(input, kind: "playlist").isEmpty)
        XCTAssertTrue(UnifiedMusicLibraryModel.personalIdentities(["MusicBrainzTrack": recording], kind: "track").isEmpty)
        var value = observation()
        value.identities = [UnifiedMusicIdentity(namespace: "musicbrainzArtist", id: recording)]
        XCTAssertFalse(UnifiedMusicLibraryModel.validObservation(value))
        value.identities = tracks
        XCTAssertTrue(UnifiedMusicLibraryModel.validObservation(value))
    }

    func testRecommendationReplySupportsAbsentAndExplicitStaleSignalIDs() throws {
        let prior = try JSONDecoder().decode(UnifiedMusicRecommendations.self,
            from: Data(#"{"items":[],"reasons":[]}"#.utf8))
        XCTAssertEqual(prior.ignoredSignalIds ?? [], [])
        let current = try JSONDecoder().decode(UnifiedMusicRecommendations.self,
            from: Data(#"{"items":[],"reasons":[],"ignoredSignalIds":["removed-entity"]}"#.utf8))
        XCTAssertEqual(current.ignoredSignalIds, ["removed-entity"])
    }

}
