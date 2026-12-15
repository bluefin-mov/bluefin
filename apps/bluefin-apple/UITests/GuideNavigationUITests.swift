import XCTest

/// Test accessibility in the UI automation process. An in-process traversal of
/// UIHostingController.subviews does not expose SwiftUI's accessibility elements.
@MainActor final class GuideNavigationUITests: XCTestCase {
    private var server: NativePlaybackHTTP?
    private var app: XCUIApplication?
    private var file: URL?

    override func tearDownWithError() throws {
        app?.terminate()
        if let server { Task { await server.stop() } }
        if let file { try? FileManager.default.removeItem(at: file) }
        try super.tearDownWithError()
    }

    func testPopulatedGuideNowRestoresTimeWithoutLosingChannelPosition() async throws {
        continueAfterFailure = false
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        self.file = file
        try Data([0]).write(to: file)
        let api = try NativePlaybackHTTP(files: .init(video: file, audio: file))
        server = api
        let populated = expectation(description: "The initial programme page arrived")
        let refreshing = expectation(description: "Now requested a fresh programme page")
        let fixture = PopulatedGuideResponses(populated: populated, refreshing: refreshing)
        api.intercept = { request, respond in fixture.respond(request, complete: respond) }
        try await api.start()
        let app = XCUIApplication()
        self.app = app
        app.launchArguments = ["--bluefin-ui-guide"]
        app.launchEnvironment["BLUEFIN_TEST_GUIDE_PORT"] = String(try XCTUnwrap(URL(string: api.origin)?.port))
        app.launch()
        await fulfillment(of: [populated], timeout: 15)
        let first = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Fixture programme 0 for channel-0,'")).firstMatch
        XCTAssertTrue(first.waitForExistence(timeout: 5))
        let origin = first.frame.minX
        let view = app.windows.firstMatch
        let start = view.coordinate(withNormalizedOffset: CGVector(dx: 0.88, dy: 0.78))
        // Deliberate, slow drags keep the scroll position stable before the next assertion.
        start.press(forDuration: 0.08, thenDragTo: start.withOffset(CGVector(dx: -180, dy: 0)),
                    withVelocity: .slow, thenHoldForDuration: 0.45)
        XCTAssertLessThan(first.frame.minX, origin - 100)
        start.press(forDuration: 0.08, thenDragTo: start.withOffset(CGVector(dx: 0, dy: -336)),
                    withVelocity: .slow, thenHoldForDuration: 0.45)
        let channels = app.buttons.matching(NSPredicate(format: "label MATCHES '[0-9]+ Channel [0-9]+'"))
        // The lazy stack also exposes partially clipped rows. Only query the
        // activation point after confirming the entire row is on screen.
        let bounds = app.frame
        let channel = try XCTUnwrap(channels.allElementsBoundByIndex.first {
            let rect = $0.frame
            return rect.midY > bounds.midY && rect.maxY < bounds.maxY - 40 && rect.height > 0
        })
        let before = channel.label
        let y = channel.frame.minY
        XCTAssertNotEqual(before, "1 Channel 0")
        let number = try XCTUnwrap(before.split(separator: " ").last)
        let programme = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Fixture programme 0 for channel-\(number),")).firstMatch
        XCTAssertLessThan(programme.frame.minX, origin - 100)
        let now = app.buttons["guideNow"]
        XCTAssertTrue(now.isHittable)
        now.tap()
        await fulfillment(of: [refreshing], timeout: 5)
        let loading = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Watch Channel \(number), Loading schedule")).firstMatch
        XCTAssertTrue(loading.waitForExistence(timeout: 4))
        XCTAssertEqual(loading.frame.minX, origin, accuracy: 2)
        XCTAssertEqual(app.buttons[before].frame.minY, y, accuracy: 2)
        api.queue.async { fixture.releaseRefresh() }
        XCTAssertTrue(programme.waitForExistence(timeout: 5))
        XCTAssertEqual(programme.frame.minX, origin, accuracy: 2)
        XCTAssertEqual(app.buttons[before].frame.minY, y, accuracy: 2)
        let requests = await api.requests()
        XCTAssertEqual(requests.filter(Self.isChannelRequest).count, 2)
        XCTAssertEqual(requests.filter { $0.path.lowercased().hasPrefix("/livetv/programs") }.count, 2)
    }

    nonisolated fileprivate static func isChannelRequest(_ request: NativePlaybackHTTP.Request) -> Bool {
        request.path.components(separatedBy: "?")[0].lowercased() == "/livetv/channels"
    }
    nonisolated fileprivate static func offset(_ request: NativePlaybackHTTP.Request) -> Int {
        let query = URLComponents(string: "http://fixture" + request.path)?.queryItems ?? []
        return query.first { $0.name.lowercased() == "startindex" }.flatMap { Int($0.value ?? "") } ?? 0
    }
    nonisolated fileprivate static func channels(start: Int, count: Int, total: Int) -> NativePlaybackHTTP.Response {
        let items: [[String: Any]] = (start..<(start + count)).map {
            ["Id": "channel-\($0)", "Name": "Channel \($0)", "Type": "TvChannel", "Number": String($0 + 1)]
        }
        return .init(bytes: try! JSONSerialization.data(withJSONObject: ["Items": items, "TotalRecordCount": total]))
    }
}

/// Accessed only on NativePlaybackHTTP.queue.
private final class PopulatedGuideResponses: @unchecked Sendable {
    private let populated: XCTestExpectation
    private let refreshing: XCTestExpectation
    private var programmeRequests = 0
    private var pendingRefresh: (() -> Void)?

    init(populated: XCTestExpectation, refreshing: XCTestExpectation) {
        self.populated = populated
        self.refreshing = refreshing
    }

    func releaseRefresh() {
        let complete = pendingRefresh
        pendingRefresh = nil
        complete?()
    }

    func respond(_ request: NativePlaybackHTTP.Request, complete: @escaping (NativePlaybackHTTP.Response) -> Void) -> Bool {
        if GuideNavigationUITests.isChannelRequest(request) {
            let offset = GuideNavigationUITests.offset(request)
            complete(GuideNavigationUITests.channels(start: offset, count: max(0, 24 - offset), total: 24))
            return true
        }
        guard request.path.lowercased().hasPrefix("/livetv/programs") else { return false }
        let query = URLComponents(string: "http://fixture" + request.path)?.queryItems ?? []
        func value(_ name: String) -> String? {
            query.first { $0.name.lowercased() == name }?.value
        }
        guard let requestedStart = value("minenddate"),
              let start = try? Date.ISO8601FormatStyle().parse(requestedStart),
              let channels = value("channelids")?.split(separator: ","),
              !channels.isEmpty else {
            complete(.init(bytes: Data(), status: "400 Invalid guide fixture request"))
            return true
        }
        let programmes: [[String: Any]] = channels.flatMap { channel in
            (0..<4).map { slot in
                ["Id": "\(channel)-programme-\(slot)", "ChannelId": String(channel),
                 "Name": "Fixture programme \(slot) for \(channel)",
                 "StartDate": start.addingTimeInterval(Double(slot) * 1800).ISO8601Format(),
                 "EndDate": start.addingTimeInterval(Double(slot + 1) * 1800).ISO8601Format()]
            }
        }
        let response = NativePlaybackHTTP.Response(bytes: try! JSONSerialization.data(
            withJSONObject: ["Items": programmes, "TotalRecordCount": programmes.count]))
        programmeRequests += 1
        if programmeRequests == 1 {
            complete(response)
            populated.fulfill()
        } else if programmeRequests == 2 {
            pendingRefresh = { complete(response) }
            refreshing.fulfill()
        } else {
            complete(response)
        }
        return true
    }
}
