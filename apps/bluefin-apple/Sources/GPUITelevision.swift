#if os(tvOS) && BLUEFIN_GPUI_TV
import SwiftUI
import UIKit
import AVKit

// tvOS allows UserDefaults for persistent preferences. Keep this domain
// independent of Apple sign-in, pairing and library credentials.
private let settingsKey = "bluefin.gpui.publicPreferences.v1"

@_cdecl("bluefin_tv_preferences")
func readPublicPreferences(_ buffer: UnsafeMutablePointer<UInt8>, _ capacity: Int) -> Int {
    guard let data = UserDefaults.standard.data(forKey: settingsKey) else { return 0 }
    guard !data.isEmpty, data.count <= capacity else { return -1 }
    data.copyBytes(to: buffer, count: data.count)
    return data.count
}

@_cdecl("bluefin_tv_save_preferences")
func writePublicPreferences(_ buffer: UnsafePointer<UInt8>, _ count: Int) -> Bool {
    guard (1...65_536).contains(count) else { return false }
    UserDefaults.standard.set(Data(bytes: buffer, count: count), forKey: settingsKey)
    return true
}

@_cdecl("bluefin_tv_play")
@MainActor func playPublicStream(_ raw: UnsafePointer<CChar>) -> Bool {
    guard let url = URL(string: String(cString: raw)), url.scheme == "https",
          url.host != nil, url.user == nil, url.password == nil else { return false }
    return GPUITelevision.shared.play(url)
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

private struct GPUIKeyboard: View {
    @Environment(\.dismiss) private var dismiss
    @FocusState private var editing: Bool
    @State private var submitted = false
    @State var text: String
    let secure: Bool

    private func submit() {
        guard !submitted else { return }
        submitted = true
        text.withCString { commitText($0) }
        dismiss()
    }

    var body: some View {
        VStack(spacing: 32) {
            Group {
                if secure { SecureField("Password", text: $text) }
                else { TextField("Enter text", text: $text) }
            }
            .focused($editing)
            .autocorrectionDisabled()
            .textInputAutocapitalization(.never)
            .onSubmit(submit)
            HStack {
                Button("Cancel") { dismiss() }
                Button("Done",action:submit)
            }
        }
        .frame(maxWidth: 900)
        .onAppear { editing = true }
        .onDisappear { if !submitted { commitText(nil) } }
    }
}

@_cdecl("bluefin_tv_keyboard")
@MainActor func showTVKeyboard(_ raw: UnsafePointer<CChar>, _ secure: Bool) -> Bool {
    let text = String(cString:raw)
    return GPUITelevision.shared.present { GPUIKeyboard(text:text, secure:secure) }
}

@_cdecl("bluefin_tv_connect")
@MainActor func showTVConnect() -> Bool {
    GPUITelevision.shared.present { BluefinNavigation { MeshConnectionsView() } }
}

@_cdecl("bluefin_tv_youtube")
@MainActor func showTVYouTube(_ raw: UnsafePointer<CChar>) -> Bool {
    guard let url = URL(string:String(cString:raw)), GPUIYouTube.permits(url) else { return false }
    return GPUITelevision.shared.present { GPUIYouTubeView(url:url) }
}

// The Rust application retains its Metal window. UIKit owns the scene,
// remote recognizers and display clock, and can return to the same native view.
@_silgen_name("bluefin_gpui_show") private func showWindow() -> UnsafeMutableRawPointer?
@_silgen_name("bluefin_gpui_draw") private func drawFrame()
@_silgen_name("bluefin_gpui_press") private func pressKey(_ key: Int32) -> Bool

@MainActor final class GPUITelevision: NSObject {
    static let shared = GPUITelevision()
    private weak var previous: UIWindow?
    private weak var surface: UIWindow?
    private var clock: CADisplayLink?
    private var inputs: [UIGestureRecognizer: Int32] = [:]
    private var opening = false

    fileprivate var library: GPUILibrary?
    private weak var store: LibraryStore?
    private var sheet: UIViewController?
    private var showingLibraryPlayer = false
    private var openedBefore = false

    func present<Content: View>(@ViewBuilder _ content: () -> Content) -> Bool {
        guard let store, let root = surface?.rootViewController, root.presentedViewController == nil,
              sheet == nil, playback == nil else { return false }
        let controller = UIHostingController(rootView: content().environmentObject(store)
            .foregroundStyle(BluefinStyle.text).tint(BluefinStyle.accent))
        sheet = controller
        for gesture in inputs.keys { gesture.isEnabled = false }
        root.present(controller, animated:true)
        return true
    }

    func open(store: LibraryStore) {
        guard !opening, clock == nil else { return }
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
            guard previous != nil else { return }
            self.store = store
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
            previous?.makeKeyAndVisible()
        }
    }

    private func attach(_ window: UIWindow) {
        surface = window
        window.accessibilityIdentifier = "bluefinGPUI"
        window.makeKeyAndVisible()
        let presses: [UIPress.PressType] = [.upArrow, .downArrow, .leftArrow, .rightArrow, .select, .menu, .playPause]
        for (key, press) in presses.enumerated() {
            let tap = UITapGestureRecognizer(target: self, action: #selector(receive(_:)))
            tap.allowedPressTypes = [NSNumber(value: press.rawValue)]
            tap.allowedTouchTypes = []
            window.addGestureRecognizer(tap)
            inputs[tap] = Int32(key)
            if press == .select {
                let hold = UILongPressGestureRecognizer(target: self, action: #selector(receive(_:)))
                hold.allowedPressTypes = tap.allowedPressTypes
                hold.allowedTouchTypes = []
                window.addGestureRecognizer(hold)
                tap.require(toFail: hold)
                inputs[hold] = 7
            }
        }
        let directions: [UISwipeGestureRecognizer.Direction] = [.up, .down, .left, .right]
        for (key, direction) in directions.enumerated() {
            let swipe = UISwipeGestureRecognizer(target: self, action: #selector(receive(_:)))
            swipe.direction = direction
            window.addGestureRecognizer(swipe)
            inputs[swipe] = Int32(key)
        }
        let link = CADisplayLink(target: self, selector: #selector(frame))
        link.add(to: .main, forMode: .common)
        clock = link
        #if DEBUG
        // A developer can exercise the same key dispatcher on a personal
        // device without installing a separately signed XCTest runner.
        if ProcessInfo.processInfo.arguments.contains("--gpui-navigation-check") {
            Task { @MainActor in
                for key: Int32 in [3, 4, 1, 3, 1, 0, 0, 1, 1, 3, 7] {
                    try? await Task.sleep(nanoseconds: 400_000_000)
                    guard self.clock === link, self.playback == nil else { return }
                    _ = pressKey(key)
                }
            }
        }
        #endif
    }

    private var playback: AVPlayerViewController?
    private var status: NSKeyValueObservation?
    private var completion: NSObjectProtocol?

    func play(_ url: URL) -> Bool {
        guard let root = surface?.rootViewController, root.presentedViewController == nil,
              playback == nil else { return false }
        let item = AVPlayerItem(url: url)
        let controller = AVPlayerViewController()
        controller.player = AVPlayer(playerItem: item)
        controller.modalPresentationStyle = .fullScreen
        playback = controller
        for gesture in inputs.keys { gesture.isEnabled = false }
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
        root.present(controller, animated: true) { controller.player?.play() }
        return true
    }

    @objc private func frame() {
        if let store, library?.current == false, !store.signingOut {
            library?.close()
            library = GPUILibrary(store)
            refreshWindow(true)
        }
        if let sheet {
            guard sheet.presentingViewController == nil else { return }
            self.sheet = nil
            for gesture in inputs.keys { gesture.isEnabled = true }
        }
        // The account's existing player owns progress, subtitles, resume,
        // network cleanup and Sing. Restore the same GPUI focus on exit.
        let showingMedia = store?.playback.map { $0.item.Type != "Audio" || store?.musicExpanded == true } ?? false
        if showingMedia, !showingLibraryPlayer, playback == nil {
            showingLibraryPlayer = true
            surface?.isHidden = true
            previous?.makeKeyAndVisible()
        }
        if showingLibraryPlayer {
            guard !showingMedia else { return }
            showingLibraryPlayer = false
            surface?.makeKeyAndVisible()
            refreshWindow(false)
        }
        if let controller = playback {
            guard controller.presentingViewController == nil else { return }
            controller.player?.pause()
            if let completion { NotificationCenter.default.removeObserver(completion) }
            completion = nil
            status = nil
            playback = nil
            for gesture in inputs.keys { gesture.isEnabled = true }
            _ = pressKey(5)
        }
        if surface?.isKeyWindow == true && UIApplication.shared.applicationState == .active {
            drawFrame()
        }
    }

    @objc private func receive(_ input: UIGestureRecognizer) {
        guard input.state == (input is UILongPressGestureRecognizer ? .began : .ended),
              let key = inputs[input] else { return }
        if !pressKey(key), key == 5 {
            library?.close()
            library = nil
            store = nil
            clock?.invalidate()
            clock = nil
            for gesture in inputs.keys { surface?.removeGestureRecognizer(gesture) }
            inputs.removeAll()
            surface?.isHidden = true
            previous?.makeKeyAndVisible()
            previous = nil
        }
    }
}
#endif
