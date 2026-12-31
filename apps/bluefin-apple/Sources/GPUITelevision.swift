#if os(tvOS) && (BLUEFIN_GPUI_TV || BLUEFIN_ROOMS)
import SwiftUI
import GameController
import UIKit
import AVKit

// Keep these values in sync with bluefin_gpui_press in television.rs.
enum GPUIRemoteKey: Int32 {
    case up = 0, down = 1, left = 2, right = 3, select = 4, menu = 5, playPause = 6, details = 7
}

/// One signed travel budget per stroke. The display clock spends any
/// remaining distance so a fast flick never delivers a burst of keys.
struct GPUIRemotePan {
    private var tracking = false
    private var horizontal: Bool?
    private var last: CGFloat = 0
    private var distance: CGFloat = 0
    private var lastStep: CFTimeInterval?
    // UIKit sees a single focusable Metal surface. Measure actual travel on
    // that surface before interpreting velocity. A row is taller than a tile.
    private var stride: CGFloat { horizontal == true ? 160 : 220 }
    private var interval: CFTimeInterval { horizontal == true ? 0.115 : 0.145 }
    private static let threshold: CGFloat = 44

    mutating func update(_ phase: UIGestureRecognizer.State, translation: CGPoint, velocity: CGPoint,
                         time: CFTimeInterval = CACurrentMediaTime(),
                         reduceMotion: Bool = false) -> GPUIRemoteKey? {
        switch phase {
        case .began: self = Self(); tracking = true
        case .changed, .ended: break
        default: self = Self(); return nil
        }
        guard tracking else { return nil }
        if phase == .ended { tracking = false }
        let across = horizontal ?? (abs(translation.x) > abs(translation.y))
        let travel = across ? translation.x : translation.y
        let speed = across ? velocity.x : velocity.y
        let firstStep = horizontal == nil
        if firstStep {
            let drift = across ? translation.y : translation.x
            guard abs(travel) >= 1.2 * abs(drift), abs(travel) >= Self.threshold else { return nil }
            horizontal = across
            distance = travel - (travel < 0 ? -Self.threshold : Self.threshold)
            lastStep = time
        } else {
            let delta = travel - last
            if abs(delta) > 8 && delta.sign != distance.sign { distance = 0 }
            distance += delta
        }
        last = travel
        if phase == .ended {
            if reduceMotion {
                let step = firstStep ? direction(travel) : nil
                self = Self()
                return step
            }
            // Only a committed stroke can coast. Never queue more than two
            // steps after lift, even if the remote reports a velocity spike.
            if abs(travel) >= Self.threshold + stride, abs(speed) >= 1400,
               speed.sign == travel.sign, distance == 0 || distance.sign == travel.sign {
                distance += min(stride, abs(speed) * 0.065) * (speed < 0 ? -1 : 1)
            }
            distance = min(2 * stride, max(-2 * stride, distance))
        }
        return firstStep ? direction(travel) : advance(at: time)
    }

    private func direction(_ amount: CGFloat) -> GPUIRemoteKey {
        if horizontal == true { return amount < 0 ? .left : .right }
        return amount < 0 ? .up : .down
    }

    mutating func advance(at time: CFTimeInterval) -> GPUIRemoteKey? {
        guard let lastStep else { return nil }
        if !tracking && (time - lastStep > 0.25 || abs(distance) < stride) {
            self = Self()
            return nil
        }
        guard time - lastStep >= interval, abs(distance) >= stride else { return nil }
        let key = direction(distance)
        distance += distance < 0 ? stride : -stride
        self.lastStep = time
        return key
    }
}

#if BLUEFIN_GPUI_TV

// tvOS allows UserDefaults for persistent preferences. Keep this domain
// independent of Apple sign-in, pairing and library credentials.
private let settingsKey = "bluefin.gpui.publicPreferences.v1"

#if DEBUG
// Remote walks use a process-local catalog. Never change a person's pinned
// sections, source choices or layout from a UI test on their Apple TV.
private let testingRemote = ProcessInfo.processInfo.arguments.contains {
    ["--gpui-remote-test", "--gpui-poster-check", "--gpui-navigation-check"].contains($0)
}
private var testPreferences: Data? = {
    let args = ProcessInfo.processInfo.arguments
    if args.contains("--gpui-legacy-top-bar") { return Data(#"{"gpui_top_bar":true,"gpui_glass":false}"#.utf8) }
    if args.contains("--gpui-reader-test") { return Data(#"{"country":"US","sources":{"gutenberg":true}}"#.utf8) }
    return nil
}()
@_silgen_name("bluefin_gpui_focus") private func readFocus(_ bytes: UnsafeMutablePointer<UInt8>, _ count: Int) -> Int
#endif

// UIKit owns directional, Select and Menu delivery for the Siri Remote
// and extended gamepads. Sampling availability avoids a second action stream.
@_cdecl("bluefin_tv_game_store")
@MainActor func openGameStore(_ app: UInt8) {
    let id: String
    switch app {
    case 0: id = "1246969117"
    case 1: id = "1000551566"
    default: return
    }
    guard let url = URL(string: "itms-apps://apps.apple.com/app/id" + id) else { return }
    UIApplication.shared.open(url, options: [:])
}

@_cdecl("bluefin_tv_game_controls")
func gameControls() -> UInt32 {
    GCController.controllers().contains { $0.extendedGamepad != nil } ? 128 : 0
}

// Rust calls these exports on the GPUI display thread, which is the main actor.
// Playback owns at most 200 ms of PCM. Old completions cannot debit a new run.
@MainActor private final class TVConsoleAudio {
    private let engine = AVAudioEngine()
    private let player = AVAudioPlayerNode()
    private let format: AVAudioFormat
    private var queued = 0
    private var generation: UInt64 = 0

    init() throws {
        guard let format = AVAudioFormat(standardFormatWithSampleRate: 48_000, channels: 1) else {
            throw NSError(domain: "BluefinConsoleAudio", code: 1)
        }
        self.format = format
        engine.attach(player)
        engine.connect(player, to: engine.mainMixerNode, format: format)
        try AVAudioSession.sharedInstance().setCategory(.playback, mode: .default)
        try AVAudioSession.sharedInstance().setActive(true)
        engine.prepare()
        try engine.start()
    }

    func append(_ samples: UnsafePointer<Float>, count: Int) {
        guard (1...4096).contains(count), queued + count <= 9600 else { return }
        if !engine.isRunning {
            // Device or audio-route changes may stop the engine between frames.
            clear()
            do { try engine.start() } catch { return }
        }
        guard let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(count)),
              let target = buffer.floatChannelData?[0] else { return }
        for i in 0..<count {
            target[i] = samples[i].isFinite ? max(-1, min(1, samples[i])) : 0
        }
        buffer.frameLength = AVAudioFrameCount(count)
        queued += count
        let run = generation
        player.scheduleBuffer(buffer, completionCallbackType: .dataRendered) { [weak self] _ in
            Task { @MainActor in
                guard let self, self.generation == run else { return }
                self.queued = max(0, self.queued - count)
            }
        }
        if !player.isPlaying { player.play() }
    }

    func clear() {
        generation &+= 1
        player.stop()
        engine.pause()
        queued = 0
    }

    func suspend() {
        clear()
        engine.pause()
    }

    func stop() {
        clear()
        engine.stop()
    }
}

@MainActor private var consoleAudio: TVConsoleAudio?
@MainActor private var consoleOwnsInput = false

@_cdecl("bluefin_tv_console_start")
@MainActor func startConsoleAudio() -> Bool {
    if consoleAudio != nil { return true }
    do { consoleAudio = try TVConsoleAudio(); return true }
    catch { return false }
}

@_cdecl("bluefin_tv_console_audio")
@MainActor func appendConsoleAudio(_ samples: UnsafePointer<Float>, _ count: Int) {
    consoleAudio?.append(samples, count: count)
}

@_cdecl("bluefin_tv_console_clear")
@MainActor func clearConsoleAudio() {
    consoleAudio?.clear()
}

@_cdecl("bluefin_tv_console_stop")
@MainActor func stopConsoleAudio() {
    consoleOwnsInput = false
    consoleAudio?.stop()
    consoleAudio = nil
}

@_cdecl("bluefin_tv_console_active")
@MainActor func setConsoleInputActive(_ active: Bool) {
    consoleOwnsInput = active
}

@_cdecl("bluefin_tv_console_pad")
@MainActor func consolePad() -> UInt32 {
    var flags: UInt32 = 0
    for controller in GCController.controllers() {
        guard let pad = controller.extendedGamepad else { continue }
        flags |= 128
        if pad.dpad.up.isPressed || pad.leftThumbstick.yAxis.value > 0.6 { flags |= 1 }
        if pad.dpad.down.isPressed || pad.leftThumbstick.yAxis.value < -0.6 { flags |= 2 }
        if pad.dpad.left.isPressed || pad.leftThumbstick.xAxis.value < -0.6 { flags |= 4 }
        if pad.dpad.right.isPressed || pad.leftThumbstick.xAxis.value > 0.6 { flags |= 8 }
        if pad.buttonA.isPressed { flags |= 16 }
        if pad.buttonB.isPressed { flags |= 4096 }
        if pad.buttonOptions?.isPressed == true { flags |= 2048 }
        if pad.buttonMenu.isPressed { flags |= 1024 }
        if pad.buttonY.isPressed { flags |= 8192 }
    }
    return flags
}

@MainActor private func consoleConsumes(_ press: UIPress) -> Bool {
    guard consoleOwnsInput else { return false }
    let flags = consolePad()
    switch press.type {
    case .upArrow: return flags & 1 != 0
    case .downArrow: return flags & 2 != 0
    case .leftArrow: return flags & 4 != 0
    case .rightArrow: return flags & 8 != 0
    case .select: return flags & (16 | 4096 | 8192) != 0
    case .playPause: return flags & (1024 | 2048 | 8192) != 0
    case .menu: return flags & (4096 | 1024 | 8192) != 0
    default: return false
    }
}

@_cdecl("bluefin_tv_preferences")
func readPublicPreferences(_ buffer: UnsafeMutablePointer<UInt8>, _ capacity: Int) -> Int {
    #if DEBUG
    let saved = testingRemote ? testPreferences : UserDefaults.standard.data(forKey: settingsKey)
    #else
    let saved = UserDefaults.standard.data(forKey: settingsKey)
    #endif
    guard let data = saved else { return 0 }
    guard !data.isEmpty, data.count <= capacity else { return -1 }
    data.copyBytes(to: buffer, count: data.count)
    return data.count
}

@_cdecl("bluefin_tv_save_preferences")
func writePublicPreferences(_ buffer: UnsafePointer<UInt8>, _ count: Int) -> Bool {
    guard (1...65_536).contains(count) else { return false }
    #if DEBUG
    if testingRemote {
        testPreferences = Data(bytes: buffer, count: count)
        return true
    }
    #endif
    UserDefaults.standard.set(Data(bytes: buffer, count: count), forKey: settingsKey)
    return true
}

@_cdecl("bluefin_tv_play_title")
@MainActor func playPublicStream(_ raw: UnsafePointer<CChar>, _ movie: Bool, _ title: UnsafePointer<CChar>) -> Bool {
    guard let url = URL(string: String(cString: raw)), url.scheme == "https",
          url.host != nil, url.user == nil, url.password == nil else { return false }
    return GPUITelevision.shared.play(url, movie: movie, title: String(cString: title))
}

@_silgen_name("bluefin_gpui_refresh") private func refreshWindow(_ reset: Bool)

@_cdecl("bluefin_tv_request")
func readLibraryPage(_ bytes: UnsafePointer<UInt8>, _ size: Int, _ context: UnsafeMutableRawPointer,
                     _ finish: @escaping @convention(c) (UnsafeMutableRawPointer, UnsafePointer<UInt8>?, Int) -> Void) {
    guard (1...16384).contains(size) else { finish(context,nil,0); return }
    let payload = Data(bytes:bytes,count:size)
    let address = UInt(bitPattern:context)
    Task { @MainActor in
        let handle = UnsafeMutableRawPointer(bitPattern:address)!
        guard let owner = GPUITelevision.shared.library,
              let result = try? await owner.respond(payload), owner.current else { finish(handle,nil,0); return }
        result.data.withUnsafeBytes { buffer in
            finish(handle,buffer.bindMemory(to:UInt8.self).baseAddress,result.data.count)
        }
    }
}

@_silgen_name("bluefin_gpui_input") private func commitText(_ value: UnsafePointer<CChar>?)

// Give tvOS an actual first responder on the existing window. The system
// owns the full-screen keyboard, dictation, paired phone input and dismissal.
@MainActor private final class GPUIKeyboard: NSObject, UITextFieldDelegate {
    private let field = UITextField()
    private var submitted = false
    private var finish: ((String?) -> Void)?

    func start(in window: UIWindow, text: String, secure: Bool, search: Bool,
               finish: @escaping (String?) -> Void) -> Bool {
        self.finish = finish
        field.frame = CGRect(x: 0, y: 0, width: 1, height: 1)
        field.clipsToBounds = true
        field.text = text
        field.placeholder = secure ? "Password" : search ? "Search Bluefin" : "Enter text"
        field.isSecureTextEntry = secure
        field.autocorrectionType = .no
        field.autocapitalizationType = .none
        field.returnKeyType = search ? .search : .done
        field.delegate = self
        guard let view = window.rootViewController?.view else { return false }
        view.addSubview(field)
        // Finish dispatching the Select press before UIKit takes focus.
        DispatchQueue.main.async { [weak self] in
            guard let self, !self.field.becomeFirstResponder() else { return }
            self.field.removeFromSuperview()
            self.finish?(nil)
            self.finish = nil
        }
        return true
    }

    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        submitted = true
        textField.resignFirstResponder()
        return true
    }

    func textFieldDidEndEditing(_ textField: UITextField, reason: UITextField.DidEndEditingReason) {
        let value = submitted || reason == .committed ? textField.text : nil
        textField.delegate = nil
        textField.removeFromSuperview()
        let callback = finish
        finish = nil
        callback?(value)
    }
}

@_cdecl("bluefin_tv_keyboard")
@MainActor func showTVKeyboard(_ raw: UnsafePointer<CChar>, _ secure: Bool, _ search: Bool) -> Bool {
    GPUITelevision.shared.edit(String(cString: raw), secure: secure, search: search)
}

@_cdecl("bluefin_tv_remote")
@MainActor func showTVRemote() -> Bool {
    GPUITelevision.shared.present { BluefinNavigation { RemoteView() } }
}

@_cdecl("bluefin_tv_connect")
@MainActor func showTVConnect() -> Bool {
    GPUITelevision.shared.present { BluefinNavigation { MeshConnectionsView() } }
}

@_cdecl("bluefin_tv_publisher")
@MainActor func showTVPublisher(_ raw: UnsafePointer<CChar>) -> Bool {
    let text = String(cString:raw)
    guard let url = URL(string:text), let host = url.host,
          GPUILibrary.publisherAllowed(url) else { return false }
    return GPUITelevision.shared.present {
        VStack(spacing:24) {
            Text(host).font(.title2.bold())
            BluefinQrCode(text:text, compactControls:true, maximumArtworkWidth:340)
            Text("Scan to open this title on your phone.").font(.headline)
            if let provider = ProviderDestination.validated(name:host, rawURL:text) {
                ProviderHandoffButton(destination:provider,label:"Open on Apple TV")
            }
        }.bluefinScreenSurface().bluefinBackNavigation()
    }
}

@_cdecl("bluefin_tv_youtube")
@MainActor func showTVYouTube(_ raw: UnsafePointer<CChar>) -> Bool {
    guard let url = URL(string:String(cString:raw)), GPUIYouTube.permits(url) else { return false }
    return GPUITelevision.shared.present { GPUIYouTubeView(url:url) }
}

// The Rust application retains its Metal window. UIKit owns the scene,
// remote recognizers and display clock, and keeps the same catalog when leaving playback.
@_silgen_name("bluefin_gpui_show") private func showWindow() -> UnsafeMutableRawPointer?
@_silgen_name("bluefin_gpui_draw") private func drawFrame() -> Bool
@_silgen_name("bluefin_gpui_press") private func pressKey(_ key: Int32) -> Bool
@_silgen_name("bluefin_gpui_move") private func moveFocus(_ key: Int32, _ target: Int) -> Bool

// GPUI paints the controls. Mirror their clipped frames in UIKit so tvOS
// handles directional presses, swipe velocity, momentum and cancellation.
@_cdecl("bluefin_tv_focus_frames")
@MainActor func receiveFocusFrames(_ data: UnsafePointer<Float>, _ count: Int, _ current: Int, _ reading: Bool) {
    GPUITelevision.shared.remote.stageFrames(data, count: count, current: current, reading: reading)
}

@MainActor private final class GPUIFocusItem: UIView {
    override var canBecomeFocused: Bool { superview?.isUserInteractionEnabled == true }

    override func soundIdentifierForFocusUpdate(in context: UIFocusUpdateContext) -> UIFocusSoundIdentifier? {
        (superview as? GPUIRemoteView)?.focusSound
    }
}

@MainActor final class GPUIRemoteView: UIView, UIGestureRecognizerDelegate {
    private var items: [GPUIFocusItem] = []
    private var preferred: GPUIFocusItem?
    private var frames: [Float] = []
    private var pending = false
    private var selected = 0
    private var reconciling = false
    // nil lets the parent choose its normal sound. Explicit .none silences UIKit.
    private(set) var focusSound: UIFocusSoundIdentifier?
    private(set) var proposedControl: Int?
    override var preferredFocusEnvironments: [UIFocusEnvironment] {
        if let preferred, isUserInteractionEnabled { return [preferred] }
        return super.preferredFocusEnvironments
    }
    var ownsFocus: Bool { preferred?.isFocused == true || items.contains { $0.isFocused } }

    // Defer UIKit layout until the Rust paint callback has returned. Focus
    // updates can synchronously call back into the application.
    func stageFrames(_ data: UnsafePointer<Float>, count: Int, current: Int, reading: Bool = false) {
        guard count > 0, (0..<count).contains(current) else { return }
        focusSound = reading ? UIFocusSoundIdentifier.none : nil
        let input = UnsafeBufferPointer(start: data, count: count * 5)
        guard selected != current || !frames.elementsEqual(input) else { return }
        selected = current
        frames = Array(input)
        pending = true
    }

    func applyFrames() {
        guard !frames.isEmpty, isUserInteractionEnabled else { return }
        // A sheet can finish dismissing after the first active frame.
        // Restore the native item even when the painted page did not change.
        guard pending || preferred?.isFocused != true else { return }
        pending = false
        reconciling = true
        defer { reconciling = false }
        let count = frames.count / 5
        while items.count < count {
            let item = GPUIFocusItem()
            item.backgroundColor = .clear
            items.append(item)
            addSubview(item)
        }
        // Keep the actual focused UIView as rows enter and leave the
        // viewport. Moving focus by hand here interrupts tvOS momentum.
        if let active = items.firstIndex(where: { $0.isFocused }), active != selected {
            items.swapAt(active, selected)
        }
        for i in 0..<count {
            let k = i * 5
            let item = items[i]
            item.tag = Int(frames[k])
            let frame = CGRect(x: CGFloat(frames[k+1]) * bounds.width, y: CGFloat(frames[k+2]) * bounds.height,
                               width: CGFloat(frames[k+3]) * bounds.width, height: CGFloat(frames[k+4]) * bounds.height)
            if item.frame != frame { item.frame = frame }
        }
        let old = preferred
        preferred = items[selected]
        while items.count > count { items.removeLast().removeFromSuperview() }
        #if DEBUG
        if testingRemote, old !== preferred {
            old?.isAccessibilityElement = false
            old?.accessibilityIdentifier = nil
            preferred?.isAccessibilityElement = true
            preferred?.accessibilityIdentifier = "bluefinGPUIRemote"
        }
        #endif
        if preferred?.isFocused != true, window?.isKeyWindow == true {
            let system = UIFocusSystem.focusSystem(for: self)
            system?.requestFocusUpdate(to: self)
            system?.updateFocusIfNeeded()
        }
    }

    #if DEBUG
    func report(_ label: String) {
        preferred?.accessibilityLabel = label
        preferred?.accessibilityValue = accessibilityValue
    }
    #endif

    private func move(_ context: UIFocusUpdateContext) {
        guard !reconciling, isUserInteractionEnabled, window?.isKeyWindow == true,
              let prior = context.previouslyFocusedView as? GPUIFocusItem, prior.superview === self else { return }
        let key: GPUIRemoteKey
        switch context.focusHeading {
        case .up: key = .up
        case .down: key = .down
        case .left: key = .left
        case .right: key = .right
        default: return
        }
        proposedControl = (context.nextFocusedView as? GPUIFocusItem)?.tag
        defer { proposedControl = nil }
        pending = true
        onKey?(key)
    }

    override func didUpdateFocus(in context: UIFocusUpdateContext, with coordinator: UIFocusAnimationCoordinator) {
        super.didUpdateFocus(in: context, with: coordinator)
        guard context.nextFocusedView?.superview === self else { return }
        move(context)
    }

    // The next row can be outside the painted viewport. Let GPUI reveal
    // that row when UIKit reaches the edge of the visible focus regions.
    @objc private func atEdge(_ note: Notification) {
        guard let context = note.userInfo?[UIFocusSystem.focusUpdateContextUserInfoKey] as? UIFocusUpdateContext else { return }
        move(context)
    }

    var onKey: ((GPUIRemoteKey) -> Void)?
    var onBack: (() -> Bool)?
    private var handledBack = false

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let presses = presses.filter { !consoleConsumes($0) }
        if presses.contains(where: { $0.type == .menu }) {
            handledBack = onBack?() == true
        }
        let other = presses.filter { !consoleConsumes($0) && ($0.type != .menu || !handledBack) }
        if !other.isEmpty { super.pressesBegan(other, with: event) }
    }

    override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let other = presses.filter { !consoleConsumes($0) && ($0.type != .menu || !handledBack) }
        if presses.contains(where: { $0.type == .menu }) { handledBack = false }
        if !other.isEmpty { super.pressesEnded(other, with: event) }
    }

    override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let other = presses.filter { !consoleConsumes($0) && ($0.type != .menu || !handledBack) }
        if presses.contains(where: { $0.type == .menu }) { handledBack = false }
        if !other.isEmpty { super.pressesCancelled(other, with: event) }
    }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive press: UIPress) -> Bool {
        !consoleConsumes(press)
    }

    override func shouldUpdateFocus(in context: UIFocusUpdateContext) -> Bool {
        if consoleOwnsInput && consolePad() & 15 != 0 { return false }
        return super.shouldUpdateFocus(in: context)
    }

    private var buttons: [UIGestureRecognizer: GPUIRemoteKey] = [:]

    override init(frame: CGRect) {
        super.init(frame: frame)
        autoresizingMask = [.flexibleWidth, .flexibleHeight]
        backgroundColor = .clear
        NotificationCenter.default.addObserver(self, selector: #selector(atEdge(_:)),
                                               name: UIFocusSystem.movementDidFailNotification, object: nil)

        func bind(_ input: UIGestureRecognizer, _ button: UIPress.PressType, _ key: GPUIRemoteKey) {
            input.delegate = self
            input.allowedTouchTypes = []
            input.allowedPressTypes = [NSNumber(value: button.rawValue)]
            input.addTarget(self, action: #selector(pressed(_:)))
            buttons[input] = key
            addGestureRecognizer(input)
        }
        let select = UITapGestureRecognizer()
        let hold = UILongPressGestureRecognizer()
        bind(select, .select, .select)
        bind(hold, .select, .details)
        select.require(toFail: hold)
        bind(UITapGestureRecognizer(), .playPause, .playPause)
    }

    required init?(coder: NSCoder) { fatalError("GPUIRemoteView is created in code") }

    func setActive(_ active: Bool) {
        isUserInteractionEnabled = active
        for input in gestureRecognizers ?? [] { input.isEnabled = active }
        if active { pending = true }
    }

    @objc private func pressed(_ input: UIGestureRecognizer) {
        guard let key = buttons[input], ownsFocus else { return }
        if input is UILongPressGestureRecognizer {
            guard input.state == .began else { return }
        } else {
            guard input.state == .ended else { return }
        }
        onKey?(key)
    }
}

struct GPUITelevisionRoot: View {
    @EnvironmentObject private var store: LibraryStore
    @EnvironmentObject private var nearby: MeshNearbyBrowser
    @Environment(\.scenePhase) private var phase
    @ObservedObject private var renderer = GPUITelevision.shared
    @State private var shelfRequest: URL?

    var body: some View {
        ZStack {
            BluefinStyle.background.ignoresSafeArea()
            if renderer.failed {
                Button("Retry Bluefin") { renderer.open(store: store, nearby: nearby) }
            } else {
                ProgressView()
            }
        }
        .onAppear { renderer.open(store: store, nearby: nearby) }
        .onOpenURL { url in
            if url.scheme == "bluefin", url.host == "connect" {
                Task { await store.openMeshPairingLink(url) }
            } else if TopShelfSnapshot.itemID(for: url) != nil {
                shelfRequest = url
            }
        }
        .task(id: shelfRequest) {
            guard let url = shelfRequest, let id = TopShelfSnapshot.itemID(for: url) else { return }
            defer { if shelfRequest == url { shelfRequest = nil } }
            // A cold launch can receive the Home Screen URL before session restoration.
            for _ in 0..<100 where store.session == nil || !renderer.readyForShelf {
                if Task.isCancelled { return }
                try? await Task.sleep(nanoseconds: 100_000_000)
            }
            guard !Task.isCancelled, store.session != nil, !store.preview,
                  TopShelfSnapshot.itemID(for: url) == id else { return }
            let owner = store.accountContext
            do {
                let item = try await store.detail(MediaItem(Id: id))
                guard !Task.isCancelled, store.accountContext == owner,
                      MediaItem.identityKey(item.Id) == MediaItem.identityKey(id),
                      TopShelfSnapshot.itemID(for: url) == id else { return }
                if url.host == "play" && item.playsVideoOnSelection {
                    await store.play(item)
                } else {
                    _ = renderer.present { ShelfDetail(item: item, owner: owner) }
                }
            } catch {
                if !Task.isCancelled && store.accountContext == owner { store.error = "This title is no longer available." }
            }
        }
        .onChange(of: phase) { phase in
            if phase == .active { renderer.open(store: store, nearby: nearby) }
            else {
                consoleOwnsInput = false
                consoleAudio?.suspend()
            }
        }
        .task {
            if store.signedIn && !store.loading { await store.refresh() }
        }
    }
}

private struct ShelfDetail: View {
    let item: MediaItem
    let owner: UUID
    @EnvironmentObject private var store: LibraryStore
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        BluefinNavigation { DetailView(item: item, onBack: { dismiss() }) }
            .onChange(of: store.playback?.id) { if $0 != nil { dismiss() } }
            .onChange(of: store.accountContext) { if $0 != owner { dismiss() } }
    }
}

@MainActor final class GPUITelevision: NSObject, ObservableObject {
    fileprivate var readyForShelf: Bool { surface?.rootViewController != nil && !opening }
    @Published private(set) var failed = false
    static let shared = GPUITelevision()
    private weak var previous: UIWindow?
    private weak var surface: UIWindow?
    private var clock: CADisplayLink?
    fileprivate let remote = GPUIRemoteView(frame: .zero)
    private var opening = false
    private var firstFrameDeadline: CFTimeInterval?
    private var submittedHome = false
    private var openingSince: CFTimeInterval?
    private let openingIndicator = UIActivityIndicatorView(style: .large)

    fileprivate var library: GPUILibrary?
    private weak var store: LibraryStore?
    private weak var nearby: MeshNearbyBrowser?
    private var keyboard: GPUIKeyboard?

    fileprivate func edit(_ text: String, secure: Bool, search: Bool) -> Bool {
        guard let surface, surface.isKeyWindow, keyboard == nil, sheet == nil, playback == nil,
              surface.rootViewController?.presentedViewController == nil else { return false }
        let input = GPUIKeyboard()
        keyboard = input
        remote.setActive(false)
        guard input.start(in: surface, text: text, secure: secure, search: search, finish: { [weak self] value in
            guard let self else { return }
            self.keyboard = nil
            if let value { value.withCString { commitText($0) } }
            else { commitText(nil) }
            self.remote.setActive(true)
        }) else {
            keyboard = nil
            remote.setActive(true)
            return false
        }
        return true
    }

    private var sheet: UIViewController?
    private var showingLibraryPlayer = false
    private var openedBefore = false

    func present<Content: View>(fullScreen: Bool = false, @ViewBuilder _ content: () -> Content) -> Bool {
        guard let store, let nearby, let root = surface?.rootViewController, root.presentedViewController == nil,
              sheet == nil, playback == nil else { return false }
        // A new hosting controller does not inherit RootView's pairing environment.
        let controller = UIHostingController(rootView: content().environmentObject(store).environmentObject(nearby)
            .foregroundStyle(BluefinStyle.text).tint(BluefinStyle.accent))
        if fullScreen {
            controller.modalPresentationStyle = .fullScreen
            controller.view.backgroundColor = BluefinStyle.uiColor(BluefinStyle.navy)
            controller.view.isOpaque = true
        }
        sheet = controller
        remote.setActive(false)
        root.present(controller, animated: !fullScreen)
        return true
    }

    func open(store: LibraryStore, nearby: MeshNearbyBrowser) {
        guard !opening else { return }
        if clock != nil {
            if !showingLibraryPlayer && surface?.rootViewController?.presentedViewController == nil && store.playback == nil {
                surface?.makeKeyAndVisible()
            }
            return
        }
        failed = false
        opening = true
        Task { @MainActor in
            defer { opening = false }
            for _ in 0..<120 {
                if let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene })
                    .first(where: { $0.activationState == .foregroundActive }),
                   let main = scene.windows.first(where: { $0.isKeyWindow }) {
                    previous = main
                    break
                }
                try? await Task.sleep(nanoseconds: 16_000_000)
            }
            guard previous != nil else { failed = true; return }
            self.store = store
            self.nearby = nearby
            library = GPUILibrary(store)
            for _ in 0..<120 {
                if let raw = showWindow() {
                    let window = Unmanaged<UIWindow>.fromOpaque(raw).takeUnretainedValue()
                    if openedBefore { refreshWindow(true) }
                    openedBefore = true
                    attach(window)
                    return
                }
                try? await Task.sleep(nanoseconds: 16_000_000)
            }
            library?.close()
            library = nil
            failed = true
            previous?.makeKeyAndVisible()
        }
    }

    private func attach(_ window: UIWindow) {
        surface = window
        window.accessibilityIdentifier = "bluefinGPUI"
        let content = window.rootViewController?.view ?? window
        remote.frame = content.bounds
        remote.onKey = { [weak self] key in _ = self?.receive(key) }
        remote.onBack = { [weak self] in self?.receive(.menu) ?? false }
        #if DEBUG
        // UI tests can count actual dispatches even as artwork animates.
        if testingRemote {
            remote.accessibilityValue = ""
        }
        #endif
        content.addSubview(remote)
        // Draw behind the same launch view while the account's shelves and
        // featured artwork resolve. Allow one display tick for Metal to present.
        // Never wait indefinitely for an unavailable server or artwork.
        if store?.signedIn == true {
            firstFrameDeadline = CACurrentMediaTime() + 4
            submittedHome = false
            window.alpha = 0
        } else {
            firstFrameDeadline = nil
            window.alpha = 1
        }
        window.makeKeyAndVisible()
        remote.setActive(firstFrameDeadline == nil)
        let link = CADisplayLink(target: self, selector: #selector(frame))
        BluefinDisplayRefresh.configure(link, screen: window.screen)
        link.add(to: .main, forMode: .common)
        clock = link
        #if DEBUG
        // A developer can exercise the same key dispatcher on a personal
        // device without installing a separately signed XCTest runner.
        if ProcessInfo.processInfo.arguments.contains("--bluefin-resume-check") ||
            ProcessInfo.processInfo.arguments.contains("--bluefin-dvr-check") {
            Task { @MainActor in
                func log(_ text: String) {
                    FileHandle.standardOutput.write(Data(("Bluefin QA " + text + "\n").utf8))
                }
                func focus() -> String {
                    var buffer = [UInt8](repeating: 0, count: 192)
                    let n = readFocus(&buffer, buffer.count)
                    return String(decoding: buffer.prefix(n), as: UTF8.self)
                }
                for _ in 0..<160 {
                    try? await Task.sleep(nanoseconds: 100_000_000)
                    if self.firstFrameDeadline == nil, self.remote.isUserInteractionEnabled { break }
                }
                guard self.clock === link, let store = self.store, store.signedIn,
                      self.remote.isUserInteractionEnabled else { log("no library"); return }
                try? await Task.sleep(nanoseconds: 700_000_000)
                log("initial feature=\(focus().contains("feature-start"))")
                if ProcessInfo.processInfo.arguments.contains("--bluefin-dvr-check") {
                    do {
                        _ = try await self.library?.respond(Data(#"{"op":"recordings"}"#.utf8))
                        log("opened DVR")
                    } catch { log("DVR unavailable") }
                    return
                }
                guard store.playback == nil, let library = self.library, library.current else {
                    log("unavailable"); return
                }
                if focus().contains("menu-") {
                    self.receive(.right)
                    try? await Task.sleep(nanoseconds: 350_000_000)
                }
                log("target feature=\(focus().contains("feature-start"))")
                guard focus().contains("feature-start") else { log("no feature"); return }
                // A featured recommendation can be unplayed. In row mode use
                // the real Play key on the first focused Home card. Shelf order
                // is customizable, so still validate the resulting handle below.
                let row = ProcessInfo.processInfo.arguments.contains("--bluefin-resume-row")
                if row {
                    for _ in 0..<80 where store.loading || store.home.resume.isEmpty {
                        try? await Task.sleep(nanoseconds: 100_000_000)
                    }
                    guard self.clock === link, library.current, store.playback == nil,
                          focus().contains("Home page feature-start") else { log("unavailable"); return }
                    for _ in 0..<3 {
                        guard self.receive(.down) else { break }
                        try? await Task.sleep(nanoseconds: 450_000_000)
                        if focus().contains("Home page card-") { break }
                    }
                    guard focus().contains("Home page card-") else { log("no card"); return }
                    log("row focused")
                }
                // The displayed feature can rotate or remain selected across a home
                // refresh. Its Play button need not point at resume.first.
                let candidates = store.home.resume
                var selection: MediaItem?
                var declined = false
                let start = CACurrentMediaTime()
                library.resumeCheck = { item in
                    guard selection == nil, !declined, item.playsVideoOnSelection,
                          item.Type != "TvChannel", item.resumeTicks > 0,
                          let saved = candidates.first(where: { MediaItem.matchesID(item.Id, $0.Id) }),
                          saved.resumeTicks == item.resumeTicks else {
                        declined = true
                        log(item.resumeTicks == 0 ? "skipped unplayed selection" : "skipped inconsistent selection")
                        return false
                    }
                    selection = item
                    log("selected ms=\(Int((CACurrentMediaTime() - start) * 1000))")
                    return true
                }
                store.startupObservation = { stage in
                    log("stage=\(stage.rawValue) ms=\(Int((CACurrentMediaTime() - start) * 1000))")
                }
                defer {
                    library.resumeCheck = nil
                    store.startupObservation = nil
                }
                guard self.receive(row ? .playPause : .select) else { log("select rejected"); return }
                var initialPosition: Double?, motion: Double?
                var previousState = "", played: Double?
                var lastSample = 0.0, maxSampleGap = 0.0, lastBytes: Int64 = 0
                var lastRequests = 0, lastTransfer = 0.0
                var firstData = false, firstBuffer = false
                // Clock movement, readiness of an attached layer and a new room
                // picture are different observations. None measures display scanout.
                func outputStage(_ view: UIView, _ player: AVPlayer) -> String? {
                    guard !view.isHidden, view.alpha > 0.01, view.window != nil,
                          !view.bounds.isEmpty else { return nil }
                    if let screen = view as? RoomSurface.Screen, screen.owner.player === player,
                       screen.hasPresentedFrame, screen.submittedNewPicture { return "roomPictureSubmitted" }
                    func ready(_ layer: CALayer) -> Bool {
                        guard let video = layer as? AVPlayerLayer else { return false }
                        return video.player === player && !video.isHidden && video.opacity > 0
                            && !video.bounds.isEmpty && video.isReadyForDisplay
                    }
                    if ready(view.layer) || view.layer.sublayers?.contains(where: ready) == true {
                        return "layerReady"
                    }
                    for child in view.subviews {
                        if let stage = outputStage(child, player) { return stage }
                    }
                    return nil
                }
                weak var observedItem: AVPlayerItem?
                var output: String?
                for _ in 0..<460 {
                    try? await Task.sleep(nanoseconds: 50_000_000)
                    let elapsed = CACurrentMediaTime() - start
                    maxSampleGap = max(maxSampleGap, elapsed - lastSample)
                    lastSample = elapsed
                    guard library.current, self.library === library, !declined else { return }
                    guard let expected = selection, let playback = store.playback else {
                        if elapsed > 10 { log(selection == nil ? "no selection" : "no player"); return }
                        continue
                    }
                    let player = playback.player
                    let native = player.currentItem
                    let state = "match=\(MediaItem.matchesID(playback.item.Id, expected.Id)) status=\(native?.status.rawValue ?? -1) rateState=\(player.timeControlStatus.rawValue) started=\(playback.started) recovery=\(playback.recoveringVideo) failure=\(playback.failure != nil) ranges=\(native?.loadedTimeRanges.count ?? 0)"
                    guard MediaItem.matchesID(playback.item.Id, expected.Id) else {
                        log("wrong item"); return
                    }
                    if observedItem !== native {
                        observedItem = native
                        output = nil
                    }
                    if output == nil, native?.status == .readyToPlay {
                        for surface in window.windowScene?.windows ?? [window] {
                            if let stage = outputStage(surface, player) {
                                output = stage
                                log("output=\(stage) ms=\(Int((CACurrentMediaTime() - start) * 1000))")
                                break
                            }
                        }
                    }
                    // A remuxed or windowed stream may start at media time zero.
                    let position = playback.lyricPositionSeconds
                    // Record only numeric milestones and aggregate transport costs.
                    // A stalled main actor must be visible in the timing evidence.
                    let access = native?.accessLog()?.events.last
                    let requests = access?.numberOfMediaRequests ?? 0
                    let received = access?.numberOfBytesTransferred ?? 0
                    let transfer = access?.transferDuration ?? 0
                    let hasBuffer = native?.loadedTimeRanges.contains { $0.timeRangeValue.duration.seconds > 0 } ?? false
                    let grew = !firstBuffer && hasBuffer
                    let arrived = !firstData && received > 0
                    if grew || arrived || requests != lastRequests || received < lastBytes || transfer < lastTransfer {
                        log("transfer ms=\(Int(elapsed * 1000)) requests=\(requests) bytes=\(received) activeSeconds=\(transfer) firstBytes=\(arrived) firstBuffer=\(grew)")
                    }
                    firstData = firstData || arrived
                    firstBuffer = firstBuffer || grew
                    lastBytes = received
                    lastRequests = requests
                    lastTransfer = transfer
                    if state != previousState || Int(elapsed * 20) % 40 == 0 {
                        let errors = native?.errorLog()?.events.suffix(2).map { $0.errorStatusCode } ?? []
                        let span = native?.loadedTimeRanges.first?.timeRangeValue
                        let method = ["DirectPlay", "DirectStream", "Transcode"].contains(playback.playMethod) ? playback.playMethod : "other"
                        log("path=\(method) dropped=\(access?.numberOfDroppedVideoFrames ?? -1) stalls=\(access?.numberOfStalls ?? -1)")
                        log("buffer=\(span?.start.seconds ?? -1) duration=\(span?.duration.seconds ?? -1) bytes=\(access?.numberOfBytesTransferred ?? 0) requests=\(access?.numberOfMediaRequests ?? 0) errors=\(errors)")
                        log("\(Int(1000 * elapsed))ms " + state + " position=\(position) target=\(Double(expected.resumeTicks) / 10_000_000)")
                        previousState = state
                    }
                    if playback.started, played == nil, player.currentTime().seconds.isFinite {
                        played = elapsed
                        initialPosition = position
                    }
                    if let initialPosition, motion == nil, position > initialPosition + 0.001 {
                        motion = elapsed
                        log("motionMs=\(Int(elapsed * 1000))")
                        log("motion sampleGapMaxMs=\(Int(maxSampleGap * 1000)) bytes=\(received) requests=\(requests) transferSeconds=\(transfer)")
                    }
                    if let played, let initialPosition, elapsed - played > 8 {
                        let delta = initialPosition - Double(expected.resumeTicks) / 10_000_000
                        let progress = position - initialPosition
                        log("startMs=\(Int(played * 1000)) offsetError=\(delta) advanced=\(progress)")
                        if output == nil { log("missing video output evidence") }
                        log(output != nil && played <= 10 && motion != nil && abs(delta) <= 1 && progress > 6 && playback.failure == nil
                            ? "resume verified" : "resume mismatch or stall")
                        store.dismissPlayback()
                        return
                    }
                }
                log("resume timeout")
                if let selection, let playback = store.playback,
                   MediaItem.matchesID(playback.item.Id, selection.Id) {
                    store.dismissPlayback()
                }
            }
        } else if ProcessInfo.processInfo.arguments.contains("--gpui-poster-check") {
            Task { @MainActor in
                let keys: [GPUIRemoteKey] = ProcessInfo.processInfo.arguments.contains("--gpui-feature-check")
                    ? [.down, .select, .details] : [.down, .select, .down, .down, .right, .details]
                for key in keys {
                    try? await Task.sleep(nanoseconds: key == .down ? 4_000_000_000 : 650_000_000)
                    guard self.clock === link, self.remote.isUserInteractionEnabled else { return }
                    self.receive(key)
                }
            }
        } else if ProcessInfo.processInfo.arguments.contains("--gpui-navigation-check") {
            Task { @MainActor in
                // Enter Movies, visit the first rail, inspect a poster, then
                // return to Home. Never press Select on a media action.
                for key: GPUIRemoteKey in [.down, .select, .down, .down, .right, .details, .menu, .menu, .menu] {
                    try? await Task.sleep(nanoseconds: 400_000_000)
                    guard self.clock === link, self.remote.isUserInteractionEnabled else { return }
                    self.receive(key)
                }
            }
        }
        #endif
    }

    #if DEBUG
    private var playbackProbe: UIView?
    #endif
    private var playback: UIViewController?
    private var publicPlayer: AVPlayer?
    private var status: NSKeyValueObservation?
    private var completion: NSObjectProtocol?

    private var dock: UIHostingController<TelevisionDock>?
    private var releasedPublicFocus = false

    func showDock(_ model: RoomDock) -> Bool {
        guard let surface, let parent = surface.rootViewController, dock == nil else { return false }
        let host = UIHostingController(rootView: TelevisionDock(dock: model))
        parent.addChild(host)
        let bar = host.view!
        bar.backgroundColor = .clear
        bar.isUserInteractionEnabled = false
        bar.translatesAutoresizingMaskIntoConstraints = false
        parent.view.addSubview(bar)
        NSLayoutConstraint.activate([
            bar.centerXAnchor.constraint(equalTo: parent.view.centerXAnchor),
            bar.bottomAnchor.constraint(equalTo: parent.view.safeAreaLayoutGuide.bottomAnchor, constant: -110),
            bar.widthAnchor.constraint(equalToConstant: RoomLayout.shared.maxWidth * 2),
            bar.heightAnchor.constraint(equalToConstant: RoomLayout.shared.height * 2)
        ])
        host.didMove(toParent: parent)
        dock = host
        if publicPlayer != nil && !releasedPublicFocus {
            releasedPublicFocus = true
            _ = pressKey(GPUIRemoteKey.menu.rawValue)
        }
        surface.makeKeyAndVisible()
        remote.setActive(true)
        return true
    }
    private func removeDock() {
        dock?.willMove(toParent: nil)
        dock?.view.removeFromSuperview()
        dock?.removeFromParent()
        dock = nil
    }

    func play(_ url: URL, movie: Bool, title: String) -> Bool {
        guard !showingLibraryPlayer, let root = previous?.rootViewController, root.presentedViewController == nil,
              playback == nil else { return false }
        let item = AVPlayerItem(url: url)
        let player = AVPlayer(playerItem: item)
        publicPlayer = player
        let controller = UIHostingController(rootView: RoomPlayer(player: player, movie: movie, title: title, close: { [weak self] in
                self?.playback?.dismiss(animated: true)
            }))
        controller.modalPresentationStyle = .fullScreen
        playback = controller
        #if DEBUG
        if testingRemote {
            // Report the underlying player state even when the controls
            // have faded out. Do not expose media metadata.
            let probe = UIView(frame: CGRect(x: 120, y: 120, width: 4, height: 4))
            probe.isAccessibilityElement = true
            probe.isUserInteractionEnabled = false
            probe.accessibilityIdentifier = "bluefinPublicPlayback"
            playbackProbe = probe
        }
        #endif
        surface?.isHidden = true
        previous?.makeKeyAndVisible()
        remote.setActive(false)
        completion = NotificationCenter.default.addObserver(forName: .AVPlayerItemDidPlayToEndTime,
                                                             object: item, queue: .main) { [weak controller] _ in
            Task { @MainActor in controller?.dismiss(animated: true) }
        }
        status = item.observe(\.status, options: [.new]) { [weak controller] item, _ in
            guard item.status == .failed else { return }
            Task { @MainActor in
                guard let controller, controller.presentedViewController == nil else { return }
                let alert = UIAlertController(title: "Playback unavailable",
                                              message: "This stream could not be played on Apple TV.",
                                              preferredStyle: .alert)
                alert.addAction(UIAlertAction(title: "Back", style: .cancel) { [weak controller] _ in
                    controller?.dismiss(animated: true)
                })
                controller.present(alert, animated: true)
            }
        }
        root.present(controller, animated: true)
        return true
    }

    @objc private func frame() {
        if let clock { BluefinDisplayRefresh.configure(clock, screen: surface?.screen) }
        if let store, library?.current == false, !store.signingOut {
            library?.close()
            library = GPUILibrary(store)
            refreshWindow(true)
        }
        if let sheet {
            guard sheet.presentingViewController == nil else { return }
            self.sheet = nil
            remote.setActive(true)
        }
        // The account's existing player owns progress, subtitles, resume,
        // network cleanup and Karaoke. Restore the same GPUI focus on exit.
        let showingMedia = store?.playback.map { $0.item.Type != "Audio" || store?.musicExpanded == true } ?? false
        // Leave the selected title visible while the player prepares in
        // the hosting window. Hand off once it can render or needs input.
        if !showingLibraryPlayer, playback == nil, let movie = store?.playback,
           movie.openingVideo, movie.roomControlID == nil, let surface {
            let now = CACurrentMediaTime()
            if openingSince == nil {
                openingSince = now
                openingIndicator.center = CGPoint(x: surface.bounds.midX, y: surface.bounds.midY)
                surface.addSubview(openingIndicator)
                openingIndicator.startAnimating()
            }
            if now - (openingSince ?? now) < 3 { return }
        }
        if openingSince != nil {
            openingSince = nil
            openingIndicator.stopAnimating()
            openingIndicator.removeFromSuperview()
        }
        if showingMedia, !showingLibraryPlayer, playback == nil {
            showingLibraryPlayer = true
            remote.setActive(false)
            surface?.isHidden = true
            previous?.makeKeyAndVisible()
        }
        if let dock {
            let player = dock.rootView.dock.player
            if (showingMedia && store?.playback?.player === player) ||
                (publicPlayer === player && playback?.presentingViewController != nil) {
                drawLibrary()
                return
            }
            removeDock()
            if showingMedia {
                surface?.isHidden = true
                previous?.makeKeyAndVisible()
                remote.setActive(false)
            }
        }
        if showingLibraryPlayer {
            guard !showingMedia else { return }
            showingLibraryPlayer = false
            surface?.makeKeyAndVisible()
            remote.setActive(true)
            refreshWindow(false)
        }
        if let controller = playback {
            #if DEBUG
            if let probe = playbackProbe, let player = publicPlayer {
                if probe.superview == nil { controller.viewIfLoaded?.window?.addSubview(probe) }
                let state: String
                switch player.timeControlStatus {
                case .playing where player.currentTime().seconds > 0: state = "playing"
                case .paused: state = "paused"
                default: state = "loading"
                }
                if probe.accessibilityLabel != state { probe.accessibilityLabel = state }
            }
            #endif
            guard controller.presentingViewController == nil else { return }
            #if DEBUG
            playbackProbe?.removeFromSuperview()
            playbackProbe = nil
            #endif
            publicPlayer?.pause()
            publicPlayer = nil
            if let completion { NotificationCenter.default.removeObserver(completion) }
            completion = nil
            status = nil
            playback = nil
            surface?.makeKeyAndVisible()
            remote.setActive(true)
            if !releasedPublicFocus { _ = pressKey(GPUIRemoteKey.menu.rawValue) }
            releasedPublicFocus = false
        }
        drawLibrary()
    }

    private func drawLibrary() {
        if surface?.isKeyWindow == true && UIApplication.shared.applicationState == .active {
            let ready = drawFrame()
            if let deadline = firstFrameDeadline {
                if !submittedHome && CACurrentMediaTime() < deadline {
                    submittedHome = ready
                    return
                }
                firstFrameDeadline = nil
                surface?.alpha = 1
                remote.setActive(true)
            }
            remote.applyFrames()
            #if DEBUG
            if testingRemote {
                var buffer = [UInt8](repeating: 0, count: 160)
                let count = readFocus(&buffer, buffer.count)
                let label = String(decoding: buffer.prefix(count), as: UTF8.self)
                remote.report(label)
                if remote.accessibilityLabel != label {
                    remote.accessibilityLabel = label
                    // A paired device can run this walk without provisioning
                    // a second XCTest app. Emit only opaque control identifiers.
                    FileHandle.standardOutput.write(Data("Bluefin focus \(label)\n".utf8))
                }
            }
            #endif
        }
    }

    @discardableResult
    private func receive(_ key: GPUIRemoteKey) -> Bool {
        guard remote.isUserInteractionEnabled, surface?.isKeyWindow == true,
              surface?.rootViewController?.presentedViewController == nil,
              UIApplication.shared.applicationState == .active else { return false }
        #if DEBUG
        if let history = remote.accessibilityValue {
            remote.accessibilityValue = String((history + String(key.rawValue)).suffix(32))
        }
        #endif
        if openingSince != nil {
            if key == .menu { store?.dismissPlayback() }
            return true
        }
        if let dock, dock.rootView.dock.handle(key, leave: {
            self.removeDock()
            self.remote.setActive(false)
            self.surface?.isHidden = true
            self.previous?.makeKeyAndVisible()
        }) { return true }
        if let target = remote.proposedControl { return moveFocus(key.rawValue, target) }
        return pressKey(key.rawValue)
    }
}
#endif
#endif
