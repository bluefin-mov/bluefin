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
            _ = try await view.callAsyncJavaScript("navigator.userActivation.isActive = true",
                                                  arguments: [:], in: nil, contentWorld: .defaultClient)
            _ = try await view.evaluateJavaScript("""
                window.dispatchEvent(new CustomEvent('bluefin-connect', { detail: 'reject' }))
                """)
            XCTAssertEqual(count, 0)
            _ = try await view.evaluateJavaScript("window.dispatchEvent(new Event('bluefin-connect'))")
            await fulfillment(of: [opened], timeout: 2)
            XCTAssertEqual(count, 1)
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
