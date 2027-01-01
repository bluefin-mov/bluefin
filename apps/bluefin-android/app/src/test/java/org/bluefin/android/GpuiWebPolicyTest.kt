package org.bluefin.android

import android.view.KeyEvent
import java.security.MessageDigest
import java.util.Base64
import org.json.JSONObject
import org.json.JSONTokener
import org.junit.Assert.*
import org.junit.Test

class GpuiWebPolicyTest {
    private val policy = GpuiWebPolicy("")
    private val local = "https://appassets.androidplatform.net"

    @Test fun gameFileSelectionUsesPerFormatLimits() {
        assertTrue(gpuiGameFile("test.CH8", 3584))
        assertFalse(gpuiGameFile("test.ch8.exe", 200))
        assertFalse(gpuiGameFile("test.ch8", 3585))
        assertFalse(gpuiGameFile("test.ch8", -1))
        assertFalse(gpuiGameFile(null, 10))
        assertTrue(gpuiGameFile("handheld.GBC", 8388608))
        assertTrue(gpuiGameFile("handheld.gb", 32768))
        assertFalse(gpuiGameFile("handheld.gb", 32769))
        assertFalse(gpuiGameFile("handheld.gb", 16777216))
        assertTrue(gpuiGameFile("program.NES", 16400))
        assertTrue(gpuiGameFile("program.nes", 2097168))
        assertFalse(gpuiGameFile("program.nes", 16399))
        assertFalse(gpuiGameFile("program.nes", 2097169))
        assertTrue(gpuiGameFile("maze.Bluefin-Level", 4096))
        assertFalse(gpuiGameFile("maze.bluefin-level", 4097))
        for (name in listOf(".nes", "../program.nes", "dir\\file.nes", "test.nes.zip", "test.gb", "test.exe")) {
            assertFalse(gpuiGameFile(name, 24592))
        }
    }

    @Test fun gameLinksRequireAnExactOfficialDestinationAndAnExplicitGesture() {
        for (link in listOf("https://www.retroarch.com/?page=platforms", "https://www.ppsspp.org/download/",
            "https://dolphin-emu.org/download/")) assertFalse(policy.publisher(link, true, true))
        for (link in listOf("https://moonlight-stream.org/",
            "https://store.steampowered.com/remoteplay/", "https://docs.lizardbyte.dev/projects/sunshine/latest/",
            "https://bluefin.mov/#games")) {
            assertTrue(link, policy.publisher(link, true, true))
            assertFalse(policy.publisher(link, false, true))
            assertFalse(policy.publisher(link, true, false))
            assertFalse(policy.publisher(link + "?next=elsewhere", true, true))
        }
    }

    @Test fun sharedPlayerCanReadEveryRoomAndOnlyThePackagedNames() {
        val images = listOf("coast", "textiles", "moon-print") +
            (0..10).flatMap { listOf("seat-$it", "upright-$it") }
        for (name in images) {
            val file = "$name.webp"
            val asset = policy.route("$local/gpui/$file", "GET", false)
            assertEquals(file, asset.file)
            assertEquals("image/webp", asset.mime)
        }
        assertEquals("application/octet-stream", policy.route("$local/gpui/lunar.bin", "GET", false).mime)
        for (path in listOf("seat-11.webp", "seat-00.webp", "upright--1.webp", "coast.webp?v=1", "../lunar.bin")) {
            assertSame(GpuiRoute.DENY, policy.route("$local/gpui/$path", "GET", false))
        }
    }

    @Test fun radioStationsRequirePublicMediaDestinations() {
        val catalog = "https://all.api.radio-browser.info/json/stations/search?hidebroken=true&limit=100&offset=0&order=votes&reverse=true&name=FM"
        assertSame(GpuiRoute.NETWORK, policy.route(catalog, "GET", false))
        assertSame(GpuiRoute.DENY, policy.route("$catalog&extra=1", "GET", false))
        val station = "https://stream.example.org/fm"
        assertSame(GpuiRoute.NETWORK, policy.route(station, "GET", false, destination = "video"))
        assertSame(GpuiRoute.DENY, policy.route(station, "GET", false))
        assertSame(GpuiRoute.DENY, policy.route(station, "GET", false, destination = "script"))
        assertSame(GpuiRoute.DENY, policy.route(station, "GET", true, destination = "video"))
        assertSame(GpuiRoute.DENY, policy.route(station, "GET", false, setOf("Cookie"), "video"))
        assertSame(GpuiRoute.DENY, policy.route("https://127.0.0.1/fm", "GET", false, destination = "audio"))
    }

    @Test fun publicCreditsAreReadOnlyAndNeverCarryCredentials() {
        val api = "https://en.wikipedia.org/w/api.php?action=query&format=json&formatversion=2&origin=*&pageids=30007"
        val graph = "https://query.wikidata.org/sparql?format=json&query=SELECT+DISTINCT+%3Fitem"
        for (url in listOf(api, graph, "https://upload.wikimedia.org/wikipedia/en/d/db/The_Matrix.png")) {
            assertSame(url, GpuiRoute.NETWORK, policy.route(url, "GET", false))
            assertSame(GpuiRoute.DENY, policy.route(url, "GET", false, setOf("Authorization")))
            assertSame(GpuiRoute.DENY, policy.route(url, "POST", false))
            assertSame(GpuiRoute.DENY, policy.route(url, "GET", true))
            assertSame(GpuiRoute.DENY, policy.route(url + "&extra=1", "GET", false))
        }
        assertTrue(policy.publisher("https://en.wikipedia.org/?curid=30007", true, true))
        assertFalse(policy.publisher("https://en.wikipedia.org/?curid=30007", true, false))
    }

    @Test fun availabilityLinksAreGestureOnlyAndPriceReadsAreExactAndAnonymous() {
        val lookup = "https://itunes.apple.com/lookup?id=42&country=US"
        assertSame(GpuiRoute.NETWORK, policy.route(lookup, "GET", false))
        assertSame(GpuiRoute.DENY, policy.route(lookup, "GET", true))
        assertSame(GpuiRoute.DENY, policy.route(lookup, "GET", false, setOf("Cookie")))
        assertSame(GpuiRoute.DENY, policy.route(lookup, "POST", false))
        assertSame(GpuiRoute.DENY, policy.route(lookup + "&next=1", "GET", false))
        for (link in listOf(
            "https://www.espn.com/nfl/game/_/gameId/123/teams",
            "https://www.espn.com/golf/leaderboard?tournamentId=123",
            "https://www.nfl.com/ways-to-watch",
            "https://www.foxsports.com/live",
            "https://www.amazon.com/salp/tnf",
            "https://www.amazon.com/gp/video/detail/B0ABCDEFGH",
            "https://www.primevideo.com/detail/ABCDEFGHIJKLMNOPQRSTUVWXYZ",
            "https://www.twitch.tv/primevideo",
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
        )) {
            assertTrue(link, policy.publisher(link, true, true))
            assertFalse(policy.publisher(link, true, false))
            assertFalse(policy.publisher(link, false, true))
            assertFalse(policy.publisher(link + "&token=abc", true, true))
            assertSame(link, GpuiRoute.DENY, policy.route(link, "GET", false))
        }
        for (link in listOf(
            "https://www.espn.com.invalid.example/nfl/game/_/gameId/123",
            "https://www.espn.com/nfl/../game/_/gameId/123",
            "https://www.nfl.com/ways-to-watch?zip=12345",
            "https://www.amazon.com/gp/video/detail/B0ABCDEFGH/more",
            "https://www.primevideo.com/detail/ABC",
            "https://www.twitch.tv/someoneelse",
            "https://www.twitch.tv/primevideo?redirect=example.org",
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
        )) assertFalse(link, policy.publisher(link, true, true))
    }

    @Test fun storeMetadataReadsAndTitleHandoffsAreDistinct() {
        val search = "https://itunes.apple.com/search?term=A&country=US&media=ebook&entity=ebook&limit=30"
        for (url in listOf(search, "https://is5-ssl.mzstatic.com/image/thumb/Publication123/v4/ab/cd/600x600bb.jpg",
            "https://image.tmdb.org/t/p/w342/example.jpg", "https://dn012345.us.archive.org/0/items/book/track.mp3")) {
            assertSame(url, GpuiRoute.NETWORK, policy.route(url, "GET", false))
            assertSame(GpuiRoute.DENY, policy.route(url, "GET", false, setOf("Authorization")))
            assertSame(GpuiRoute.DENY, policy.route(url, "GET", true))
            assertFalse(policy.publisher(url, true, true))
        }
        for (url in listOf("https://books.apple.com/gb/book/id234", "https://podcasts.apple.com/us/podcast/id123",
            "https://www.netflix.com/title/123", "https://tv.apple.com/us/movie/example/umc.cmc.abc")) {
            assertTrue(url, policy.publisher(url, true, true))
            assertFalse(policy.publisher(url, true, false))
            assertFalse(policy.publisher(url + "?token=abc", true, true))
        }
        for (invalid in listOf(search + "&extra=1", search.replace("entity=ebook", "entity=user"),
            "https://image.tmdb.org/t/p/w342/../a.jpg", "https://archive.org.invalid/0/items/book/track.mp3")) {
            assertSame(GpuiRoute.DENY, policy.route(invalid, "GET", false))
        }
    }

    @Test fun podcastReadsArePublicScopedAndSeparateFromPublisherNavigation() {
        val lookup = "https://itunes.apple.com/lookup?id=123&entity=podcastEpisode&limit=30"
        val art = "https://is1-ssl.mzstatic.com/image/thumb/Podcasts123/v4/ab/cd/160x160bb.jpg"
        val page = "https://podcasts.apple.com/us/podcast/series-one/id123?i=345"
        for (url in listOf(lookup, art,
            "https://www3.nhk.or.jp/nhkworld/lesson/en/mp3/lesson-1.mp3",
            "https://www3.nhk.or.jp/nhkworld/upld/medias/en/radio/news/news.mp3",
            "https://voa-audio.voanews.eu/vle/2026/02/05/episode.mp3",
            "https://cdn.eso.org/videos/hd_and_apple/v01.m4v",
            "https://media.podcasts.ox.ac.uk/history/example/episode1.mp4")) {
            assertSame(url, GpuiRoute.NETWORK, policy.route(url, "GET", false))
            assertSame(GpuiRoute.DENY, policy.route(url, "GET", true))
            assertSame(GpuiRoute.DENY, policy.route(url, "GET", false, setOf("Cookie")))
            assertSame(GpuiRoute.DENY, policy.route(url + "?next=1", "GET", false))
        }
        for (url in listOf(page, art.replace("ab/", "../"), art.replace("ab/", "%2e%2E/"),
            lookup.replace("30", "200"))) assertSame(GpuiRoute.DENY, policy.route(url, "GET", false))
        assertTrue(policy.publisher(page, true, true))
        assertFalse(policy.publisher(page, true, false))
        assertFalse(policy.publisher(page + "&next=123", true, true))
    }

    @Test fun entryAndModulesAreExactAndFrameBound() {
        assertEquals("$local/gpui/index.html", policy.entry)
        assertEquals(GpuiRoute.INDEX, policy.route(policy.entry, "GET", true))
        assertEquals(GpuiRoute.DENY, policy.route(policy.entry, "GET", false))
        for (route in listOf(GpuiRoute.MODULE, GpuiRoute.WASM, GpuiRoute.MESH_POLICY)) {
            val url = "$local/gpui/" + route.file
            assertEquals(route, policy.route(url, "GET", false))
            assertEquals(GpuiRoute.DENY, policy.route(url, "GET", true))
            assertEquals(GpuiRoute.DENY, policy.route(url, "POST", false))
        }
        assertEquals("application/json", GpuiRoute.MESH_POLICY.mime)
        assertEquals(GpuiRoute.DENY, policy.route("$local/gpui/mesh-policy.json?different", "GET", false))
        assertEquals(GpuiRoute.DENY, policy.route("$local/gpui/another-policy.json", "GET", false))
        assertEquals("application/wasm", GpuiRoute.WASM.mime)
        assertEquals("text/javascript", GpuiRoute.MODULE.mime)
    }

    @Test fun connectAcceptsOnlyAnEmptySignalFromTheCurrentPackagedPage() {
        val configured = GpuiWebPolicy("https://public.bluefin.org:443/")
        for (host in listOf(policy, configured)) {
            assertTrue(host.acceptsConnect(host.entry, "", false))
            assertFalse(host.acceptsConnect(host.entry, "", true))
            for (payload in listOf(null, " ", "connect", "{}", "bluefin://connect/code")) {
                assertFalse(host.acceptsConnect(host.entry, payload, false))
            }
            for (other in listOf(null, "about:blank", host.origin, host.worker, host.entry + "?a", host.entry + "#b",
                host.origin + ".other.org/gpui/index.html", host.entry.replace("https:", "http:"))) {
                assertFalse(host.acceptsConnect(other, "", false))
            }
        }
        assertFalse(policy.acceptsConnect(configured.entry, "", false))
        assertFalse(configured.acceptsConnect(policy.entry, "", false))
    }

    @Test fun connectBindingIsScopedToTheTopDocumentBeforeRustStarts() {
        val index = """<script type="module">await import('./bluefin_gpui.js')</script>"""
        for (host in listOf(policy, GpuiWebPolicy("https://public.bluefin.org"))) {
            val document = GpuiDocument(index, "", host)
            val prefix = document.html.substringBefore("await import")
            assertTrue("window === window.top && location.href === '${host.entry}'" in prefix)
            assertTrue("dataset.bluefinAndroid = 'true'" in prefix)
            assertTrue("window.addEventListener('bluefin-connect'" in prefix)
            assertTrue("window.addEventListener('bluefin-remote'" in prefix)
            assertTrue("location.href === '${host.entry}' && navigator.userActivation?.isActive) port.postMessage('remote')" in prefix)
            assertTrue("port.postMessage('')" in prefix)
            assertTrue("window.bluefinOpenYouTube" in prefix)
            assertTrue("!navigator.userActivation?.isActive" in prefix)
            assertTrue("port.postMessage('youtube:' + url)" in prefix)
            assertTrue("port.postMessage('highlights')" in prefix)
            assertTrue("frame-src 'none';" in document.csp)
            assertTrue("frame-ancestors 'none';" in document.csp)
        }
    }

    @Test fun arbitraryLocalPathsAndLookalikeOriginsNeverReachDiskOrNetwork() {
        for (url in listOf(
            "$local/gpui/../legal/first-party/LICENSE", "$local/gpui/%2e%2e/secret", "$local/gpui/font-notices.txt",
            "$local/gpui/bluefin_gpui.js?version=1", "$local/gpui/bluefin_gpui_bg.wasm#x", "$local.evil.org/gpui/index.html",
            "$local@other.org/gpui/index.html", "https://name@appassets.androidplatform.net/gpui/index.html",
            "file:///android_asset/gpui/index.html", "content://org.bluefin.android/secret",
            "javascript:alert(1)", "data:text/html,foo", "http://127.0.0.1/")) {
            for (main in listOf(true, false)) assertEquals(url, GpuiRoute.DENY, policy.route(url, "GET", main))
        }
    }

    @Test fun generatedImportsKeepTheirRelativePathsAndCannotEscapeTheBundle() {
        val base = "$local/gpui/"
        val packagePath = "snippets/bluefin-universal-198e9201e2dda57b/"
        val gpui = "snippets/bluefin-gpui-353965cf24cf1788/"
        for (file in listOf("media-worker.js", packagePath + "inline0.js", packagePath + "web-player.js",
            gpui + "site/sports-player.js")) {
            val route = policy.route(base + file, "GET", false)
            assertEquals(file, route.file)
            assertEquals("text/javascript", route.mime)
            assertEquals(GpuiRoute.DENY, policy.route(base + file, "GET", true))
            assertEquals(GpuiRoute.DENY, policy.route(base + file, "POST", false))
        }
        for (bad in listOf("media-worker.js?a", "snippets/inline0.js", "snippets/other/inline0.js",
            packagePath + "../web-player.js", packagePath + "web-player.js.map",
            packagePath + "%2e%2e%2fsecret.js", packagePath + "nested/helper.js",
            packagePath + "site/sports-player.js", gpui + "site/other.js",
            gpui + "site/sports-player.js.map", gpui + "site/sports-player.js?copy",
            gpui + "site/../sports-player.js", gpui + "site%2fsports-player.js")) {
            assertEquals(GpuiRoute.DENY, policy.route(base + bad, "GET", false))
        }
    }

    @Test fun onlyTheBundledWorkerCanBeRegisteredOnTheHost() {
        val worker = "$local/gpui/media-worker.js"
        assertEquals(GpuiRoute.WORKER, policy.workerRoute(worker, "GET"))
        assertEquals(GpuiRoute.DENY, policy.workerRoute(worker, "POST"))
        assertEquals(GpuiRoute.DENY, policy.workerRoute(worker + "?v=2", "GET"))
        assertEquals(GpuiRoute.DENY, policy.workerRoute("$local/other.js", "GET"))
        assertNull(policy.workerRoute("https://www.youtube.com/sw.js", "GET"))
        assertTrue("worker-src $worker;" in policy.contentPolicy("module"))
    }

    @Test fun publicServiceIsAnExplicitExactSameOriginPost() {
        val read = "/Bluefin/Public/v1/read"
        for (invalid in listOf("", local, "https://user@media.org", "http://media.org", "https://media.org:8080",
            "https://media.org/private", "https://media.org/?token=x", "https://127.0.0.1", "https://nas.local")) {
            val offline = GpuiWebPolicy(invalid)
            assertEquals(policy.entry, offline.entry)
            assertEquals(GpuiRoute.DENY, offline.route(local + read, "POST", false))
        }
        val enabled = GpuiWebPolicy("https://public.bluefin.org:443/")
        val url = "https://public.bluefin.org$read"
        assertEquals("https://public.bluefin.org/gpui/index.html", enabled.entry)
        assertEquals(GpuiRoute.NETWORK, enabled.route(url, "POST", false))
        assertEquals(GpuiRoute.DENY, enabled.route(url, "POST", true))
        assertEquals(GpuiRoute.DENY, enabled.route(url, "GET", false))
        assertEquals(GpuiRoute.DENY, enabled.route(url + "?query", "POST", false))
        assertEquals(GpuiRoute.DENY, enabled.route("https://other.org$read", "POST", false))
        assertEquals(GpuiRoute.DENY, enabled.route(policy.entry, "GET", true))
        for (header in listOf("AUTHORIZATION", "Cookie", "x-emby-token", "X-MediaBrowser-Token", "X-Api-Key")) {
            assertEquals(GpuiRoute.DENY, enabled.route(url, "POST", false, setOf(header)))
            assertEquals(GpuiRoute.DENY, enabled.route("https://archive.org/download/book/1.mp3", "GET", false, setOf(header)))
        }
    }

    @Test fun publicReadsAndMediaRejectProviderCredentialsButAllowByteRanges() {
        val enabled = GpuiWebPolicy("https://public.bluefin.org")
        val read = enabled.origin + "/Bluefin/Public/v1/read"
        val media = "https://archive.org/download/book/1.mp3"
        val playback = setOf("Range", "If-Range", "Accept", "User-Agent")
        assertEquals(GpuiRoute.NETWORK, enabled.route(media, "GET", false, playback, "audio"))
        for (header in listOf("Api-Key", "TOKEN", "Proxy-Authorization", "X-Emby-Authorization",
            "Provider-Api-KEY", "X-Session-Token", "Upstream-Authorization", "X-Forwarded-Cookie")) {
            assertEquals(header, GpuiRoute.DENY, enabled.route(read, "POST", false, setOf(header)))
            assertEquals(header, GpuiRoute.DENY, enabled.route(media, "GET", false, playback + header, "audio"))
        }
    }

    @Test fun onlyReviewedMediaAndExplicitPublisherHandoffsLeaveTheApp() {
        for (url in listOf("https://video.blender.org/object-storage/web_videos/movie.mp4",
            "https://stream.radioparadise.com/aac-320", "https://streams.prd.commavservices.eu/live/ebs/index.m3u8",
            "https://archive.org/download/edition/one.mp3")) {
            assertEquals(GpuiRoute.NETWORK, policy.route(url, "GET", false))
            assertEquals(GpuiRoute.DENY, policy.route(url, "GET", true))
            assertEquals(GpuiRoute.DENY, policy.route(url, "POST", false))
        }
        val publisher = "https://www.gutenberg.org/ebooks/1342"
        assertTrue(policy.publisher(publisher, true, true))
        assertTrue(policy.publisher("https://incompetech.com/music/royalty-free/index.html?isrc=USUAN1400037", true, true))
        assertFalse(policy.publisher(publisher, true, false))
        assertFalse(policy.publisher(publisher, false, true))
        assertEquals(GpuiRoute.DENY, policy.route(publisher, "GET", false))
        for (url in listOf("https://video.blender.org.unreviewed.org/watch", "https://user@archive.org/details/work",
            "http://archive.org/details/work", "https://archive.org:1234/download/work",
            "https://archive.org/download/work?token=secret", "https://archive.org/details/work?x-emby-token=secret",
            "https://archive.org/details/work?anything=secret", "intent://archive.org/", policy.entry)) {
            assertFalse(policy.publisher(url, true, true))
            assertEquals(GpuiRoute.DENY, policy.route(url, "GET", false))
        }
    }

    @Test fun gpuiThumbnailsAndTeamLogosAreNotNavigationOrMediaOrigins() {
        val thumbnail = "https://i.ytimg.com/vi/sdqmf-ZuWJ4/mqdefault.jpg"
        val logo = "https://a.espncdn.com/i/teamlogos/nba/500/scoreboard/ny.png"
        for (url in listOf(logo, thumbnail)) {
            assertEquals(GpuiRoute.NETWORK, policy.route(url, "GET", false))
            assertEquals(GpuiRoute.DENY, policy.route(url, "GET", true))
            assertEquals(GpuiRoute.DENY, policy.route(url, "GET", false, setOf("Cookie")))
            assertEquals(GpuiRoute.DENY, policy.route(url + "?query", "GET", false))
            assertFalse(policy.publisher(url, true, true))
        }
        for (bad in listOf(logo.replace("nba", ".."), logo.replace("nba", "%2e%2e"),
            logo.replace(".png", ".svg"), logo.replace("espncdn.com", "example.org"),
            thumbnail.replace("sdqmf-ZuWJ4", "bad"), thumbnail.replace(".jpg", ".js"),
            thumbnail.replace("i.ytimg.com", "i.ytimg.com.evil.org"))) {
            assertEquals(bad, GpuiRoute.DENY, policy.route(bad, "GET", false))
        }
    }

    @Test fun anonymousYouTubeReadsStayWithThePackagedService() {
        val host = GpuiWebPolicy("https://public.bluefin.org")
        val base = host.origin + "/Bluefin/Public/YouTube/"
        for (suffix in listOf("Highlights", "Catalog/channel/UCLA_DiR1FfKNvjuUpBHmylQ", "Catalog/handle/caf%C3%A9",
            "Catalog/playlist/PLC77007E23FF423C6?cursor=" + "a".repeat(32))) {
            val url = base + suffix
            assertEquals(GpuiRoute.NETWORK, host.route(url, "GET", false))
            assertEquals(GpuiRoute.DENY, host.route(url, "GET", true))
            assertEquals(GpuiRoute.DENY, host.route(url, "GET", false, setOf("Authorization")))
            assertEquals(GpuiRoute.DENY, host.route(url, "POST", false))
            assertEquals(GpuiRoute.DENY, policy.route(url, "GET", false))
        }
        for (suffix in listOf("Highlights?extra=1", "Catalog/handle/a%2Fb", "Catalog/handle/.", "Catalog/handle/a?cursor=x",
            "Catalog/channel/invalid", "Catalog/playlist/WL", "Search?q=query", "video/sdqmf-ZuWJ4")) {
            assertEquals(suffix, GpuiRoute.DENY, host.route(base + suffix, "GET", false))
        }
    }

    @Test fun nativeOptOutsAndRemovalsAreSeededWithoutPrivateSources() {
        val access = FreeLibraryAccess(false, setOf("blender", "custom-private"), "unselected",
            removedItems = setOf("blender/sample-bunny", "custom-private/hidden"))
        val seed = gpuiSourceSeed(access, false)
        assertFalse("private" in seed)
        assertTrue("'bluefin.freeTV.enabled', 'false'" in seed)
        val prefs = JSONObject(JSONTokener(seed.substringAfter("'bluefin.freeLibraries.v1', ")).nextValue() as String)
        assertFalse(prefs.getBoolean("enabled"))
        assertFalse(prefs.getJSONObject("sourceOverrides").getBoolean("blender"))
        assertTrue(prefs.getJSONObject("sourceOverrides").getBoolean("loc"))
        assertEquals("unselected", prefs.getString("country"))
        assertEquals("blender|sample-bunny", prefs.getJSONArray("removedItemIds").getString(0))
        val tooMany = access.copy(removedItems = (1..2001).map { "loc/loc-$it" }.toSet())
        assertThrows(IllegalArgumentException::class.java) { gpuiSourceSeed(tooMany, true) }
    }

    @Test fun startupProbeWaitsForTheConfiguredDocumentBeforeTestingGraphics() {
        for (host in listOf(policy, GpuiWebPolicy("https://public.bluefin.org"))) {
            val js = host.startupProbe
            val pending = js.substringBefore("return 0")
            assertTrue(pending.contains("location.href !== '${host.entry}'"))
            assertTrue(pending.contains("document.readyState === 'loading'"))
            val committed = js.substringAfter("return 0", "")
            assertTrue(committed.contains("!window.isSecureContext || !window.WebAssembly"))
            assertTrue(committed.contains("body > canvas") && committed.contains("body > textarea"))
        }
    }

    @Test fun tvLayoutOnlyComesFromThePackagedDocumentAndIsCoveredByItsScriptPolicy() {
        val html = """<script type="module">await import('./bluefin_gpui.js')</script>"""
        val tv = GpuiDocument(html,"",policy,television = true)
        val phone = GpuiDocument(html,"",policy)
        assertTrue(tv.html.contains("dataset.bluefinTv = 'true'"))
        assertFalse(phone.html.contains("bluefinTv"))
        assertFalse(tv.csp == phone.csp)
    }

    @Test fun gameRelayProbesAreOnlyPublicGets() {
        for (name in listOf("use1-1", "usw1-1")) {
            val url = "https://$name.relay.n0.iroh.link/ping"
            assertEquals(GpuiRoute.NETWORK, policy.route(url, "GET", false))
            assertEquals(GpuiRoute.DENY, policy.route(url, "POST", false))
            assertEquals(GpuiRoute.DENY, policy.route(url, "GET", true))
            assertEquals(GpuiRoute.DENY, policy.route(url, "GET", false, setOf("Authorization")))
            assertEquals(GpuiRoute.DENY, policy.route("$url/other", "GET", false))
        }
    }

    @Test fun scriptHashCoversTheExactModuleAndNoNetworkScriptSourceIsAdded() {
        val index = "<script type=\"module\">\r\nawait import('./bluefin_gpui.js')\r\n</script>"
        val seed = gpuiSourceSeed(FreeLibraryAccess(true, emptySet(), "US"), true)
        val document = GpuiDocument(index, seed, policy)
        val module = document.html.substringAfter("<script type=\"module\">").substringBefore("</script>")
        assertTrue(module.startsWith(seed))
        val hash = Base64.getEncoder().encodeToString(MessageDigest.getInstance("SHA-256").digest(module.toByteArray()))
        assertTrue("script-src 'self' 'wasm-unsafe-eval' 'sha256-$hash';" in document.csp)
        val expectedConnections = setOf(
            "https://use1-1.relay.n0.iroh.link/ping", "wss://use1-1.relay.n0.iroh.link/relay", "https://usw1-1.relay.n0.iroh.link/ping", "wss://usw1-1.relay.n0.iroh.link/relay",
            "'self'", "https://video.blender.org/lazy-static/thumbnails/",
            "https://all.api.radio-browser.info/json/stations/search",
            "https://en.wikipedia.org/w/api.php", "https://query.wikidata.org/sparql",
            "https://upload.wikimedia.org/wikipedia/", "https://thumb.wikimedia.org/wikipedia/",
            "https://i.ytimg.com/vi/", "https://a.espncdn.com/i/teamlogos/",
            "https://itunes.apple.com/lookup", "https://itunes.apple.com/search",
            "https://image.tmdb.org/t/p/",
        ) + (1..5).map { "https://is$it-ssl.mzstatic.com/image/thumb/" }
        val connections = document.csp.substringAfter("connect-src ").substringBefore(";").split(" ").toSet()
        assertEquals(expectedConnections, connections)
        assertTrue("https://*.archive.org" in document.csp.substringAfter("media-src ").split(" "))
        assertTrue("default-src 'none';" in document.csp)
        assertThrows(IllegalArgumentException::class.java) { GpuiDocument("<html/>", seed, policy) }
    }

    @Test fun remoteSelectionAndMenuUseTheExistingRustKeyboardActions() {
        assertEquals("x" to "KeyX", gpuiGameShortcut(KeyEvent.KEYCODE_BUTTON_X))
        assertEquals("z" to "KeyZ", gpuiGameShortcut(KeyEvent.KEYCODE_BUTTON_Y))
        assertEquals(" " to "Space", gpuiGameShortcut(KeyEvent.KEYCODE_BUTTON_SELECT))
        for (key in listOf(KeyEvent.KEYCODE_BUTTON_A, KeyEvent.KEYCODE_BUTTON_B, KeyEvent.KEYCODE_X))
            assertNull(gpuiGameShortcut(key))
        assertEquals(KeyEvent.KEYCODE_ENTER, gpuiRemoteKey(KeyEvent.KEYCODE_DPAD_CENTER))
        assertEquals(KeyEvent.KEYCODE_ENTER, gpuiRemoteKey(KeyEvent.KEYCODE_BUTTON_A))
        assertEquals(KeyEvent.KEYCODE_ESCAPE, gpuiRemoteKey(KeyEvent.KEYCODE_BUTTON_B))
        assertEquals(KeyEvent.KEYCODE_ESCAPE, gpuiRemoteKey(KeyEvent.KEYCODE_BUTTON_START))
        assertEquals(KeyEvent.KEYCODE_TAB, gpuiRemoteKey(KeyEvent.KEYCODE_MENU))
        assertEquals(KeyEvent.KEYCODE_SLASH, gpuiRemoteKey(KeyEvent.KEYCODE_SEARCH))
        for (key in listOf(KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT,
            KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_DOWN)) assertEquals(key, gpuiRemoteKey(key))
        for (key in listOf(KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_VOLUME_UP, KeyEvent.KEYCODE_A))
            assertNull(gpuiRemoteKey(key))
    }
}
