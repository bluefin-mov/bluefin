// macOS QA only. The single authorized source is this process's generated
// test panel. No general window enumeration, display filter, cursor or audio.
import AppKit
import QuartzCore
import ScreenCaptureKit
import Foundation

@available(macOS 15, *)
@main
struct NativeWindow {
    final class Signals: @unchecked Sendable {
        private let lock = NSLock()
        private var states: Set<String> = []
        func mark(_ name: String) { lock.withLock { _ = states.insert(name) } }
        func wait(_ name: String) async throws {
            for _ in 0..<500 {
                if lock.withLock({ states.contains(name) }) {return}
                try await Task.sleep(for: .milliseconds(100))
            }
            throw CocoaError(.fileReadUnknown)
        }
    }

    @MainActor static func main() async {
        do {try await measure()} catch {
            let e = error as NSError
            print("window_test_failed domain=\(e.domain) code=\(e.code)")
            exit(1)
        }
    }

    @MainActor static func measure() async throws {
        let activity = ProcessInfo.processInfo.beginActivity(options:[.userInitiated, .latencyCritical],
                                                            reason:"Measure real-time window capture")
        defer { ProcessInfo.processInfo.endActivity(activity) }
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        app.finishLaunching()
        let panel = NSPanel(contentRect: NSRect(x: -12000, y: -12000, width: 960, height: 540),
            styleMask: [.borderless,.nonactivatingPanel], backing: .buffered, defer: false)
        panel.isReleasedWhenClosed = false
        panel.ignoresMouseEvents = true
        panel.hasShadow = false
        panel.backgroundColor = .black
        panel.contentView?.wantsLayer = true
        guard let layer = panel.contentView?.layer else {throw CocoaError(.featureUnsupported)}
        let bar = CALayer()
        bar.backgroundColor = NSColor.systemCyan.cgColor
        bar.frame = CGRect(x:0,y:0,width:160,height:540)
        layer.addSublayer(bar)
        let motion = CABasicAnimation(keyPath: "position.x")
        motion.fromValue = 80
        motion.toValue = 880
        motion.duration = 0.8
        motion.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
        motion.autoreverses = true
        motion.repeatCount = .infinity
        // Compare compositor-driven animation with actual application changes.
        let updates = DispatchSource.makeTimerSource(flags: .strict, queue: .main)
        let render = CommandLine.arguments.contains("redraw")
        var updatesIssued = 0
        if render {
            let start = CACurrentMediaTime()
            updates.schedule(deadline: .now(), repeating: .nanoseconds(1_000_000_000 / 120))
            updates.setEventHandler {
                let t = (CACurrentMediaTime() - start).truncatingRemainder(dividingBy: 1.6)
                CATransaction.begin()
                CATransaction.setDisableActions(true)
                bar.position.x = 80 + 1000 * min(t, 1.6-t)
                CATransaction.commit()
                CATransaction.flush()
                updatesIssued += 1
            }
        } else {
            bar.add(motion, forKey: "test")
        }
        updates.resume()
        defer { updates.cancel() }
        let visible = CommandLine.arguments.contains("visible")
        if visible {
            guard let screen = NSScreen.screens.max(by: {
                $0.maximumFramesPerSecond < $1.maximumFramesPerSecond
            }) else {throw CocoaError(.featureUnsupported)}
            let frame = screen.visibleFrame
            panel.setFrameOrigin(NSPoint(x:frame.maxX - 972, y:frame.minY + 12))
            panel.orderFrontRegardless()
        } else {
            panel.orderBack(nil)
        }
        defer { panel.orderOut(nil); panel.close() }
        try await Task.sleep(for: .milliseconds(350))
        let owned = try await SCShareableContent.currentProcess
        guard let source = owned.windows.first(where: {
            $0.windowID == CGWindowID(panel.windowNumber)
                && $0.owningApplication?.processID == ProcessInfo.processInfo.processIdentifier
        }) else { print("no_owned_window");throw CocoaError(.featureUnsupported) }
        let filter = SCContentFilter(desktopIndependentWindow: source)
        let directory = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
        var material = try Data(contentsOf: directory.appendingPathComponent("temporary.bin"))
        guard material.count == 96 else {throw CocoaError(.fileReadCorruptFile)}
        defer { material.resetBytes(in: 0..<material.count) }
        let local = CommandLine.arguments.contains("local")
        let seed = material.subdata(in: 0..<32), key = material.subdata(in: 64..<96)
        let viewerSeed = local ? material.subdata(in: 32..<64) : seed
        let target = try Data(contentsOf: directory.appendingPathComponent("viewer.json"))
        let approved = try JSONEncoder().encode(local ? [] : ["https://usw1-1.relay.n0.iroh.link./"])
        let signal = Signals()
        let sender = NativeRemoteVideo(bound: { address in
            try! address.write(to: directory.appendingPathComponent("host.json"), options:.atomic)
            signal.mark("bound")
        }, ready: { path, delay in
            print("host_relayed=\(path) handshake_us=\(delay)")
            signal.mark("ready")
        })
        let sink = Sink(1920,1080)
        let viewer = NativeRemoteVideo(ready: { path, delay in
            print("viewer_relayed=\(path) handshake_us=\(delay)")
        }, present: {pixel,pts in sink.receive(pixel,pts)})
        let selectedScreen = panel.screen ?? NSScreen.main
        let displayID = (selectedScreen?.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value
        let mode = displayID.flatMap(CGDisplayCopyDisplayMode)
        print("source_mode_hz=\(mode?.refreshRate ?? 0) source_mode_width=\(mode?.pixelWidth ?? 0) source_mode_height=\(mode?.pixelHeight ?? 0)")
        print("screen_max_hz=\(selectedScreen?.maximumFramesPerSecond ?? 0) visibility_requested=\(visible) source_on_screen=\(source.isOnScreen)")
        let capture = NativeRemoteCapture(call:sender,fps:120)
        let jobs = DispatchGroup()
        defer {sender.stop();viewer.stop()}
        DispatchQueue.global(qos:.userInteractive).async(group: jobs) {
            _ = sender.run(seed:seed, proofKey:key, route:target, approvedRelays:approved, fps:120)
        }
        try await signal.wait("bound")
        let destination: Data
        if local {
            // Retain the actual signed peer pins. Only the local fixture's route
            // hint changes. No discovery traffic or public relay is necessary.
            let data = try Data(contentsOf: directory.appendingPathComponent("host.json"))
            guard var address = try JSONSerialization.jsonObject(with: data) as? [String:Any],
                  let sockets = address["direct_addresses"] as? [String],
                  let port = sockets.first(where: { !$0.contains("[") })?.split(separator:":").last,
                  UInt16(port) != nil else {throw CocoaError(.fileReadCorruptFile)}
            address["direct_addresses"] = ["127.0.0.1:" + port]
            destination = try JSONSerialization.data(withJSONObject: address)
        } else { destination = target }
        DispatchQueue.global(qos:.userInteractive).async(group: jobs) {
            _ = viewer.run(seed:viewerSeed, proofKey:key, route:destination, approvedRelays:approved, fps:0)
        }
        try await signal.wait("ready")
        try await capture.start(selection:filter,width:1920,height:1080,showCursor:false, nativeRefresh:CommandLine.arguments.contains("native"))
        guard let last = CommandLine.arguments.last, let seconds = Int(last), seconds > 0 else {
            throw CocoaError(.fileReadCorruptFile)
        }
        try await Task.sleep(for: .seconds(2))
        let startUpdates = updatesIssued
        let initial = capture.totals()
        let firstCadence = capture.cadence()
        let before = sink.lock.withLock {sink.outputs}
        let started = DispatchTime.now()
        try await Task.sleep(for: .seconds(seconds))
        let time = Double(DispatchTime.now().uptimeNanoseconds-started.uptimeNanoseconds)/1e9
        let requestedUpdates = updatesIssued - startUpdates
        let wasVisible = panel.occlusionState.contains(.visible)
        let final = capture.totals()
        let cadence = capture.cadence()
        let after = sink.lock.withLock {sink.outputs}
        await capture.stop()
        viewer.stop()
        await withCheckedContinuation { continuation in
            jobs.notify(queue:.main) {continuation.resume()}
        }
        let totals = capture.totals()
        let hz = panel.screen?.maximumFramesPerSecond ?? NSScreen.main?.maximumFramesPerSecond ?? 0
        print("local=\(local) visible=\(visible) on_screen=\(source.isOnScreen) panel_visible=\(wasVisible)")
        print("redraw_hz=\(Double(requestedUpdates)/time) high_refresh_eligible=\(visible && wasVisible && hz >= 120)")
        let captured = final.complete - initial.complete
        print("callbacks=\(cadence.callbacks-firstCadence.callbacks) idle=\(cadence.idle-firstCadence.idle) blank=\(cadence.blank-firstCadence.blank) source_gap=\(cadence.sourceGaps-firstCadence.sourceGaps) callback_gap=\(cadence.callbackGaps-firstCadence.callbackGaps)")
        print("encode_submit_mean_us=\(captured == 0 ? 0 : (cadence.encodeUs-firstCadence.encodeUs)/captured) encode_submit_max_us=\(cadence.encodeMaxUs)")
        print("capture_hz=\(Double(final.complete - initial.complete) / time) measured_skip=\(final.skipped - initial.skipped) measured_submit=\(final.submitted - initial.submitted)")
        print("complete=\(totals.complete) submitted=\(totals.submitted) skipped=\(totals.skipped) screen_max_hz=\(hz)")
        let ages = Array(sink.ages[before..<after])
        print("source=owned_panel native=\(CommandLine.arguments.contains("native")) redraw=\(render) width=1920 height=1080 target_hz=120 duration_s=\(time) warmup_s=2")
        print("metal_frames=\(sink.outputs) measured=\(ages.count) invalid=\(sink.invalid) fps=\(Double(ages.count)/time) \(summary(ages))")
        guard sink.invalid == 0, ages.count > seconds, ages.allSatisfy({$0 >= 0}) else {exit(8)}
    }
}
