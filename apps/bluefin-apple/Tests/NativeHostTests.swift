#if os(iOS)
import XCTest
@testable import Bluefin

@MainActor final class NativeHostTests: XCTestCase {
    func testAppHasNoEmbeddedApplicationOrConnectScriptBridge() throws {
        let root = try XCTUnwrap(Bundle.main.resourceURL)
        XCTAssertFalse(FileManager.default.fileExists(atPath: root.appendingPathComponent("GPUIWeb/dist").path))
        let rooms = root.appendingPathComponent("NativeRooms")
        if FileManager.default.fileExists(atPath: rooms.path) {
            let files = try FileManager.default.contentsOfDirectory(at: rooms, includingPropertiesForKeys: nil)
            for file in files {
                XCTAssertTrue(["bin", "webp"].contains(file.pathExtension) || file.lastPathComponent == "README.md")
            }
        }
    }

    func testAvailabilityLinksAreLimitedToTitlePagesAndExplicitSearches() throws {
        for address in [
            "https://www.nfl.com/ways-to-watch",
            "https://www.primevideo.com/detail/0123456789ABCDEFGHIJKLMNOP",
            "https://www.amazon.com/gp/video/detail/B01234ABCD",
            "https://www.twitch.tv/primevideo",
            "https://www.espn.com/nfl/game/_/gameId/123/teams",
            "https://www.espn.com/golf/leaderboard?tournamentId=123",
            "https://www.foxsports.com/live",
            "https://www.themoviedb.org/movie/603/watch?locale=GB",
            "https://www.themoviedb.org/tv/42/watch",
            "https://tv.apple.com/movie/umc.cmc.af8k9kcq9r1s1qmmdxpq4itn",
            "https://itunes.apple.com/us/movie/id271469518",
            "https://music.apple.com/gb/album/47?i=981",
            "https://music.apple.com/song/42",
            "https://open.spotify.com/track/4jCfaVz7SkHjUGTAdIzOZK",
            "https://tidal.com/browse/album/123",
            "https://musicbrainz.org/artist/b28eb003-6292-453d-b934-607123a29e46",
            "https://tv.apple.com/us/search?term=The+Matrix",
            "https://music.apple.com/search?term=A%26B",
            "https://www.justwatch.com/uk/search?q=The+Matrix",
            "https://play.google.com/store/search?c=books&q=Ali",
            "https://search.worldcat.org/search?q=John",
            "https://www.youtube.com/results?search_query=Sports",
            "https://open.spotify.com/search/A%20B",
            "https://bandcamp.com/search?q=Jazz"
        ] {
            XCTAssertTrue(NativePublisherLinks.permitsPublisher(try XCTUnwrap(URL(string: address))), address)
            XCTAssertFalse(NativePublisherLinks.permitsPublisher(try XCTUnwrap(URL(string: address + "&token=abc"))))
        }
        for address in [
            "https://www.espn.com.example.org/nfl/game/_/gameId/123",
            "https://www.espn.com/nfl/game/_/gameId/123?token=abc",
            "https://www.nfl.com/ways-to-watch?zip=12345",
            "https://www.twitch.tv/primevideo?token=abc",
            "https://www.twitch.tv/another",
            "https://www.primevideo.com/detail/0123456789ABCDEFGHIJKLMNO",
            "https://www.primevideo.com/detail/0123456789ABCDEFGHIJKLMNOP/",
            "https://www.amazon.com/gp/video/detail/B01234abcd",
            "https://www.amazon.com/gp/video/detail/A01234ABCD",
            "https://www.amazon.com/gp/video/detail/B01234ABCD?token=abc",
            "https://www.amazon.com.invalid/gp/video/detail/B01234ABCD",
            "https://www.themoviedb.org/movie/0/watch",
            "https://www.themoviedb.org/tv/42/watch?locale=uk",
            "https://tv.apple.com/search?term=Test&next=abc",
            "https://www.justwatch.com/us/search?token=x",
            "https://music.apple.com/gb/album/47?i=1&i=2",
            "https://music.apple.com/gb/artist/47?i=1",
            "https://open.spotify.com/search/../login",
            "https://open.spotify.com/album/not-an-id",
            "https://play.google.com/store/search?c=apps&q=Test",
            "https://itunes.apple.com/us/movie/id1#token",
            "https://user@itunes.apple.com/us/movie/id1",
            "https://itunes.apple.com.invalid/us/movie/id1",
            "https://itunes.apple.com/lookup?id=42&country=US",
            "http://itunes.apple.com/us/movie/id1"
        ] {
            XCTAssertFalse(NativePublisherLinks.permitsPublisher(try XCTUnwrap(URL(string: address))), address)
        }
    }

    func testCatalogDestinationsRequireAnExactTitleWithoutCredentials() throws {
        for path in ["https://books.apple.com/ca/book/id123", "https://books.apple.com/us/audiobook/id23",
                     "https://podcasts.apple.com/gb/podcast/id123", "https://www.netflix.com/title/123",
                     "https://tv.apple.com/us/movie/test/umc.cmc.abc"] {
            XCTAssertTrue(NativePublisherLinks.permitsPublisher(try XCTUnwrap(URL(string:path))), path)
            XCTAssertFalse(NativePublisherLinks.permitsPublisher(try XCTUnwrap(URL(string:path + "?token=value"))))
        }
        for path in ["https://www.netflix.com/login", "https://tv.apple.com/redirect",
                     "https://books.apple.com.invalid/us/book/id123", "https://foo@books.apple.com/us/book/id123"] {
            XCTAssertFalse(NativePublisherLinks.permitsPublisher(try XCTUnwrap(URL(string:path))), path)
        }
    }

    func testPodcastPublisherIsLimitedToShowAndEpisodeURLs() throws {
        let page = "https://podcasts.apple.com/us/podcast/series-one/id123"
        for path in [page, page + "?i=123"] {
            XCTAssertTrue(NativePublisherLinks.permitsPublisher(try XCTUnwrap(URL(string: path))))
        }
        for path in [page + "?redirect=1", page + "/other", "https://podcasts.apple.com/"] {
            XCTAssertFalse(NativePublisherLinks.permitsPublisher(try XCTUnwrap(URL(string: path))))
        }
    }

    func testPublisherRequiresReviewedHTTPSHostAndRejectsCredentials() throws {
        for address in ["https://archive.org/details/abc",
                        "https://incompetech.com/music/royalty-free/index.html?isrc=USUAN1400037"] {
            XCTAssertTrue(NativePublisherLinks.permitsPublisher(try XCTUnwrap(URL(string: address))))
        }
        for address in ["https://archive.org.example.com/", "https://user:secret@archive.org/",
                        "https://archive.org/?token=secret", "https://archive.org/#secret",
                        "https://incompetech.com/music/royalty-free/index.html?isrc=USUAN1400037&token=value",
                        "https://archive.org:444/", "http://archive.org/", "bluefin://connect"] {
            XCTAssertFalse(NativePublisherLinks.permitsPublisher(try XCTUnwrap(URL(string: address))))
        }
    }

    func testPublisherArtUsesOnlyBoundedCatalogIdentities() {
        var fields: [String:Any] = ["sourceId":"gutenberg", "itemId":"ebook-11", "enabled":true, "freeLibrariesEnabled":true]
        XCTAssertEqual(GPUIPublisherCover.url(fields)?.absoluteString,"https://www.gutenberg.org/cache/epub/11/pg11.cover.medium.jpg")
        for id in ["ebook-0","ebook-11#x","ebook-11\n","ebook-012","archive-text","ebook-1234567890"] {
            fields["itemId"] = id
            XCTAssertNil(GPUIPublisherCover.url(fields))
        }
        fields["sourceId"] = "internet-archive"
        fields["itemId"] = "archive-abc.4"
        XCTAssertEqual(GPUIPublisherCover.url(fields)?.absoluteString,"https://archive.org/services/img/abc.4")
        for (name, value) in [("itemId","archive-.."),("itemId","archive-a/b"),("token","unexpected"),("enabled", "true")] {
            var invalid = fields
            invalid[name] = value
            XCTAssertNil(GPUIPublisherCover.url(invalid))
        }
    }

    func testHomeWaitsForRemainingRowsAndKeepsTheVisibleHandle() async throws {
        let store = LibraryStore(loadSession:{ nil }, clearSession:{})
        store.preview = true
        store.loading = true
        store.home = HomePage(resume:[], latest:[], nextUp:[MediaItem(Id:"a", Name:"First", Type:"Episode")])
        let library = GPUILibrary(store)
        func read(_ settled: Bool) async throws -> [String:Any] {
            let input = try JSONSerialization.data(withJSONObject:["op":"page", "shelf":"Home", "start":0,
                                                                    "query":"", "settled":settled])
            let reply = try await library.respond(input)
            return try XCTUnwrap(JSONSerialization.jsonObject(with:reply.data) as? [String:Any])
        }
        let initial = try await read(false)
        XCTAssertEqual(initial["refreshing"] as? Bool, true)
        let initialKey = try XCTUnwrap((initial["items"] as? [[String:String]])?.first?["key"])
        let refresh = Task { @MainActor in
            await Task.yield()
            store.home.latest = [MediaItem(Id:"b",Name:"Late",Type:"Movie")]
            store.loading = false
        }
        let result = try await read(true)
        await refresh.value
        XCTAssertNil(result["refreshing"])
        let rows = try XCTUnwrap(result["items"] as? [[String:String]])
        XCTAssertEqual(rows.count,2)
        XCTAssertEqual(rows.first?["key"],initialKey)
    }

    func testMusicAssistantCannotOpenForAnAbsentPreviewOrRetiredAccount() async throws {
        let store = LibraryStore(loadSession: { nil }, clearSession: {})
        let library = GPUILibrary(store)
        let opened = XCTNSNotificationExpectation(name: Notification.Name("BluefinOpenMusicAssistant"), object: store)
        opened.isInverted = true
        for request in [#"{"op":"musicAssistant"}"#, #"{"op":"musicAssistant","server":"https://example.invalid"}"#] {
            do {
                _ = try await library.respond(Data(request.utf8))
                XCTFail("A renderer opened Music Assistant without an authorized account")
            } catch {}
        }
        store.preview = true
        do {
            _ = try await library.respond(Data(#"{"op":"musicAssistant"}"#.utf8))
            XCTFail("Preview opened a private Music Assistant presentation")
        } catch {}
        library.close()
        do {
            _ = try await library.respond(Data(#"{"op":"musicAssistant"}"#.utf8))
            XCTFail("A retired presentation opened Music Assistant")
        } catch {}
        await fulfillment(of: [opened], timeout: 0.05)
    }

    func testAudioMetadataIsScopedAndFavoritesRequireAuthorizedIssuedAudio() async throws {
        let store = LibraryStore(loadSession: { nil }, clearSession: {})
        store.preview = true
        var audio = MediaItem(Id: "never-export-this-audio-id", Name: "A song", Type: "Audio")
        audio.UserData = UserData(LastPlayedDate: "2026-12-27T04:00:00.123Z", IsFavorite: true)
        audio.ProviderIds = ["AppleMusic": "123", "token": "never-export-this-secret"]
        store.home = HomePage(resume: [audio], latest: [], nextUp: [])
        let library = GPUILibrary(store)
        let reply = try await library.respond(Data(#"{"op":"page","shelf":"Home","start":0,"query":""}"#.utf8))
        let rows = try XCTUnwrap((JSONSerialization.jsonObject(with: reply.data) as? [String: Any])?["items"] as? [[String: String]])
        let row = try XCTUnwrap(rows.first)
        XCTAssertEqual(row["favorite"], "true")
        XCTAssertEqual(row["playedAt"], "2026-12-27T04:00:00Z")
        XCTAssertEqual(row["appleMusicId"], "123")
        XCTAssertEqual(row["musicId"]?.count, 64)
        XCTAssertFalse(String(decoding: reply.data, as: UTF8.self).contains("never-export"))
        let key = try XCTUnwrap(row["key"])
        for request: [String: Any] in [
            ["op": "favorite", "key": key, "value": false], // Preview has no authenticated account.
            ["op": "favorite", "key": UUID().uuidString, "value": true],
            ["op": "favorite", "key": key, "value": "true"]
        ] {
            do {
                _ = try await library.respond(JSONSerialization.data(withJSONObject: request))
                XCTFail("An unauthorized favorite mutation was accepted")
            } catch {}
        }
        XCTAssertTrue(store.home.resume.first?.UserData?.IsFavorite == true)
        library.close()
        do {
            _ = try await library.respond(JSONSerialization.data(withJSONObject: ["op": "favorite", "key": key, "value": false]))
            XCTFail("A closed presentation mutated favorites")
        } catch {}
    }

    func testProjectedLibraryRejectsUnissuedKeysExpiredAccountsAndArbitraryActions() async throws {
        let store = LibraryStore(loadSession: { nil }, clearSession: {})
        store.preview = true
        var item = MediaItem(Id:"never-export-this-id",Name:"A series",Type:"Series")
        item.ProviderIds = ["token":"never-export-this-secret"]
        store.home = HomePage(resume:[item], latest:[item], nextUp:[])
        let library = GPUILibrary(store)
        let input = Data(#"{"op":"page","shelf":"Home","start":0,"query":""}"#.utf8)
        let reply = try await library.respond(input)
        let result = String(decoding:reply.data,as:UTF8.self)
        XCTAssertFalse(result.contains("never-export"))
        let rows = try XCTUnwrap((JSONSerialization.jsonObject(with:reply.data) as? [String:Any])?["items"] as? [[String:String]])
        XCTAssertEqual(rows.count,1)
        XCTAssertEqual(rows.first?["title"],"A series")
        XCTAssertNotNil(UUID(uuidString:rows.first?["key"] ?? ""))
        for request in [#"{"op":"discover","query":"m"}"#,
                        #"{"op":"requestForm","key":"00000000-0000-0000-0000-000000000010"}"#,
                        #"{"op":"sendRequest","key":"00000000-0000-0000-0000-000000000010","confirmed":true,"selections":[]}"#,
                        #"{"op":"play","key":"never-export-this-id"}"#,
                        #"{"op":"art","key":"https://example.com/"}"#,
                        #"{"op":"public","input":{"operation":"homeResume"}}"#,
                        #"{"op":"public","input":{"operation":"publicSportsDirectory","token":"bad"}}"#] {
            do { _ = try await library.respond(Data(request.utf8)); XCTFail("Unexpected permission") } catch {}
        }
        library.close()
        do { _ = try await library.respond(input); XCTFail("Closed account returned media") } catch {}
    }
}
#endif
