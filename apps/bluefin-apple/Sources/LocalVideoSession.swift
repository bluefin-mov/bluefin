import AVFoundation
#if canImport(AetherEngine)
import class AetherEngine.HLSVideoEngine
#endif

/// Repackage eligible Matroska tracks on this device. AVPlayer owns the
/// presentation clock, including PiP, room lighting and playback reporting.
/// Only the credential-free URL issued by the current proxy may cross here.
final class LocalVideoSession: @unchecked Sendable {
    let url: URL
    #if canImport(AetherEngine)
    static let available = true
    private let engine: HLSVideoEngine
    private init(engine: HLSVideoEngine, url: URL) {
        self.engine = engine
        self.url = url
    }

    static func open(_ url: URL, start: Int64) async throws -> LocalVideoSession {
        guard url.scheme == "http", url.host == "127.0.0.1", url.port != nil,
              url.user == nil, url.password == nil, url.query == nil, url.fragment == nil else {
            throw BluefinError.message("Local playback requires a library stream.")
        }
        try Task.checkCancellation()
        let caps = await VideoDeviceCapabilities.current()
        let engine = HLSVideoEngine(url: url, dvModeAvailable: caps.hdrModes.contains("dolby_vision"),
            displaySupportsHDR: caps.hdrPlaybackEligible, forwardBufferSegments: 10)
        if start > 0 { engine.initialStartSeconds = Double(start) / 10_000_000 }
        let url = try await withTaskCancellationHandler {
            try await withThrowingTaskGroup(of: URL.self) { group in
                group.addTask(priority: .userInitiated) {
                    do { return try engine.start() }
                    catch { engine.stop(); throw BluefinError.message("Couldn’t prepare this file on device.") }
                }
                group.addTask {
                    try await Task.sleep(nanoseconds: 8_000_000_000)
                    engine.stop()
                    throw BluefinError.message("Preparing video on device took too long.")
                }
                defer { group.cancelAll() }
                guard let ready = try await group.next() else { throw CancellationError() }
                return ready
            }
        } onCancel: { Task.detached { engine.stop() } }
        if Task.isCancelled { Task.detached { engine.stop() }; throw CancellationError() }
        return LocalVideoSession(engine: engine, url: url)
    }

    func stop() { Task.detached { [engine] in engine.stop() } }
    func shutdown() async { await Task.detached { [engine] in engine.stop() }.value }
    #else
    static let available = false
    private init(url: URL) { self.url = url }
    static func open(_ url: URL, start: Int64) async throws -> LocalVideoSession {
        throw BluefinError.message("On-device conversion is unavailable.")
    }
    func stop() {}
    func shutdown() async {}
    #endif
}
