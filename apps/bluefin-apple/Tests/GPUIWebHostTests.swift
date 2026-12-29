#if os(iOS)
import XCTest
import WebKit
@testable import Bluefin

@MainActor final class GPUIWebHostTests: XCTestCase {
    private func session(onConnect: @escaping () -> Void = { XCTFail("Unexpected Connect request") }) -> GPUIWebSession {
        GPUIWebSession(onFailure: { XCTFail("GPUI failed to start") },
                       onPublisher: { _ in XCTFail("Unexpected publisher navigation") },
                       onConnect: onConnect)
    }

    func testConnectRequiresActiveMainDocumentFromSameSession() {
        let host = session()
        let entry = host.entry
        XCTAssertEqual(entry.scheme, "bluefin-gpui")
        XCTAssertTrue(host.permitsConnect(isMainFrame: true, frameURL: entry, documentURL: entry))
        XCTAssertFalse(host.permitsConnect(isMainFrame: false, frameURL: entry, documentURL: entry))
        for url in [session().entry, URL(string: "https://example.com/index.html"),
                    URL(string: entry.absoluteString + "?code=123"), URL(string: entry.absoluteString + "#other"), nil] {
            XCTAssertFalse(host.permitsConnect(isMainFrame: true, frameURL: url, documentURL: entry))
            XCTAssertFalse(host.permitsConnect(isMainFrame: true, frameURL: entry, documentURL: url))
        }
        host.active = false
        XCTAssertFalse(host.permitsConnect(isMainFrame: true, frameURL: entry, documentURL: entry))
    }

    private final class TestPage: NSObject, WKNavigationDelegate {
        let ready = XCTestExpectation(description: "Preferences test page committed")
        func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
            ready.fulfill()
        }
    }

    func testOnlyDisplayAndPublicPreferencesSurviveReopening() async throws {
        XCTAssertTrue(GPUIWebSession.validated("bluefin.gpui.navigation.v1", #"["Music","Home"]"#))
        XCTAssertTrue(GPUIWebSession.validated("bluefin.gpui.sports.v1", "[]"))
        XCTAssertTrue(GPUIWebSession.validated("bluefin.gpui.puzzles.v1", "[null,37]"))
        XCTAssertTrue(GPUIWebSession.validated("bluefin.gpui.puzzles.v1", "[[543,5,[1,2,2,0,0,0,0,0,0,0,0,0,0,0,0,0]],37]"))
        XCTAssertFalse(GPUIWebSession.validated("bluefin.gpui.puzzles.v1", #"["game.ch8",37]"#))
        XCTAssertFalse(GPUIWebSession.validated("bluefin.gpui.puzzles.v1", "[[1,0,[9]],2]"))
        XCTAssertFalse(GPUIWebSession.validated("bluefin.gpui.navigation.v1", #"["https://example.com"]"#))
        XCTAssertFalse(GPUIWebSession.validated("bluefin.gpui.topBar", "yes"))
        for mode in ["auto", "on", "off"] {
            XCTAssertTrue(GPUIWebSession.validated("bluefin.gpui.rooms", mode))
        }
        XCTAssertFalse(GPUIWebSession.validated("bluefin.gpui.rooms", "invalid"))
        XCTAssertTrue(GPUIWebSession.validated("bluefin.gpui.captions.v1", "on"))
        XCTAssertTrue(GPUIWebSession.validated("bluefin.gpui.captions.v1", "off"))
        XCTAssertFalse(GPUIWebSession.validated("bluefin.gpui.captions.v1", "[]"))
        XCTAssertTrue(GPUIWebSession.validated("bluefin.gpui.skipHolidays", "true"))
        XCTAssertFalse(GPUIWebSession.validated("bluefin.gpui.skipHolidays", "yes"))
        XCTAssertTrue(GPUIWebSession.validated("bluefin.gpui.glass", "true"))
        XCTAssertTrue(GPUIWebSession.validated("bluefin.gpui.glass", "false"))
        XCTAssertFalse(GPUIWebSession.validated("bluefin.gpui.glass", "anything"))
        XCTAssertFalse(GPUIWebSession.validated("session", "[]"))
        XCTAssertFalse(GPUIWebSession.validated("bluefin.freeLibraries.v1", #"{"enabled":true,"sourceOverrides":{},"country":"US","customSources":[]}"#))
        let suite = UUID().uuidString
        let prefs = try XCTUnwrap(UserDefaults(suiteName:suite))
        defer { prefs.removePersistentDomain(forName:suite) }
        prefs.set(#"["Music","Home"]"#, forKey:"bluefin.sharedUI.bluefin.gpui.navigation.v1")
        prefs.set("secret", forKey:"bluefin.sharedUI.session")
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        let view = WKWebView(frame: .zero, configuration: configuration)
        let page = TestPage()
        view.navigationDelegate = page
        defer { withExtendedLifetime(page) { view.navigationDelegate = nil } }
        view.loadHTMLString("<!doctype html>", baseURL: URL(string: "https://example.invalid/"))
        await fulfillment(of: [page.ready], timeout: 15)
        guard !view.isLoading else { return XCTFail("Test page still loading") }
        let values = try await view.callAsyncJavaScript(GPUIWebSession.preferenceScript(prefs) + """

            return [localStorage.getItem('bluefin.gpui.navigation.v1'), localStorage.getItem('session') ?? 'absent']
            """,arguments:[:],in:nil,contentWorld:.page)
        XCTAssertEqual(values as? [String],[#"["Music","Home"]"#,"absent"])
    }

    func testAvailabilityLinksAreLimitedToTitlePagesAndExplicitSearches() throws {
        for address in [
            "https://www.nfl.com/ways-to-watch",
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
            XCTAssertTrue(GPUIWebSession.permitsPublisher(try XCTUnwrap(URL(string: address))), address)
            XCTAssertFalse(GPUIWebSession.permitsPublisher(try XCTUnwrap(URL(string: address + "&token=abc"))))
        }
        for address in [
            "https://www.espn.com.example.org/nfl/game/_/gameId/123",
            "https://www.espn.com/nfl/game/_/gameId/123?token=abc",
            "https://www.nfl.com/ways-to-watch?zip=12345",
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
            XCTAssertFalse(GPUIWebSession.permitsPublisher(try XCTUnwrap(URL(string: address))), address)
        }
    }

    func testCatalogDestinationsRequireAnExactTitleWithoutCredentials() throws {
        for path in ["https://books.apple.com/ca/book/id123", "https://books.apple.com/us/audiobook/id23",
                     "https://podcasts.apple.com/gb/podcast/id123", "https://www.netflix.com/title/123",
                     "https://tv.apple.com/us/movie/test/umc.cmc.abc"] {
            XCTAssertTrue(GPUIWebSession.permitsPublisher(try XCTUnwrap(URL(string:path))), path)
            XCTAssertFalse(GPUIWebSession.permitsPublisher(try XCTUnwrap(URL(string:path + "?token=value"))))
        }
        for path in ["https://www.netflix.com/login", "https://tv.apple.com/redirect",
                     "https://books.apple.com.invalid/us/book/id123", "https://foo@books.apple.com/us/book/id123"] {
            XCTAssertFalse(GPUIWebSession.permitsPublisher(try XCTUnwrap(URL(string:path))), path)
        }
    }

    func testPodcastPublisherIsLimitedToShowAndEpisodeURLs() throws {
        let page = "https://podcasts.apple.com/us/podcast/series-one/id123"
        for path in [page, page + "?i=123"] {
            XCTAssertTrue(GPUIWebSession.permitsPublisher(try XCTUnwrap(URL(string: path))))
        }
        for path in [page + "?redirect=1", page + "/other", "https://podcasts.apple.com/"] {
            XCTAssertFalse(GPUIWebSession.permitsPublisher(try XCTUnwrap(URL(string: path))))
        }
    }

    func testOnlyThisSessionCanRequestItsExactAssets() throws {
        let first = session(), second = session()
        let root = first.entry.deletingLastPathComponent()
        for file in ["index.html", "bluefin_gpui.js", "bluefin_gpui_bg.wasm"] {
            let request = URLRequest(url: root.appendingPathComponent(file))
            XCTAssertEqual(first.assetName(for: request), file)
            XCTAssertNil(second.assetName(for: request))
        }
        for path in ["LICENSE", "index.html?token=value", "index.html#fragment", "nested/index.html",
                     "snippets/pkg-abcdef1234567890/.env", "snippets/pkg-abcdef1234567890/extra.js",
                     "media-worker.js?token=value", "snippets/../../index.html?test",
                     "index%2ehtml", "Bluefin/Public/v1/read", "file:///etc/hosts", "https://example.com/index.html"] {
            let url = try XCTUnwrap(URL(string: path, relativeTo: root)?.absoluteURL)
            XCTAssertNil(first.assetName(for: URLRequest(url: url)), path)
        }
        var post = URLRequest(url: first.entry)
        post.httpMethod = "POST"
        XCTAssertNil(first.assetName(for: post))
    }

    func testPublisherRequiresReviewedHTTPSHostAndRejectsCredentials() throws {
        for address in ["https://archive.org/details/abc",
                        "https://incompetech.com/music/royalty-free/index.html?isrc=USUAN1400037"] {
            XCTAssertTrue(GPUIWebSession.permitsPublisher(try XCTUnwrap(URL(string: address))))
        }
        for address in ["https://archive.org.example.com/", "https://user:secret@archive.org/",
                        "https://archive.org/?token=secret", "https://archive.org/#secret",
                        "https://incompetech.com/music/royalty-free/index.html?isrc=USUAN1400037&token=value",
                        "https://archive.org:444/", "http://archive.org/", "bluefin://connect"] {
            XCTAssertFalse(GPUIWebSession.permitsPublisher(try XCTUnwrap(URL(string: address))))
        }
    }

    func testConnectRequiresUserActivationAndRejectsPayloads() async throws {
        try XCTSkipUnless(GPUIWebSession.isBundled, "Stage the GPUI web release to exercise WebKit")
        let opened = expectation(description: "Present native Connect once")
        var count = 0
        let host = session { count += 1; opened.fulfill() }
        try await withBundledApp(host) { view in
            // Only the test running in WebKit's isolated world can model activation.
            _ = try await view.callAsyncJavaScript("""
                Object.defineProperty(navigator, 'userActivation', { value: { isActive: false } })
                window.webkit.messageHandlers.bluefinConnect.postMessage({ code: 'reject' })
                """, arguments: [:], in: nil, contentWorld: .defaultClient)
            let isolated = try await view.callAsyncJavaScript("""
                Object.defineProperty(navigator, 'userActivation', { value: { isActive: true } })
                window.dispatchEvent(new PointerEvent('pointerup'))
                window.dispatchEvent(new Event('bluefin-connect'))
                return location.protocol === 'bluefin-gpui:' && !window.webkit?.messageHandlers?.bluefinConnect
                """, arguments: [:], in: nil, contentWorld: .page)
            XCTAssertEqual(isolated as? Bool, true)
            let forged = try await GPUIWebSession.hasTrustedInput(in: view)
            XCTAssertFalse(forged, "Page script must not authorize a native playback request")
            _ = try await view.callAsyncJavaScript("navigator.userActivation.isActive = true",
                                                  arguments: [:], in: nil, contentWorld: .defaultClient)
            let trusted = try await GPUIWebSession.hasTrustedInput(in: view)
            XCTAssertTrue(trusted, "The playback bridge must await WebKit’s actual Boolean result")
            _ = try await view.evaluateJavaScript("""
                window.dispatchEvent(new CustomEvent('bluefin-connect', { detail: 'reject' }))
                """)
            XCTAssertEqual(count, 0)
            _ = try await view.evaluateJavaScript("window.dispatchEvent(new Event('bluefin-connect'))")
            await fulfillment(of: [opened], timeout: 2)
            XCTAssertEqual(count, 1)
        }
    }

    func testGameRoomRelayPolicyInInstalledDocument() async throws {
        try XCTSkipUnless(GPUIWebSession.isBundled, "Stage the GPUI web release to exercise WebKit")
        try await withBundledApp(session()) { view in
            // Read the actual document policy from a local violation. No live dial.
            let value = try await view.callAsyncJavaScript("""
                const policy = new Promise(resolve => {
                    const report = event => {
                        if (event.effectiveDirective === 'connect-src') resolve(event.originalPolicy)
                    }
                    document.addEventListener('securitypolicyviolation', report)
                    setTimeout(() => {
                        document.removeEventListener('securitypolicyviolation', report)
                        resolve('')
                    }, 2000)
                })
                try { await fetch('data:text/plain,blocked') } catch {}
                return (await policy).split(';').map(item => item.trim())
                    .find(item => item.startsWith('connect-src ')) || ''
                """, arguments: [:], in: nil, contentWorld: .page)
            let rule = try XCTUnwrap(value as? String)
            let relays = rule.split(separator: " ").map(String.init).filter { $0.contains("iroh.link") }
            XCTAssertEqual(Set(relays), [
                "https://use1-1.relay.n0.iroh.link/ping", "wss://use1-1.relay.n0.iroh.link/relay",
                "https://usw1-1.relay.n0.iroh.link/ping", "wss://usw1-1.relay.n0.iroh.link/relay"
            ])
            for wildcard in ["*", "https:", "wss:"] {
                XCTAssertFalse(rule.split(separator: " ").contains(Substring(wildcard)))
            }
        }
    }

    func testBundledRustAppStartsInWebKit() async throws {
        try XCTSkipUnless(GPUIWebSession.isBundled, "Stage the GPUI web release to exercise WebKit")
        try await withBundledApp(session()) { view in
            // Verify WebKit actually enforces CSP on our custom scheme.
            // A data URL tests connect-src without making a network request.
            let blocked = try await view.callAsyncJavaScript("""
                const probe = document.createElement('script')
                probe.textContent = 'window.unapprovedScriptRan = true'
                document.head.appendChild(probe)
                try { await fetch('data:text/plain,blocked'); return false }
                catch { return !window.unapprovedScriptRan }
                """, arguments: [:], in: nil, contentWorld: .page)
            XCTAssertEqual(blocked as? Bool, true)
            // Exercise GPUI's key handler and browser persistence. Tab focuses
            // navigation, Left wraps Home to More, then Alt-Down moves Home.
            let first = try await view.evaluateJavaScript("""
                (() => {
                    const input = document.querySelector('textarea')
                    for (const key of ['Tab', 'ArrowLeft', 'Enter', 'ArrowDown']) {
                        input.dispatchEvent(new KeyboardEvent('keydown', {
                            key, code: key, bubbles: true, cancelable: true, altKey: key === 'ArrowDown'
                        }))
                    }
                    return JSON.parse(localStorage.getItem('bluefin.gpui.navigation.v1'))?.slice(0, 2)
                })()
                """)
            XCTAssertEqual(first as? [String], ["Movies", "Home"])
        }
    }

    func testNavigationTapDuringMomentumReachesTheRustPage() async throws {
        try XCTSkipUnless(GPUIWebSession.isBundled, "Stage GPUI to exercise touch input")
        try await withBundledApp(session()) { view in
            XCTAssertFalse(view.scrollView.bounces)
            XCTAssertEqual(view.scrollView.contentInsetAdjustmentBehavior, .never)
            let result = try await view.callAsyncJavaScript("""
                const canvas = document.querySelector('canvas')
                const frame = () => new Promise(resolve => requestAnimationFrame(resolve))
                await frame()
                await frame()
                const bounds = canvas.getBoundingClientRect()
                function pointer(type, id, x, y) {
                    canvas.dispatchEvent(new PointerEvent(type, {
                        pointerType:'touch', isPrimary:true, pointerId:id, bubbles:true, cancelable:true,
                        clientX:bounds.left+x, clientY:bounds.top+y,
                        button:type === 'pointermove' ? -1 : 0, buttons:type === 'pointerup' ? 0 : 1
                    }))
                }
                pointer('pointerdown', 21, 234, 566)
                await frame()
                pointer('pointermove', 21, 234, 476)
                await frame()
                pointer('pointermove', 21, 234, 388)
                pointer('pointerup', 21, 234, 388)
                pointer('pointerdown', 22, bounds.width-46, bounds.height-42)
                pointer('pointerup', 22, bounds.width-46, bounds.height-42)
                await frame()
                // Only More can reorder Home with Alt-Down.
                document.querySelector('textarea').dispatchEvent(new KeyboardEvent('keydown', {
                    key:'ArrowDown', code:'ArrowDown', altKey:true, bubbles:true, cancelable:true
                }))
                return JSON.parse(localStorage.getItem('bluefin.gpui.navigation.v1'))?.slice(0,2) ?? []
                """, arguments: [:], in: nil, contentWorld: .page)
            XCTAssertEqual(result as? [String], ["Movies", "Home"])
        }
    }

    func testEmbeddedMenuAfterKeyboardDismissalUsesTheRestoredCanvas() async throws {
        try XCTSkipUnless(GPUIWebSession.isBundled, "Stage GPUI to exercise touch input")
        try await withBundledApp(session()) { view in
            let result = try await view.callAsyncJavaScript("""
                const canvas = document.querySelector('canvas')
                const frame = () => new Promise(resolve => requestAnimationFrame(resolve))
                await frame()
                const bounds = canvas.getBoundingClientRect()
                // Reproduce the stale home indicator deduction measured in iOS WebKit.
                // SwiftUI already restored the canvas and the layout viewport.
                const stale = document.documentElement.clientHeight - 34
                Object.defineProperty(visualViewport, 'height', {value:stale, configurable:true})
                visualViewport.dispatchEvent(new Event('resize'))
                await frame()
                await frame()
                if (visualViewport.height !== stale) throw Error('Viewport override failed')
                for (const type of ['pointerdown','pointerup']) {
                    canvas.dispatchEvent(new PointerEvent(type, {
                        pointerType:'touch', isPrimary:true, pointerId:22, bubbles:true, cancelable:true,
                        clientX:bounds.right-46, clientY:bounds.bottom-24,
                        button:0, buttons:type === 'pointerup' ? 0 : 1
                    }))
                }
                await frame()
                // A hit on the bottom of More enables reordering. A stale viewport
                // would place this point outside the visible application entirely.
                document.querySelector('textarea').dispatchEvent(new KeyboardEvent('keydown', {
                    key:'ArrowDown', code:'ArrowDown', altKey:true, bubbles:true, cancelable:true
                }))
                return JSON.parse(localStorage.getItem('bluefin.gpui.navigation.v1'))?.slice(0,2) ?? []
                """, arguments: [:], in: nil, contentWorld: .page)
            XCTAssertEqual(result as? [String], ["Movies", "Home"])
        }
    }

    private func withBundledApp(_ session: GPUIWebSession, check: (WKWebView) async throws -> Void) async throws {
        let view = session.makeView()
        let window = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
            .flatMap(\.windows).first(where: \.isKeyWindow))
        view.frame = CGRect(x: 0, y: 0, width: 390, height: 720)
        window.addSubview(view)
        defer { session.close(view); view.removeFromSuperview() }
        XCTAssertFalse(view.configuration.websiteDataStore.isPersistent)
        for _ in 0..<75 {
            try await Task.sleep(nanoseconds: 250_000_000)
            let ready = try? await view.evaluateJavaScript("""
                document.querySelector('canvas')?.width > 300 &&
                !!document.querySelector('textarea') && !document.querySelector('#status')
                """)
            if ready as? Bool == true {
                XCTAssertEqual(view.url, session.entry)
                try await check(view)
                return
            }
        }
        let status = try? await view.evaluateJavaScript("document.body.innerText")
        XCTFail("WebKit did not start the GPUI renderer: \(status as? String ?? "no document")")
    }
}
#endif

#if os(iOS)
extension GPUIWebHostTests {
    #if DEBUG
    func testBundledMusicOpensNativeLibraryOnceWithoutImport() async throws {
        try XCTSkipUnless(GPUIWebSession.isBundled, "Stage GPUI before integration testing")
        let store = LibraryStore(loadSession: { nil }, clearSession: {})
        store.preview = true
        var opened = 0
        let host = GPUIWebSession(onFailure: { XCTFail("GPUI startup failed") },
                                  onPublisher: { _ in XCTFail("Unexpected navigation") },
                                  onConnect: { XCTFail("Unexpected pairing") },
                                  library: GPUILibrary(store), onMusicLibrary: { opened += 1 })
        try await withBundledApp(host) { view in
            let handled = try await view.evaluateJavaScript("""
                !window.dispatchEvent(new Event('bluefin-music-library', {cancelable: true}))
                """)
            XCTAssertEqual(handled as? Bool, true)
            for _ in 0..<40 where opened == 0 { try await Task.sleep(nanoseconds: 50_000_000) }
            XCTAssertEqual(opened, 1)
        }
    }

    func testBundledAppRequestsHostLibraryAndDoesNotExposeLogin() async throws {
        try XCTSkipUnless(GPUIWebSession.isBundled, "Stage GPUI before integration testing")
        let store = LibraryStore(loadSession:{ nil },clearSession:{})
        store.preview = true
        store.home = HomePage(resume:[MediaItem(Id:"private", Name:"Library story", Type:"Movie", Genres:["Mystery"])], latest:[],nextUp:[])
        let library = GPUILibrary(store)
        let host = GPUIWebSession(onFailure:{ XCTFail("GPUI startup failed") }, onPublisher:{ _ in XCTFail("Unexpected navigation") },
                                  onConnect:{ XCTFail("Unexpected pairing") }, library:library)
        try await withBundledApp(host) { view in
            for _ in 0..<40 where library.projectedItemCount == 0 { try await Task.sleep(nanoseconds:50_000_000) }
            XCTAssertEqual(library.projectedItemCount,1,"The Rust renderer never requested native Home")
            // WebKit can treat native script evaluation as activation. Model a
            // passive page in the same isolated world as the input check.
            _ = try await view.callAsyncJavaScript("""
                Object.defineProperty(navigator, 'userActivation', { value: { isActive: false } })
                """, arguments: [:], in: nil, contentWorld: .defaultClient)
            let result = try await view.callAsyncJavaScript("""
                let reply = await window.webkit.messageHandlers.bluefinPage.postMessage(JSON.stringify({op:'page',shelf:'Home',start:0,query:''}))
                let card = JSON.parse(reply).items[0]
                const denied = JSON.parse(await window.webkit.messageHandlers.bluefinPage.postMessage(
                    JSON.stringify({op:'play',key:card.key})))
                return [card.title, String(reply.includes('private')), String(denied.playing), denied.reason || 'none']
                """,arguments:[:],in:nil,contentWorld:.page)
            XCTAssertEqual(result as? [String],["Library story","false","false","input"])
        }
    }
    #endif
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
