import XCTest
import AVFoundation
#if os(tvOS)
import UIKit
import TVServices
@testable import BluefinTV
#else
@testable import Bluefin
#endif

@MainActor final class FreeLibrariesTests: XCTestCase {
    func testArchiveCreditKeepsPublisherAndTitleSeparate() {
        let book = FreeLibraryItem.byline(title: "Heart of Darkness by Joseph Conrad", creator: "Standard eBooks")
        XCTAssertEqual(book.title, "Heart of Darkness")
        XCTAssertEqual(book.author, "Joseph Conrad")
        XCTAssertEqual(FreeLibraryItem.byline(title: "Stand by Me", creator: "A Writer").title, "Stand by Me")
    }

    func testPublicProgressReloadIdentityClearAndSeekBackwards() throws {
        let (name, defaults) = try preferences()
        defer { defaults.removePersistentDomain(forName: name) }
        let item = MediaItem(Id: "free-library:blender:sample-bunny", Name: "Big Buck Bunny",
                             Type: "Movie", RunTimeTicks: 6_345_840_000)
        let first = PublicPlaybackProgress(scope: "anonymous", preferences: defaults)
        XCTAssertEqual(first.read(item), 0)
        first.observe(item, ticks: 510_000_000)
        let reopened = PublicPlaybackProgress(scope: "anonymous", preferences: try XCTUnwrap(UserDefaults(suiteName: name)))
        XCTAssertEqual(reopened.read(item), 510_000_000)
        let account = PublicPlaybackProgress(scope: "distinct-account", preferences: defaults)
        XCTAssertEqual(account.read(item), 0)
        account.observe(item, ticks: 810_000_000)
        reopened.observe(item, ticks: 410_000_000)
        XCTAssertEqual(first.read(item), 410_000_000)
        reopened.clear(item)
        XCTAssertEqual(first.read(item), 0)
        XCTAssertEqual(account.read(item), 810_000_000)
        first.observe(item, ticks: 6_345_839_999)
        XCTAssertEqual(first.read(item), 6_345_839_999)
        first.observe(item, ticks: 6_345_840_000, event: 1)
        XCTAssertEqual(first.read(item), 0)
        first.observe(item, ticks: 510_000_000)
        first.observe(item, ticks: 0, event: 2)
        XCTAssertEqual(first.read(item), 0)
        let other = MediaItem(Id: "free-library:another-provider:sample-bunny", Name: "Other", Type: "Movie")
        XCTAssertEqual(account.read(other), 0)
        let stored = defaults.dictionaryRepresentation().filter { $0.key.hasPrefix("bluefin.publicProgress.v1.") }
        XCTAssertTrue(stored.keys.allSatisfy { !$0.contains(item.Id) })
        XCTAssertTrue(stored.values.allSatisfy { $0 is NSNumber })
    }

    private func preferences() throws -> (String, UserDefaults) {
        let name = "bluefin.freeLibrary.tests." + UUID().uuidString
        return (name, try XCTUnwrap(UserDefaults(suiteName: name)))
    }
    private var source: FreeLibrarySource {
        .init(id: "blender", title: "Blender Open Movies", description: "Open films",
              mediaTypes: ["movie"], defaultEnabled: true, requiresAccount: false,
              eligibility: .init(kind: "worldwide", allowedCountries: [], eligible: true, reason: nil),
              permittedActions: ["play", "openSource"], supportsSearch: false)
    }
    private func configuration(enabled: Bool = true, removed: String = "[]") -> FreeLibraryConfiguration {
        .init(enabled: enabled, choices: "{}", country: "unselected", removed: removed, legacyRemoved: "")
    }
    private func item(_ id: String) -> FreeLibraryItem {
        .init(sourceId: "blender", id: id, title: "Film " + id, kind: "movie", creator: "Publisher",
              description: "", durationSeconds: 60, artwork: nil,
              sourceUrl: "https://example.org/film",
              license: .init(name: "CC BY 3.0", url: "https://creativecommons.org/licenses/by/3.0/", label: "CC BY 3.0"),
              attribution: "Publisher", allowedCountries: [], permittedActions: ["play", "openSource"],
              hasChildren: false)
    }

    func testExplicitSwitchesAndRemovedItemsSurviveReconstruction() throws {
        let (name, preferences) = try preferences()
        defer { preferences.removePersistentDomain(forName: name) }
        preferences.set(false, forKey: FreeLibraryPreferences.enabledKey)
        preferences.set(FreeLibraryConfiguration.setting("blender", enabled: false, in: "{}"),
                        forKey: FreeLibraryPreferences.choicesKey)
        preferences.set(FreeLibraryConfiguration.removing(item("sample-bunny"), from: "[]"),
                        forKey: FreeLibraryPreferences.removedKey)
        let restored = FreeLibraryPreferences.current(in: preferences)
        XCTAssertFalse(restored.enabled)
        XCTAssertEqual(restored.overrides["blender"], false)
        XCTAssertFalse(restored.visible(item("sample-bunny")))
        preferences.set(true, forKey: FreeLibraryPreferences.enabledKey)
        XCTAssertFalse(FreeLibraryPreferences.current(in: preferences).enabled(source))
        let choices = FreeLibraryConfiguration.setting("future-source", enabled: false, in: restored.choices)
        let updated = FreeLibraryConfiguration.setting("blender", enabled: true, in: choices)
        let decoded = try JSONDecoder().decode([String: Bool].self, from: Data(updated.utf8))
        XCTAssertEqual(decoded["future-source"], false, "A source update must preserve earlier opt-outs.")
    }

    func testPreviousSamplePackOptOutAndRemovalMigrateWithoutResurrection() throws {
        let (name, preferences) = try preferences()
        defer { preferences.removePersistentDomain(forName: name) }
        preferences.set(false, forKey: PreloadedSample.enabledPreference)
        preferences.set("sample-bunny", forKey: PreloadedSample.removedPreference)
        let restored = FreeLibraryPreferences.current(in: preferences)
        XCTAssertFalse(restored.enabled)
        XCTAssertFalse(restored.visible(item("sample-bunny")))
        preferences.set(true, forKey: FreeLibraryPreferences.enabledKey)
        XCTAssertTrue(FreeLibraryPreferences.current(in: preferences).enabled)
        XCTAssertFalse(FreeLibraryPreferences.current(in: preferences).visible(item("sample-bunny")))
    }

    func testAllReportedRegionsDoesNotAuthorizeCountryRestrictedItems() throws {
        let (name, preferences) = try preferences()
        defer { preferences.removePersistentDomain(forName: name) }
        preferences.set("", forKey: "publicCatalogCountry")
        XCTAssertEqual(FreeLibraryPreferences.current(in: preferences).country, "unselected")
        preferences.set("US", forKey: "publicCatalogCountry")
        XCTAssertEqual(FreeLibraryPreferences.current(in: preferences).country, "US")
    }

    func testActualCoreSourcesBrowseAndPlanNeedNoAccount() async throws {
        let sources = try await FreeLibraryAPI.sources(country: "unselected")
        XCTAssertTrue(Set(["blender", "ccmixter", "librivox", "loc", "incompetech", "dvids"]).isSubset(of: Set(sources.map(\.id))))
        let blender = try XCTUnwrap(sources.first { $0.id == "blender" })
        XCTAssertTrue(blender.eligibility.eligible)
        XCTAssertFalse(try XCTUnwrap(sources.first { $0.id == "librivox" }).eligibility.eligible)
        XCTAssertFalse(try XCTUnwrap(sources.first { $0.id == "loc" }).eligibility.eligible)
        let page = try await FreeLibraryAPI.page(source: blender, configuration: configuration())
        let film = try XCTUnwrap(page.items.first { $0.id == "sample-bunny" })
        XCTAssertTrue(film.permittedActions.contains("play"))
        let (name, preferences) = try preferences()
        defer { preferences.removePersistentDomain(forName: name) }
        preferences.set(true, forKey: FreeLibraryPreferences.enabledKey)
        let (plan, _) = try await FreeLibraryAPI.preparePlayback(film, preferences: preferences)
        XCTAssertEqual(plan.itemId, film.id)
        XCTAssertNotNil(FreeLibraryItem.webURL(plan.streamUrl))
        XCTAssertEqual(plan.item.mediaItem.Id, "free-library:blender:sample-bunny")
    }

    func testResourceResponsePreservesPublisherBytes() throws {
        let book = "\u{feff}War and Peace\r\nCafé\r\n"
        let data = try JSONEncoder().encode(MeshJSON.object(["ok": .bool(true), "value": .object(["text": .string(book)])]))
        let value = try RustBridge.resourceValue(data, as: MeshJSON.self)
        XCTAssertEqual(Array(try XCTUnwrap(value["text"].string).utf8), Array(book.utf8))
    }

    func testResourceReadsReachTheStrictParserWithoutAnAccountOrRelayFields() async throws {
        let account = AccountSession(server: "https://example.invalid", token: "fixture",
            userId: "reader", username: "reader", deviceId: "test", allowHttp: false)
        for operation in ["freeLibraryResource", "externalSourceResource"] {
            // The action check runs after the exact field check but before any
            // publisher lookup. This exercises the real Swift to Rust path offline.
            do {
                let _: MeshJSON = try await FreeLibraryAPI.request(operation, fields: ["action": "invalid"])
                XCTFail("Should not read an invalid action")
            } catch {
                XCTAssertEqual(error.localizedDescription, "Choose a permitted document or image action")
            }
            do {
                let _: MeshJSON = try await FreeLibraryAPI.request(operation,
                    fields: ["action": "invalid", "relayAllowlist": [String]()])
                XCTFail("Caller-supplied relay metadata must still be rejected")
            } catch {
                XCTAssertEqual(error.localizedDescription, "Public resources do not accept credentials, media URLs or extra fields")
            }
            do {
                let _: MeshJSON = try await RustBridge.call(operation, session: account)
                XCTFail("Private accounts cannot be used to read public documents")
            } catch {
                XCTAssertEqual(error.localizedDescription, "Public resources cannot use an account connection.")
            }
        }
    }

    func testActualCoreGutenbergBookOpensInNativeReaderAndRespectsSourceSwitch() async throws {
        let (name, preferences) = try preferences()
        defer { preferences.removePersistentDomain(forName: name) }
        preferences.set(true, forKey: FreeLibraryPreferences.enabledKey)
        preferences.set("US", forKey: "publicCatalogCountry")
        let sources = try await FreeLibraryAPI.sources(country: "US", preferences: preferences)
        let source = try XCTUnwrap(sources.first { $0.id == "gutenberg" })
        XCTAssertTrue(source.eligibility.eligible)
        XCTAssertTrue(source.supportsSearch)
        XCTAssertTrue(source.permittedActions.contains("read"))
        let plan: FreeLibraryPlan = try await RustBridge.call("freeLibraryPlan", fields: [
            "sourceId": "gutenberg", "itemId": "ebook-1342", "country": "US",
            "enabled": true, "freeLibrariesEnabled": true, "action": "read"
        ])
        XCTAssertEqual(plan.item.kind, "book")
        XCTAssertEqual(plan.mimeType, "text/plain")
        XCTAssertTrue(plan.item.permittedActions.contains("read"))
        let reader = FreeBookReaderModel()
        await reader.load(plan.item, configuration: FreeLibraryPreferences.current(in: preferences),
                          preferences: preferences)
        XCTAssertNil(reader.failure)
        XCTAssertFalse(reader.loading)
        XCTAssertTrue(try XCTUnwrap(reader.text).map(\.text).joined().contains("Elizabeth"))
        reader.cancel()
        XCTAssertNil(reader.text)

        preferences.set(FreeLibraryConfiguration.setting("gutenberg", enabled: false, in: "{}"),
                        forKey: FreeLibraryPreferences.choicesKey)
        do {
            _ = try await FreeLibraryAPI.preparePlayback(plan.item, action: "read", preferences: preferences)
            XCTFail("Turning off Gutenberg must prevent a new reader plan.")
        } catch {
            XCTAssertFalse(error is CancellationError)
        }
    }

    func testActualCoreRecognizesPublicLivePlaylistsWithoutDownloadPermission() async throws {
        let result: ExternalLibraryInspection = try await FreeLibraryAPI.request("externalSourceInspect", fields: [
            "source": ["kind": "m3u", "url": "https://iptv-org.github.io/iptv/countries/us.m3u"],
            "country": "unselected"
        ])
        XCTAssertEqual(result.descriptor.kind, "m3u")
        XCTAssertTrue(result.source.mediaTypes.contains("tvChannel"))
        // Inspection describes the catalog; playback is authorized on each resolved stream item.
        XCTAssertEqual(Set(result.source.permittedActions), Set(["browse", "openSource"]))
        XCTAssertFalse(result.source.permittedActions.contains("download"))
        XCTAssertFalse(result.source.requiresAccount)
    }

    func testActualCoreRejectsDisabledSourceCountryBypassAndCallerURLs() async throws {
        _ = try await FreeLibraryAPI.sources(country: "unselected")
        let base: [String: Any] = ["sourceId": "blender", "itemId": "sample-bunny",
            "country": "unselected", "enabled": true, "freeLibrariesEnabled": true, "action": "play"]
        let changes: [[String: Any]] = [
            ["enabled": false], ["freeLibrariesEnabled": false],
            ["streamUrl": "https://example.invalid/injected.mp4"],
            ["server": "https://example.invalid"], ["itemId": "../../private"],
            ["sourceId": "librivox", "itemId": "book-253", "country": "unselected"]
        ]
        for fields in changes {
            var request = base
            request.merge(fields) { _, new in new }
            do {
                let _: FreeLibraryPlan = try await RustBridge.call("freeLibraryPlan", fields: request)
                XCTFail("Disabled or caller-controlled media must not create a playback plan.")
            } catch {
                XCTAssertFalse(error is CancellationError)
            }
        }
    }

    func testPageWindowRestoresEarlierItemsAndAdvancesAgain() async {
        let model = FreeLibraryBrowseModel { [self] _, _, cursor, _, _ in
            let page = cursor.flatMap(Int.init) ?? 0
            return .init(schema: 1, sourceId: "blender", items: [item(String(page))],
                         nextCursor: page < 6 ? String(page + 1) : nil)
        }
        await model.load(source: source, configuration: configuration())
        for _ in 0..<6 { await model.advance() }
        XCTAssertEqual(model.items.map(\.id), ["3", "4", "5", "6"])
        XCTAssertTrue(model.hasEarlier)
        XCTAssertFalse(model.hasMore)
        await model.previous()
        XCTAssertEqual(model.items.map(\.id), ["2", "3", "4", "5"])
        XCTAssertTrue(model.hasMore)
        await model.advance()
        XCTAssertEqual(model.items.map(\.id), ["3", "4", "5", "6"])
    }

    func testEmptyUpstreamPageAdvancesToItsRealNextCursor() async {
        var visited: [String?] = []
        let model = FreeLibraryBrowseModel { [self] _, _, cursor, _, _ in
            visited.append(cursor)
            return .init(schema: 1, sourceId: "blender",
                         items: cursor == nil ? [] : [item("visible")],
                         nextCursor: cursor == nil ? "after-empty" : nil)
        }
        await model.load(source: source, configuration: configuration())
        XCTAssertEqual(visited, [nil, "after-empty"])
        XCTAssertEqual(model.items.map(\.id), ["visible"])
        XCTAssertNil(model.failure)
    }

    func testSwitchOffCannotPublishAnEarlierPendingPage() async {
        var suspended: CheckedContinuation<FreeLibraryPage, Error>?
        let model = FreeLibraryBrowseModel { _, _, _, _, _ in
            try await withCheckedThrowingContinuation { suspended = $0 }
        }
        let oldLoad = Task { await model.load(source: source, configuration: configuration()) }
        while suspended == nil { await Task.yield() }
        await model.load(source: source, configuration: configuration(enabled: false))
        suspended?.resume(returning: .init(schema: 1, sourceId: "blender",
                                          items: [item("late")], nextCursor: "later"))
        await oldLoad.value
        XCTAssertTrue(model.items.isEmpty)
        XCTAssertFalse(model.hasMore)
        XCTAssertFalse(model.loading)
        XCTAssertEqual(model.configuration?.enabled, false)
    }
    func testAddedSourcePersistsAndRemovalImmediatelyDisablesOldView() async throws {
        let (name, preferences) = try preferences()
        defer { preferences.removePersistentDomain(forName: name) }
        let draft = ExternalLibraryDescriptor(kind: "rss", url: "https://media.example.org/feed", title: "Public podcast")
        let inspected: ExternalLibraryInspection = try await FreeLibraryAPI.request("externalSourceInspect",
            fields: ["source": draft.fields, "country": "unselected"])
        let saved = try ExternalLibraryPreferences.adding(.init(id: inspected.source.id, descriptor: inspected.descriptor), to: "[]")
        preferences.set(saved, forKey: ExternalLibraryPreferences.key)
        let current = FreeLibraryPreferences.current(in: preferences)
        XCTAssertTrue(current.enabled(inspected.source))
        let sources = try await FreeLibraryAPI.sources(country: "unselected", preferences: preferences)
        XCTAssertTrue(sources.contains(where: { $0.id == inspected.source.id }))
        preferences.set(ExternalLibraryPreferences.removing(inspected.source.id, from: saved), forKey: ExternalLibraryPreferences.key)
        let removed = FreeLibraryPreferences.current(in: preferences)
        XCTAssertFalse(removed.enabled(inspected.source))
        XCTAssertNotEqual(current.taskKey, removed.taskKey)
    }

    func testCorruptSavedSourceIsPreservedInsteadOfOverwritten() throws {
        let descriptor = ExternalLibraryDescriptor(kind: "rss", url: "https://media.example.org/feed")
        XCTAssertThrowsError(try ExternalLibraryPreferences.adding(.init(id: "custom-000000000000000000000000", descriptor: descriptor), to: "{broken"))
    }

    func testEveryLegacySampleRemovalMigratesToSharedCatalog() {
        for id in ["sample-bunny", "sample-carefree", "sample-citizen-soldiers", "sample-m-pact"] {
            let config = FreeLibraryConfiguration(enabled: true, choices: "{}", country: "US",
                removed: "[]", legacyRemoved: id)
            XCTAssertFalse(config.visible(item(id)), id)
        }
        for entry in PreloadedSample.entries {
            let sourceID = entry.id == "sample-bunny" ? "blender" : entry.id == "sample-carefree" ? "incompetech" : "dvids"
            let choices = FreeLibraryConfiguration.setting(sourceID, enabled: false, in: "{}")
            XCTAssertFalse(entry.allowed(.init(enabled: true, choices: choices, country: "US", removed: "[]", legacyRemoved: "")))
        }
    }

    func testNativeAddedSourceRejectsPrivateAddressesBeforeNetwork() async {
        for url in ["https://127.0.0.1/feed", "https://device.local/feed", "https://user:secret@media.example.org/feed"] {
            do {
                let _: ExternalLibraryInspection = try await FreeLibraryAPI.request("externalSourceInspect",
                    fields: ["source": ["kind": "rss", "url": url]])
                XCTFail("A public source must not accept a private connection.")
            } catch { XCTAssertFalse(error is CancellationError) }
        }
    }

    func testCatalogNavigationStartsAtItsExplicitPage() async {
        var seen: [String?] = []
        let model = FreeLibraryBrowseModel { [self] _, _, cursor, _, _ in
            seen.append(cursor)
            return .init(schema: 1, sourceId: "blender", items: [item("selected-page")], nextCursor: nil)
        }
        await model.load(source: source, configuration: configuration(), initialCursor: "selected-catalog-page")
        XCTAssertEqual(seen, ["selected-catalog-page"])
    }



    func testImageDecoderRendersPNGAndRejectsMismatchedOrUnsupportedFormats() throws {
        let png = try XCTUnwrap(Data(base64Encoded:
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg=="))
        let decoded = try FreeLibraryImageDecoder.decode(png, mime: "image/png")
        XCTAssertEqual(decoded.image.width, 1)
        XCTAssertEqual(decoded.image.height, 1)
        XCTAssertFalse(decoded.animated)
        XCTAssertThrowsError(try FreeLibraryImageDecoder.decode(png, mime: "image/jpeg"))
        XCTAssertThrowsError(try FreeLibraryImageDecoder.decode(Data("<svg/>".utf8), mime: "image/svg+xml"))
        XCTAssertThrowsError(try FreeLibraryImageDecoder.decode(Data(count: 16 * 1024 * 1024 + 1), mime: "image/png"))
    }

    func testLongOpaqueArchiveChildIdentitySurvivesNativeQueueMapping() throws {
        let childID = "archive-" + String(repeating: "a", count: 96) + ":" + String(repeating: "b", count: 64)
        let child = item(childID)
        let encoded = try JSONEncoder().encode([child])
        let restored = try JSONDecoder().decode([FreeLibraryItem].self, from: encoded)
        let queue = Dictionary(uniqueKeysWithValues: restored.map { ($0.mediaItem.Id, $0) })
        XCTAssertEqual(queue["free-library:blender:" + childID]?.id, childID)
    }

    func testImageViewerHonorsDisabledSourceBeforeFetchingMedia() async throws {
        let (name, preferences) = try preferences()
        defer { preferences.removePersistentDomain(forName: name) }
        preferences.set(false, forKey: FreeLibraryPreferences.enabledKey)
        let image = FreeLibraryItem(sourceId: "commons", id: "fixture-image", title: "Fixture", kind: "image",
            creator: "Publisher", description: "", durationSeconds: nil, artwork: nil,
            sourceUrl: "https://commons.wikimedia.org/wiki/File:Fixture.png",
            license: .init(name: "CC BY 4.0", url: "https://creativecommons.org/licenses/by/4.0/", label: "CC BY 4.0"),
            attribution: "Publisher", allowedCountries: [], permittedActions: ["download", "openSource"], hasChildren: false)
        let viewer = FreeImageViewerModel()
        await viewer.load(image, configuration: FreeLibraryPreferences.current(in: preferences), preferences: preferences)
        XCTAssertNil(viewer.image)
        XCTAssertNotNil(viewer.failure)
        XCTAssertFalse(viewer.loading)
        viewer.cancel()
        XCTAssertNil(viewer.viewedItem)
    }

    private func artworkItem(_ url: String, credited: Bool = true) -> FreeLibraryItem {
        .init(sourceId: "blender", id: "sample-bunny", title: "Film", kind: "movie",
              creator: "Publisher", description: "", durationSeconds: nil,
              artwork: .init(url: url, creator: "Publisher", licenseName: "CC BY 3.0",
                  licenseUrl: "https://creativecommons.org/licenses/by/3.0/",
                  attribution: credited ? "Publisher" : "", sourceUrl: "https://www.blender.org/"),
              sourceUrl: "https://www.blender.org/",
              license: .init(name: "CC BY 3.0", url: "https://creativecommons.org/licenses/by/3.0/",
                             label: "CC BY 3.0"),
              attribution: "Publisher", allowedCountries: [], permittedActions: ["play", "openSource"],
              hasChildren: false)
    }

    func testArtworkAdmissionUsesActualSharedPublicURLPolicyBeforeNetwork() async {
        for raw in ["https://127.0.0.1/art.png", "https://[::1]/art.png",
                    "https://192.168.1.20/art.png", "https://device.local/art.png",
                    "https://library.internal/art.png", "https://host.lan/art.png",
                    "https://localhost/art.png", "https://example.org:8443/art.png",
                    "https://example.org/art.png#private", "https://user:secret@example.org/art.png",
                    "https://example.org/art.png?access_token=secret"] {
            let image = await FreeLibraryImages.load(artworkItem(raw).artworkURL)
            XCTAssertNil(image, raw)
        }
    }

    func testArtworkAdmissionKeepsCanonicalCreditedPublicURLAndRejectsMissingCredits() async {
        let raw = "https://images.example.org/art.png"
        let selected = artworkItem(raw).artworkURL
        XCTAssertEqual(selected?.absoluteString, raw)
        let inspected: ExternalLibraryInspection? = try? await FreeLibraryAPI.request(
            "externalSourceInspect",
            fields: ["source": ["kind": "website", "url": raw], "country": "unselected"])
        XCTAssertEqual(inspected?.descriptor.url, raw)
        XCTAssertNil(artworkItem(raw, credited: false).artworkURL)
    }

    func testArtworkDelegateRejectsEveryRedirectIncludingSameOrigin() async throws {
        let source = try XCTUnwrap(URL(string: "https://images.example.org/art.png"))
        let response = try XCTUnwrap(HTTPURLResponse(url: source, statusCode: 302,
            httpVersion: "HTTP/1.1", headerFields: nil))
        let session = URLSession(configuration: .ephemeral)
        defer { session.invalidateAndCancel() }
        let task = session.dataTask(with: source) // Never resumed; this fixture performs no HTTP.
        let delegate = FreeLibraryImages()
        for target in ["https://images.example.org/other.png", "https://127.0.0.1/private",
                       "https://device.local/private", "https://elsewhere.example.org/art.png"] {
            var request = URLRequest(url: try XCTUnwrap(URL(string: target)))
            request.setValue("synthetic-private", forHTTPHeaderField: "Authorization")
            request.setValue("synthetic-cookie", forHTTPHeaderField: "Cookie")
            let accepted = await delegate.urlSession(session, task: task,
                willPerformHTTPRedirection: response, newRequest: request)
            XCTAssertNil(accepted, target)
        }
    }

}

final class SectionRoutingTests: XCTestCase {
    func testPublisherDestinationsRejectUntrustedLinks() {
        let show = PodcastDirectory.Show(collectionId: 42, collectionName: "Show", artistName: nil,
                                         feedUrl: "https://private:password@example.org/feed",
                                         collectionViewUrl: "https://podcasts.apple.com.example.org/show")
        XCTAssertNil(show.page)
        XCTAssertNil(show.feed)
        XCTAssertNil(YouTubeSearchResults.Video(id: "../?bad&id=", title: "Test", channel: "Channel").url)
        XCTAssertEqual(YouTubeSearchResults.Video(id: "aa-1_2CC339", title: "Test", channel: "Channel").url?.absoluteString,
                       "https://www.youtube.com/watch?v=aa-1_2CC339")
        XCTAssertTrue(MediaSection.podcasts.includes(kind: "episode"))
        XCTAssertTrue(MediaSection.podcasts.includes(kind: "audio"))
        XCTAssertFalse(MediaSection.books.includes(kind: "audiobook"))
        XCTAssertFalse(MediaSection.audiobooks.includes(kind: "audio"))
    }

    func testBroadcastUsesSpecificSymbolsWhenProgramAndChannelHaveNoImages() {
        XCTAssertEqual(BroadcastSymbol.name("The Hoop Show"), "basketball.fill")
        XCTAssertEqual(BroadcastSymbol.name("World Poker Tour"), "suit.spade.fill")
        XCTAssertEqual(BroadcastSymbol.name("College Football"), "football.fill")
        XCTAssertEqual(BroadcastSymbol.name("MLB Tonight"), "baseball.fill")
    }

    func testLandscapeEpisodeUsesStillBeforeSeries() {
        let item = MediaItem(Id: "ep", Type: "Episode", SeriesId: "show", ImageTags: ["Primary":"still"])
        XCTAssertEqual(ArtworkPlan.sources(for: item, backdrop: true).first, ArtworkSource(id: "ep", kind: "Primary", tag: "still"))
        XCTAssertEqual(ArtworkPlan.sources(for: item, backdrop: false).first?.id, "show")
    }

    #if os(tvOS)
    @MainActor func testTopShelfAcceptsPortraitArtworkWithoutStretching() throws {
        let image = UIGraphicsImageRenderer(size: CGSize(width: 200, height: 320)).image { context in
            UIColor.yellow.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 200, height: 320))
        }
        let jpeg = try XCTUnwrap(TVTopShelfSync.widescreen(image))
        let decoded = try XCTUnwrap(UIImage(data: jpeg))
        XCTAssertEqual(decoded.size.width / decoded.size.height, 16.0 / 9.0, accuracy: 0.01)
        XCTAssertLessThanOrEqual(jpeg.count, 128 * 1024)
    }

    #if BLUEFIN_SHELF_KEYCHAIN
    @MainActor func testTopShelfStillsProduceNativeCardsWithActions() throws {
        let card = TopShelfSnapshot.Card(id: "video", title: "Fixture", image: UUID(), playable: true)
        var snapshot = TopShelfSnapshot(generation: UUID(), expires: .now.addingTimeInterval(3600), cards: [card])
        let folder = try XCTUnwrap(snapshot.folder)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let image = UIGraphicsImageRenderer(size: CGSize(width: 160, height: 90)).image { context in
            UIColor.blue.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 160, height: 90))
        }
        let jpeg = try XCTUnwrap(TVTopShelfSync.widescreen(image))
        try jpeg.write(to: folder.appendingPathComponent(card.image.uuidString + ".jpg"))
        for clips in [false, true] {
            snapshot.videoPreviews = clips
            let content = try XCTUnwrap(snapshot.content())
            XCTAssertEqual(content.style, .actions)
            let item = try XCTUnwrap(content.items.first)
            XCTAssertEqual(item.title, card.title)
            XCTAssertEqual(item.contextTitle, "Recently added")
            XCTAssertNil(item.previewVideoURL)
            XCTAssertNotNil(item.playAction)
            XCTAssertNotNil(item.displayAction)
            let url = try XCTUnwrap(item.imageURL(for: .screenScale1x))
            XCTAssertEqual(item.imageURL(for: .screenScale2x), url)
            XCTAssertEqual(url.scheme, "data")
            let payload = try XCTUnwrap(url.absoluteString.split(separator: ",").last)
            let decoded = try XCTUnwrap(Data(base64Encoded: String(payload)))
            XCTAssertEqual(decoded, jpeg)
            XCTAssertNotNil(UIImage(data: decoded))
        }
        let file = folder.appendingPathComponent(card.image.uuidString + ".jpg")
        try Data(repeating: 0, count: TopShelfSnapshot.maximumImageSize + 1).write(to: file)
        XCTAssertNil(snapshot.content())
        try Data("invalid".utf8).write(to: file)
        XCTAssertNil(snapshot.content())
        snapshot.libraryIdentity = "library"
        let play = try XCTUnwrap(snapshot.launchURL(for: card, play: true))
        let updated = TopShelfSnapshot.Card(id: card.id, title: "Renamed", image: UUID(), playable: true)
        var refreshed = TopShelfSnapshot(generation: UUID(), expires: snapshot.expires, cards: [updated],
                                         libraryIdentity: snapshot.libraryIdentity)
        XCTAssertEqual(refreshed.resolve(play), card.id)
        XCTAssertEqual(refreshed.identifier(for: updated), snapshot.identifier(for: card))
        refreshed.cards[0].playable = false
        XCTAssertNil(refreshed.resolve(play))
        refreshed.cards[0].playable = true
        refreshed.libraryIdentity = "different"
        XCTAssertNil(refreshed.resolve(play))
        XCTAssertNil(TopShelfSnapshot(generation: UUID(), expires: .distantPast, cards: [card]).content())
    }
    #endif

    func testTopShelfOrdersByRelevanceAndKeepsOneEpisodePerSeries() {
        let ep = MediaItem(Id: "one", Type: "Episode", SeriesId: "show")
        let next = MediaItem(Id: "two", Type: "Episode", SeriesId: "show")
        let movie = MediaItem(Id: "movie", Type: "Movie")
        let home = HomePage(resume: [ep], latest: [MediaItem(Id: "song", Type: "Audio"),movie], nextUp: [next])
        XCTAssertEqual(TVTopShelfSync.candidates(home).map { $0.0.Id }, ["one", "movie"])
        let finished = MediaItem(Id: "credits", Type: "Movie", RunTimeTicks: 1000,
                                 UserData: UserData(PlaybackPositionTicks: 980))
        let many = (1...9).map { MediaItem(Id: "movie-\($0)", Type: "Movie") }
        let series = HomePage(resume: [finished, ep] + many, latest: [movie],
                              nextUp: [next, MediaItem(Id: "new", Type: "Episode", SeriesId: "other")])
        let picks = TVTopShelfSync.candidates(series)
        XCTAssertEqual(picks.prefix(3).map { $0.0.Id }, ["one", "new", "movie"])
        XCTAssertEqual(picks.last?.0.Id, "credits")
        XCTAssertEqual(picks.prefix(3).map { $0.1 }, ["Continue watching", "Up next", "Recently added"])

    }
    #endif

    func testAmbiguousSpokenWordLibrariesNeverLeakIntoBooks() {
        let spoken = MediaItem(Id: "p", Name: "My Podcasts", CollectionType: "books")
        let narrated = MediaItem(Id: "a", Name: "Audio Books", CollectionType: "books")
        let printed = MediaItem(Id: "b", Name: "My Books", CollectionType: "books")
        XCTAssertTrue(MediaSection.podcasts.linked(spoken))
        XCTAssertFalse(MediaSection.books.linked(spoken))
        XCTAssertTrue(MediaSection.audiobooks.linked(narrated))
        XCTAssertFalse(MediaSection.books.linked(narrated))
        XCTAssertTrue(MediaSection.books.linked(printed))
        XCTAssertFalse(MediaSection.books.accepts(.init(Id: "a", Type: "Audio")))
        XCTAssertFalse(MediaSection.books.accepts(.init(Id: "e", Type: "Episode")))
        XCTAssertTrue(MediaSection.books.accepts(.init(Id: "b", Type: "Book")))
    }

    func testRelatedTitlesGroupBothMoviesAndSeriesAndPreserveSubgroups() throws {
        let works = ["Star Wars", "LEGO Star Wars Holiday", "LEGO Star Wars Adventures", "Star Warship"].enumerated().map { i, title in
            CatalogWork(hits: [.library(.init(Id: "\(i)", Name: title, Type: i == 2 ? "Series" : "Movie"))], ids: [:])
        }
        let family = try XCTUnwrap(CatalogFamily.matching("Star Wars", works: works, collections: []))
        XCTAssertEqual(family.works.map(\.first.title), Array(works.prefix(3)).map(\.first.title))
        XCTAssertEqual(family.children, ["lego star wars"])
        XCTAssertNil(CatalogFamily.matching("War", works: works, collections: []))
        XCTAssertNil(CatalogFamily.matching("Star Warship", works: works, collections: []))
        XCTAssertNotNil(CatalogFamily.matching("Alien", works: [], collections: [.init(id: "abc", name: "Alien Collection")]))
    }

    #if os(tvOS)
    func testTopShelfProducesPlayableBoundedVideoFromLocalAsset() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let source = root.appendingPathComponent("source.mp4")
        let file = root.appendingPathComponent("preview.mp4")
        try await NativePlaybackFixtures.makeVideo(source, width: 320, height: 180, seconds: 4)
        try await TVTopShelfSync.exportPreview(asset: AVURLAsset(url: source), file: file)
        let size = try XCTUnwrap(try file.resourceValues(forKeys: [.fileSizeKey]).fileSize)
        XCTAssertGreaterThan(size, 0)
        XCTAssertLessThanOrEqual(size, TopShelfSnapshot.maximumVideoSize)
        let result = AVURLAsset(url: file)
        let tracks = try await result.loadTracks(withMediaType: .video)
        let dimension = try await XCTUnwrap(tracks.first).load(.naturalSize)
        let length = try await result.load(.duration)
        XCTAssertEqual(dimension.width / dimension.height, 16 / 9, accuracy: 0.06)
        XCTAssertGreaterThan(length.seconds, 1.8)
        XCTAssertLessThanOrEqual(length.seconds, 4.1)
    }
    #endif

    func testLegacyOrderKeepsPinsAndAppendsAllNewSectionsOnce() {
        let tabs = BluefinTabLayout(savedOrder: "6,2,5,4,1,0,4,99,-1")
        #if os(tvOS)
        XCTAssertEqual(tabs.visible(compact: true), [.sports, .music, .shows, .liveTV, .movies, .home])
        XCTAssertEqual(Array(tabs.overflow), [.podcasts, .audiobooks, .books, .youtube])
        #else
        XCTAssertEqual(tabs.visible(compact: true), [.sports, .music, .shows, .liveTV])
        XCTAssertEqual(Array(tabs.overflow), [.movies, .home, .podcasts, .audiobooks, .books, .youtube])
        #endif
        let saved = tabs.moving(from: IndexSet(integer: 9), to: 1)
        let restored = BluefinTabLayout(savedOrder: saved)
        #if os(tvOS)
        XCTAssertEqual(restored.visible(compact: true), [.sports, .youtube, .music, .shows, .liveTV, .movies])
        XCTAssertEqual(restored.selection(0, compact: true), BluefinTabLayout.more)
        #else
        XCTAssertEqual(restored.visible(compact: true), [.sports, .youtube, .music, .shows])
        XCTAssertEqual(restored.selection(4, compact: true), BluefinTabLayout.more)
        #endif
        XCTAssertEqual(restored.order.count, BluefinCategory.allCases.count)
    }
}

#if os(tvOS)
final class ChannelEntryTests: XCTestCase {
    func testOnlyPublicVideoIDsBecomeCards() {
        let xml = """
        <feed xmlns:yt="http://www.youtube.com/xml/schemas/2015">
            <entry><yt:videoId>aB2_Cd45-90</yt:videoId><title>Sky &amp; Space</title><author><name>Science</name></author></entry>
            <entry><yt:videoId>../invalid</yt:videoId><title>Other</title><author><name>Science</name></author></entry>
        </feed>
        """
        let cards = ChannelEntries.parse(Data(xml.utf8))
        XCTAssertEqual(cards.map(\.title), ["Sky & Space"])
        XCTAssertEqual(cards.first?.url?.host, "www.youtube.com")
        XCTAssertTrue(ChannelEntries.parse(Data(("<!DOCTYPE feed>" + xml).utf8)).isEmpty)
        XCTAssertTrue(ChannelEntries.parse(Data(repeating: 0, count: 1_048_577)).isEmpty)
    }
}
#endif

final class YouTubeDiscoveryTests: XCTestCase {
    func testGuestSearchUsesPublicFeedsWithoutAnAccount() {
        let id = "UCLA_DiR1FfKNvjuUpBHmylQ"
        let other = "UCHnyfMqiRRG1u-2MsSQLbXA"
        let items: [YouTubeSearchResults.Video] = [
            .init(id: "abcdefghijk", title: "Moon landing", channel: "NASA"),
            .init(id: "98765432101", title: "Orbit", channel: "NASA"),
            .init(id: "invalid", title: "Moon landing", channel: "NASA")
        ]
        let feeds = [id: items, other: [items[0]]]
        XCTAssertEqual(YouTubeGuestCatalog.results("Nasa moon", feeds: feeds).map(\.id), ["abcdefghijk"])
        XCTAssertEqual(YouTubeGuestCatalog.results("NASA", feeds: feeds).count, 2)
        XCTAssertEqual(YouTubeGuestCatalog.results("Science", feeds: feeds).count, 2)
        XCTAssertTrue(YouTubeGuestCatalog.results("Music", feeds: feeds).isEmpty)
        XCTAssertEqual(YouTubeGuestCatalog.channels([id, id, "../bad", other]), [id, other])
    }
    func testCatalogStartingPointsAndAccountPagesStayOnYouTube() {
        XCTAssertGreaterThanOrEqual(YouTubeDiscoveryTopic.all.count, 12)
        let ids = Set(YouTubeDiscoveryTopic.all.flatMap(\.channels))
        XCTAssertGreaterThan(ids.count, 4)
        for id in ids {
            XCTAssertNotNil(id.range(of: "^UC[A-Za-z0-9_-]{22}$", options: .regularExpression))
        }
        for topic in YouTubeDiscoveryTopic.all {
            let parts = URLComponents(url: topic.url, resolvingAgainstBaseURL: false)!
            XCTAssertEqual(parts.host, "www.youtube.com")
            XCTAssertEqual(parts.path, "/results")
            XCTAssertEqual(parts.queryItems?.first?.value, topic.search)
        }
        XCTAssertEqual(YouTubeAccountPage.subscriptions.url.path, "/feed/subscriptions")
        XCTAssertEqual(YouTubeAccountPage.library.url.path, "/feed/you")
        XCTAssertEqual(YouTubeAccountPage.account.url.path, "/paid_memberships")
        XCTAssertTrue(YouTubeAccountPage.allCases.allSatisfy { $0.url.scheme == "https" && $0.url.host == "www.youtube.com" })
    }
    func testSearchPreservesTermsAndRejectsInvalidProviderCursors() throws {
        let term = "C++ & space 🪐"
        let url = URL(string: YouTubeSearchResults.webSearch(term))!
        XCTAssertEqual(URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first?.value, term)
        XCTAssertTrue(YouTubeSearchResults.validSearch(term))
        XCTAssertFalse(YouTubeSearchResults.validSearch("x"))
        XCTAssertFalse(YouTubeSearchResults.validSearch("a\nb"))
        for cursor in ["", "https://example.org/?token=secret", String(repeating: "x", count: 257)] {
            let data = try JSONSerialization.data(withJSONObject: ["items": [], "next": cursor])
            XCTAssertNil(try JSONDecoder().decode(YouTubeSearchResults.self, from: data).nextCursor)
        }
        let data = Data(#"{"items":[],"next":"PAGE_2-="}"#.utf8)
        XCTAssertEqual(try JSONDecoder().decode(YouTubeSearchResults.self, from: data).nextCursor, "PAGE_2-=")
    }
    func testTVRoutesKeepProviderIdentityAndRejectCredentialLinks() {
        for input in ["https://www.youtube.com/watch?v=abcdefghijk", "https://youtu.be/abcdefghijk?t=60",
                      "https://www.youtube.com/shorts/abcdefghijk/"] {
            XCTAssertEqual(YouTubeTVRoute.applicationURL(for: URL(string: input)!)?.absoluteString,
                           "youtube://watch/abcdefghijk")
        }
        for input in ["https://www.youtube.com.evil.test/watch?v=abcdefghijk", "https://user:secret@www.youtube.com/",
                      "https://www.youtube.com/?access_token=secret", "https://www.youtube.com/results?search_query=hello&token=secret",
                      "https://www.youtube.com/watch?v=abcdefghijk&v=lmnopqrstuv", "http://www.youtube.com/"] {
            XCTAssertNil(YouTubeTVRoute.applicationURL(for: URL(string: input)!), input)
        }
        XCTAssertNotNil(YouTubeTVRoute.applicationURL(for: YouTubeAccountPage.subscriptions.url))
    }
}

@MainActor final class YouTubeSearchPagingTests: XCTestCase {
    private func response(_ id: String, next: String? = nil) -> YouTubeSearchResults {
        .init(items: [.init(id: id, title: "A video", channel: "Publisher")], next: next)
    }
    func testNativeSearchUsesProviderCursorsAndCanReturnToPreviousPage() async {
        let model = YouTubeSearchModel()
        var requests: [String?] = []
        await model.start(term: "space") { _, cursor in
            requests.append(cursor)
            return cursor == nil ? self.response("abcdefghijk", next: "PAGE2") : self.response("lmnopqrstuv")
        }
        XCTAssertEqual(model.items.map(\.id), ["abcdefghijk"])
        await model.nextPage()
        XCTAssertEqual(model.items.map(\.id), ["lmnopqrstuv"])
        XCTAssertEqual(model.page, 1)
        XCTAssertTrue(model.hasPrevious)
        await model.previousPage()
        XCTAssertEqual(model.items.map(\.id), ["abcdefghijk"])
        XCTAssertEqual(requests, [nil, "PAGE2", nil])
    }
    func testSearchCannotPublishAnEarlierQueryAfterItIsReset() async {
        let model = YouTubeSearchModel()
        var resume: CheckedContinuation<YouTubeSearchResults, Never>?
        let request = Task {
            await model.start(term: "old query") { _, _ in
                await withCheckedContinuation { resume = $0 }
            }
        }
        while resume == nil { await Task.yield() }
        model.reset()
        resume?.resume(returning: response("abcdefghijk"))
        await request.value
        XCTAssertTrue(model.items.isEmpty)
        XCTAssertFalse(model.loaded)
        XCTAssertFalse(model.busy)
    }
    func testRepeatedSearchCursorCannotLoopThroughTheSamePage() async {
        let model = YouTubeSearchModel()
        await model.start(term: "space") { _, cursor in
            self.response(cursor == nil ? "abcdefghijk" : "lmnopqrstuv", next: "PAGE2")
        }
        await model.nextPage()
        XCTAssertFalse(model.hasNext)
    }
}

@MainActor final class YouTubeTVLaunchTests: XCTestCase {
    func testTVLaunchFallsBackToOriginalOfficialLink() async {
        var attempts: [(URL, Bool)] = []
        let model = YouTubeTVLaunchModel { url, universal in
            attempts.append((url, universal)); return false
        }
        let url = URL(string: "https://www.youtube.com/watch?v=abcdefghijk")!
        await model.open(url)
        XCTAssertEqual(attempts.map { $0.0.absoluteString }, ["youtube://watch/abcdefghijk", url.absoluteString])
        XCTAssertEqual(attempts.map { $0.1 }, [false, true])
        XCTAssertEqual(model.phase, .unavailable)
    }
    func testSearchHandoffKeepsTheExactQueryBeforeOpeningTheApp() async {
        let term = "C++ in space"
        let expected = URL(string: YouTubeSearchResults.webSearch(term))!
        var attempts = [URL]()
        let model = YouTubeTVLaunchModel { url, universal in
            attempts.append(url); return universal
        }
        await model.open(expected)
        XCTAssertEqual(attempts, [expected])
    }
    func testTVLaunchOnlyRecordsAnOpenedApp() async {
        var count = 0
        let model = YouTubeTVLaunchModel { _, _ in count += 1; return true }
        await model.open(YouTubeAccountPage.home.url)
        XCTAssertEqual(count, 1)
        XCTAssertEqual(model.phase, .opened)
    }
    func testRevokedSourceCannotOpenYouTube() async {
        var count = 0
        let model = YouTubeTVLaunchModel { _, _ in count += 1; return true }
        await model.open(YouTubeAccountPage.home.url, canOpen: { false })
        XCTAssertEqual(count, 0)
        XCTAssertEqual(model.phase, .idle)
    }
    func testCancelledTVLaunchCannotAdvanceToFallback() async {
        var resume: CheckedContinuation<Bool, Never>?
        var count = 0
        let model = YouTubeTVLaunchModel { _, _ in
            count += 1
            return await withCheckedContinuation { resume = $0 }
        }
        let task = Task { await model.open(YouTubeAccountPage.home.url) }
        while resume == nil { await Task.yield() }
        model.cancel()
        resume?.resume(returning: false)
        await task.value
        XCTAssertEqual(count, 1)
        XCTAssertEqual(model.phase, .idle)
    }
}

#if os(iOS)
@MainActor final class YouTubeOAuthTests: XCTestCase {
    private let channel = "UCsooa4yRKGN_zEE8iknghZA"
    private var configuration: YouTubeOAuthConfiguration {
        YouTubeOAuthConfiguration.validated(clientID: "123456-test.apps.googleusercontent.com",
            schemes: ["com.googleusercontent.apps.123456-test"])!
    }
    private final class Vault {
        var token: YouTubeGoogleToken?
        var failSave = false
        var storage: YouTubeAccountStorage {
            .init(load: { self.token }, save: {
                if self.failSave { throw YouTubeAccountFailure.keychain }
                self.token = $0
            }, remove: { self.token = nil })
        }
    }
    private func token(expired: Bool = false, write: Bool = false) -> YouTubeGoogleToken {
        .init(clientID: configuration.clientID, accessToken: "fixture-access", refreshToken: "fixture-refresh",
              expiresAt: Date().addingTimeInterval(expired ? -1 : 3600),
              scopes: write ? [YouTubeAuthorizationAttempt.readScope, YouTubeAuthorizationAttempt.writeScope] : [YouTubeAuthorizationAttempt.readScope])
    }
    private func response(_ request: URLRequest, _ object: Any, status: Int = 200) throws -> (Data, HTTPURLResponse) {
        (status == 204 ? Data() : try JSONSerialization.data(withJSONObject: object),
         HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!)
    }
    private func subscription(_ id: String) -> [String: Any] {
        ["id": id, "snippet": ["title": "TED-Ed", "resourceId": ["channelId": channel],
            "thumbnails": ["default": ["url": "https://yt3.ggpht.com/fixture"]]]]
    }
    private func callback(_ attempt: YouTubeAuthorizationAttempt) -> URL {
        var parts = URLComponents(string: attempt.configuration.redirectURI)!
        parts.queryItems = [.init(name: "code", value: "fixture-code"), .init(name: "state", value: attempt.state)]
        return parts.url!
    }
    func testOAuthRequiresRegisteredCallbackAndUsesS256() throws {
        XCTAssertNil(YouTubeOAuthConfiguration.validated(clientID: "$(CLIENT_ID)", schemes: []))
        XCTAssertNil(YouTubeOAuthConfiguration.validated(clientID: configuration.clientID, schemes: []))
        let attempt = YouTubeAuthorizationAttempt(configuration: configuration, state: "fixture-state",
            verifier: "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk", scopes: [YouTubeAuthorizationAttempt.readScope], expiresAt: Date().addingTimeInterval(60))
        let query = URLComponents(url: attempt.authorizationURL, resolvingAgainstBaseURL: false)!.queryItems!
        XCTAssertEqual(query.first { $0.name == "code_challenge" }?.value, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM")
        XCTAssertEqual(query.first { $0.name == "code_challenge_method" }?.value, "S256")
        XCTAssertEqual(query.first { $0.name == "redirect_uri" }?.value, configuration.redirectURI)
        XCTAssertEqual(try attempt.code(from: callback(attempt)), "fixture-code")
        for url in [configuration.redirectURI + "?code=x&state=other",
                    configuration.redirectURI + "?code=x&state=fixture-state&state=fixture-state",
                    configuration.callbackScheme + "://evil/oauth2callback?code=x&state=fixture-state",
                    configuration.redirectURI + "?code=x&state=fixture-state#fragment"] {
            XCTAssertThrowsError(try attempt.code(from: URL(string: url)!))
        }
        XCTAssertThrowsError(try attempt.code(from: callback(attempt), now: Date().addingTimeInterval(120)))
    }
    func testNativeOAuthSearchUsesHeaderCredentialsAndOpaquePaging() async throws {
        let vault = Vault(); vault.token = token()
        var requests: [URLRequest] = []
        let model = YouTubeAccountModel(configuration: configuration, storage: vault.storage, sender: { request in
            requests.append(request)
            return try self.response(request, ["nextPageToken": "PAGE2", "items": [["id": ["videoId": "abcdefghijk"], "snippet": ["title": "A & B", "channelTitle": "Publisher"]]]])
        })
        let result = try await model.search(term: "C++ & space", cursor: "PAGE1")
        let request = try XCTUnwrap(requests.first)
        XCTAssertEqual(request.value(forHTTPHeaderField: "Authorization"), "Bearer fixture-access")
        let query = URLComponents(url: request.url!, resolvingAgainstBaseURL: false)!.queryItems!
        XCTAssertEqual(query.first { $0.name == "q" }?.value, "C++ & space")
        XCTAssertEqual(query.first { $0.name == "pageToken" }?.value, "PAGE1")
        XCTAssertFalse(request.url!.absoluteString.contains("fixture-access"))
        XCTAssertEqual(result.items.map(\.id), ["abcdefghijk"])
        XCTAssertEqual(result.nextCursor, "PAGE2")
    }
    func testSubscriptionsUseTheAuthenticatedAccountAndProviderIDs() async {
        let vault = Vault(); vault.token = token()
        var requests: [URLRequest] = []
        let model = YouTubeAccountModel(configuration: configuration, storage: vault.storage, sender: { request in
            requests.append(request)
            if request.url!.path.hasSuffix("/channels") { return try self.response(request, ["items": [["id": self.channel]]]) }
            let next = URLComponents(url: request.url!, resolvingAgainstBaseURL: false)!.queryItems!.contains { $0.name == "pageToken" }
            return try self.response(request, ["items": [self.subscription(next ? "subscription2" : "subscription1")], "nextPageToken": next ? "" : "PAGE2"])
        })
        await model.loadSubscriptions()
        await model.loadSubscriptions(reset: false)
        XCTAssertEqual(model.subscriptions.map(\.id), ["subscription1", "subscription2"])
        XCTAssertEqual(model.subscriptions.first?.thumbnail?.host, "yt3.ggpht.com")
        XCTAssertNil(model.subscriptionsCursor)
        for request in requests.filter({ $0.url!.path.hasSuffix("/subscriptions") }) {
            XCTAssertTrue(URLComponents(url: request.url!, resolvingAgainstBaseURL: false)!.queryItems!.contains { $0.name == "mine" && $0.value == "true" })
        }
    }
    func testSubscribedUploadsResolveTheOfficialUploadsPlaylist() async throws {
        let vault = Vault(); vault.token = token()
        var urls: [URL] = []
        let model = YouTubeAccountModel(configuration: configuration, storage: vault.storage, sender: { request in
            urls.append(request.url!)
            if request.url!.path.hasSuffix("/channels") {
                return try self.response(request, ["items": [["id": self.channel, "contentDetails": ["relatedPlaylists": ["uploads": "UUsooa4yRKGN_zEE8iknghZA"]]]]])
            }
            return try self.response(request, ["items": [["contentDetails": ["videoId": "abcdefghijk"], "snippet": ["title": "New video", "channelTitle": "TED-Ed"]]]])
        })
        let result = try await model.uploads(channelID: channel)
        XCTAssertEqual(result.items.map(\.id), ["abcdefghijk"])
        XCTAssertTrue(urls.last!.absoluteString.contains("playlistId=UUsooa4yRKGN_zEE8iknghZA"))
    }
    func testSubscriptionChangesRequestSeparateWriteConsentAndUseOfficialMethods() async throws {
        let vault = Vault(); vault.token = token()
        var consent = 0, writes: [URLRequest] = []
        var following = false
        let model = YouTubeAccountModel(configuration: configuration, storage: vault.storage, sender: { request in
            if request.url!.host == "oauth2.googleapis.com" {
                return try self.response(request, ["token_type": "Bearer", "access_token": "write-access", "expires_in": 3600,
                    "scope": YouTubeAuthorizationAttempt.readScope + " " + YouTubeAuthorizationAttempt.writeScope])
            }
            if request.url!.path.hasSuffix("/channels") { return try self.response(request, ["items": [["id": self.channel]]]) }
            if request.httpMethod == "POST" { writes.append(request); following = true; return try self.response(request, self.subscription("subscription1")) }
            if request.httpMethod == "DELETE" { writes.append(request); following = false; return try self.response(request, [:], status: 204) }
            return try self.response(request, ["items": following ? [self.subscription("subscription1")] : []])
        }, authorizer: { attempt in
            consent += 1
            XCTAssertTrue(attempt.scopes.contains(YouTubeAuthorizationAttempt.writeScope))
            return self.callback(attempt)
        })
        await model.loadSubscriptions()
        await model.subscribe(channelID: channel)
        XCTAssertEqual(model.subscriptions.count, 1)
        let sub = try XCTUnwrap(model.subscriptions.first)
        await model.unsubscribe(sub)
        XCTAssertEqual(consent, 1)
        XCTAssertEqual(writes.map(\.httpMethod), ["POST", "DELETE"])
        let body = try JSONSerialization.jsonObject(with: XCTUnwrap(writes.first?.httpBody)) as? [String: Any]
        XCTAssertEqual(((body?["snippet"] as? [String: Any])?["resourceId"] as? [String: Any])?["channelId"] as? String, channel)
        XCTAssertEqual(vault.token?.refreshToken, "fixture-refresh")
        XCTAssertTrue(model.subscriptions.isEmpty)
    }
    func testDeniedWriteDoesNotRemoveASubscription() async throws {
        let vault = Vault(); vault.token = token(write: true)
        let model = YouTubeAccountModel(configuration: configuration, storage: vault.storage, sender: { request in
            if request.httpMethod == "DELETE" { return try self.response(request, ["error": ["errors": [["reason": "insufficientPermissions"]]]], status: 403) }
            if request.url!.path.hasSuffix("/channels") { return try self.response(request, ["items": [["id": self.channel]]]) }
            return try self.response(request, ["items": [self.subscription("subscription1")]])
        })
        await model.loadSubscriptions()
        await model.unsubscribe(try XCTUnwrap(model.subscriptions.first))
        XCTAssertEqual(model.subscriptions.count, 1)
        XCTAssertNotNil(model.failure)
    }
    func testKeychainFailureDoesNotPublishANewConnection() async {
        let vault = Vault(); vault.failSave = true
        let model = YouTubeAccountModel(configuration: configuration, storage: vault.storage, sender: { request in
            try self.response(request, ["token_type": "Bearer", "access_token": "fixture-access", "expires_in": 3600])
        }, authorizer: { self.callback($0) })
        await model.connect()
        XCTAssertFalse(model.connected)
        XCTAssertNil(vault.token)
        XCTAssertNotNil(model.failure)
    }
    func testDisconnectFencesLateAccountResponses() async {
        let vault = Vault(); vault.token = token()
        var pending: CheckedContinuation<(Data, HTTPURLResponse), Error>?
        var captured: URLRequest?
        let model = YouTubeAccountModel(configuration: configuration, storage: vault.storage, sender: { request in
            if request.url!.host == "oauth2.googleapis.com" { return try self.response(request, [:]) }
            captured = request
            return try await withCheckedThrowingContinuation { pending = $0 }
        })
        let load = Task { await model.loadSubscriptions() }
        while pending == nil { await Task.yield() }
        await model.disconnect()
        pending?.resume(returning: try! response(captured!, ["items": [subscription("subscription1")]]))
        await load.value
        XCTAssertFalse(model.connected)
        XCTAssertTrue(model.subscriptions.isEmpty)
        XCTAssertNil(vault.token)
    }
    func testConcurrentRequestsShareOneRefreshAndKeepTokensOutOfURLs() async throws {
        let vault = Vault(); vault.token = token(expired: true)
        var refreshes = 0, calls = 0
        let model = YouTubeAccountModel(configuration: configuration, storage: vault.storage, sender: { request in
            if request.url!.host == "oauth2.googleapis.com" {
                refreshes += 1; await Task.yield()
                XCTAssertFalse(request.url!.absoluteString.contains("fixture-refresh"))
                return try self.response(request, ["token_type": "Bearer", "access_token": "renewed", "expires_in": 3600])
            }
            calls += 1
            XCTAssertEqual(request.value(forHTTPHeaderField: "Authorization"), "Bearer renewed")
            return try self.response(request, ["items": []])
        })
        async let first = model.search(term: "space")
        async let second = model.search(term: "music")
        _ = try await (first, second)
        XCTAssertEqual(refreshes, 1)
        XCTAssertEqual(calls, 2)
        XCTAssertEqual(vault.token?.accessToken, "renewed")
    }
}
#endif

#if os(iOS)
@MainActor final class YouTubeOAuthIsolationTests: XCTestCase {
    private let configuration = YouTubeOAuthConfiguration.validated(clientID: "123456-test.apps.googleusercontent.com", schemes: ["com.googleusercontent.apps.123456-test"])!
    func testDisconnectDuringBrowserConsentCannotSaveLateCredentials() async {
        var saved: YouTubeGoogleToken?
        var pending: CheckedContinuation<URL, Error>?
        var attempt: YouTubeAuthorizationAttempt?
        var requests = 0
        let model = YouTubeAccountModel(configuration: configuration,
            storage: .init(load: { nil }, save: { saved = $0 }, remove: { saved = nil }),
            sender: { _ in requests += 1; throw YouTubeAccountFailure.unavailable },
            authorizer: { value in
                attempt = value
                return try await withCheckedThrowingContinuation { pending = $0 }
            })
        let connect = Task { await model.connect() }
        while pending == nil { await Task.yield() }
        await model.disconnect()
        var callback = URLComponents(string: configuration.redirectURI)!
        callback.queryItems = [.init(name: "state", value: attempt!.state), .init(name: "code", value: "late-code")]
        pending?.resume(returning: callback.url!)
        await connect.value
        XCTAssertNil(saved)
        XCTAssertFalse(model.connected)
        XCTAssertFalse(model.busy)
        XCTAssertEqual(requests, 0)
    }
    func testWriteConsentCannotSwitchTheAccountOfASubscriptionMutation() async {
        let first = "UCsooa4yRKGN_zEE8iknghZA", other = "UCLA_DiR1FfKNvjuUpBHmylQ"
        var saved = YouTubeGoogleToken(clientID: configuration.clientID, accessToken: "read-access", refreshToken: "read-refresh",
            expiresAt: Date().addingTimeInterval(3600), scopes: [YouTubeAuthorizationAttempt.readScope])
        var writes = 0
        let model = YouTubeAccountModel(configuration: configuration,
            storage: .init(load: { saved }, save: { saved = $0 }, remove: {}), sender: { request in
                let value: [String: Any]
                if request.url!.host == "oauth2.googleapis.com" {
                    value = ["access_token": "other-account", "token_type": "Bearer", "expires_in": 3600,
                             "scope": YouTubeAuthorizationAttempt.writeScope]
                } else if request.url!.path.hasSuffix("/channels") {
                    value = ["items": [["id": request.value(forHTTPHeaderField: "Authorization") == "Bearer other-account" ? other : first]]]
                } else {
                    if request.httpMethod != "GET" { writes += 1 }
                    value = ["items": []]
                }
                return (try JSONSerialization.data(withJSONObject: value), HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!)
            }, authorizer: { attempt in
                var url = URLComponents(string: attempt.configuration.redirectURI)!
                url.queryItems = [.init(name: "state", value: attempt.state), .init(name: "code", value: "write-code")]
                return url.url!
            })
        await model.loadSubscriptions()
        await model.subscribe(channelID: first)
        XCTAssertEqual(writes, 0)
        XCTAssertEqual(saved.accessToken, "read-access")
        XCTAssertNotNil(model.failure)
    }
}
#endif
