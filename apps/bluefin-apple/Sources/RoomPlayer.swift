#if (os(iOS) || os(tvOS)) && (BLUEFIN_GPUI_FIRST || BLUEFIN_GPUI_TV || BLUEFIN_ROOMS)
import AVKit
import SwiftUI

/// A platform control surface for the shared Rust room. Native presentation
/// borrows this same player only for as long as the viewer requests it.
struct RoomPlayer: View {
    let player: AVPlayer
    let playback: PlaybackController?
    let movie: Bool
    let close: () -> Void
    var minimize: (() -> Void)?
    var compact = false
    @Environment(\.accessibilityReduceMotion) private var reduced
    @State private var options: RoomSettings
    @State private var native = false
    @State private var resumeNative = false
    @State private var ready: Bool?
    @State private var visible = true
    @State private var panel = Panel.main
    @State private var focus = 0
    @State private var activity = 0
    @State private var started = false
    @State private var playing = false
    @State private var position = 0.0
    @State private var duration = 0.0
    @State private var status: String?
    @State private var progress: Any?
    @State private var scrubbing = false

    init(player: AVPlayer, playback: PlaybackController? = nil, movie: Bool, close: @escaping () -> Void,
         minimize: (() -> Void)? = nil, compact: Bool = false) {
        self.player = player
        self.playback = playback
        self.movie = movie
        self.close = close
        self.minimize = minimize
        self.compact = compact
        #if os(tvOS)
        _visible = State(initialValue: false)
        #endif
        _options = State(initialValue: RoomSettings(kind: movie ? 10 : 0))
    }
    private enum Panel { case main, rooms, picture, lights }
    private static let rooms = [0, 10, 2, 6, 1, 3, 4, 5, 7, 8, 9]
    private static func name(_ kind: Int) -> String {
        let name = bluefin_room_label(UInt32(kind))
        return String(decoding: UnsafeBufferPointer(start: name.bytes, count: name.len), as: UTF8.self)
    }
    private var television: Bool {
        #if os(tvOS)
        true
        #else
        false
        #endif
    }
    private struct Action {
        let name: String
        let symbol: String
        let run: () -> Void
        init(_ name: String, _ symbol: String, _ run: @escaping () -> Void) {
            self.name = name; self.symbol = symbol; self.run = run
        }
    }
    private func seek(_ seconds: Double) {
        guard duration > 0 else { return }
        let target = min(duration, max(0, seconds))
        if let playback { playback.seek(seconds: target) }
        else { player.seek(to: CMTime(seconds: target, preferredTimescale: 600)) }
        activity += 1
    }
    private func toggle() {
        if let playback { playback.toggle() }
        else if player.rate > 0 { player.pause() }
        else { player.play() }
        playing = player.rate > 0
        activity += 1
    }
    private func open(_ next: Panel) {
        panel = next
        focus = 0
        activity += 1
        visible = true
    }
    private func center() {
        options.camera = RoomCamera()
        options.fill = false
        activity += 1
    }
    private func select(_ kind: Int) {
        if options.kind != kind { ready = nil }
        options.kind = kind
        center()
        open(.main)
        visible = false
    }
    private func enterNative() {
        resumeNative = player.rate > 0
        native = true
        visible = false
    }
    private func tap() {
        if compact { minimize?(); return }
        if visible { visible = false } else { open(.main) }
    }

    private var actions: [Action] {
        switch panel {
        case .main:
            var result = [Action(playing ? "Pause" : "Play", playing ? "pause.fill" : "play.fill", toggle)]
            if television {
                result += [Action("Back 10", "gobackward.10") { seek(position - 10) },
                           Action("Ahead 10", "goforward.10") { seek(position + 10) }]
            }
            result += [Action("Rooms", "cube") { open(.rooms) },
                       Action("Picture", "tv") { open(.picture) },
                       Action("Lighting", "lightbulb") { open(.lights) }]
            if television {
                result.append(Action("Zoom", "plus.magnifyingglass") {
                    options.camera.buttonZoom = true
                    visible = false
                })
            }
            result += [Action("Native", "play.rectangle", enterNative)]
            if television { result.append(Action("Close", "xmark", close)) }
            return result
        case .rooms:
            return Self.rooms.map { kind in
                Action(Self.name(kind), kind == options.kind ? "checkmark.circle.fill" : "cube") { select(kind) }
            }
        case .picture:
            var result = [Action("Center", "scope", center),
                          Action(options.fill ? "Room" : "Fill TV", "arrow.up.left.and.arrow.down.right") { options.fill.toggle() }]
            if options.kind == 0 {
                result.append(Action(["Original", "Zoom to fill", "Stretch"][options.fit], "aspectratio") {
                    options.fit = (options.fit + 1) % 3
                })
            }
            if [0,5,6,7,8].contains(options.kind) {
                result.append(Action("Scan lines", options.lines ? "checkmark.circle" : "circle") { options.lines.toggle() })
                result.append(Action("Curve", options.curve ? "checkmark.circle" : "circle") { options.curve.toggle() })
            }
            return result
        case .lights:
            return [
                Action("Auto dim", options.light < 0 ? "checkmark.circle" : "lightbulb") { options.light = -1 },
                Action("Dim", "sun.min") { options.light = max(0, options.light - 0.2) },
                Action("Brighten", "sun.max") { options.light = min(1, max(0, options.light) + 0.2) },
                Action("Less glow", "minus.circle") { options.gain = max(0.01, options.gain - 0.1) },
                Action("More glow", "plus.circle") { options.gain = min(1, options.gain + 0.1) }
            ]
        }
    }

    private func press(_ key: UIPress.PressType, down: Bool, cancelled: Bool) {
        #if os(tvOS)
        if key == .select {
            if visible {
                if !down && !cancelled { run(focus) }
                return
            }
            if down { options.camera.beginSelect(); activity += 1; return }
            guard options.camera.endSelect(cancelled: cancelled) else { return }
            if options.camera.buttonZoom { options.camera.buttonZoom = false }
            else { open(.main) }
            return
        }
        guard down, !cancelled else { return }
        if key == .menu {
            if options.camera.buttonZoom { options.camera.buttonZoom = false }
            else if visible { visible = false; panel = .main; focus = 0 }
            else { close() }
        } else if key == .playPause { toggle() }
        else if visible && !options.camera.holding {
            let n = actions.count
            let step = panel == .rooms ? 4 : 1
            let delta = key == .leftArrow ? -1 : key == .rightArrow ? 1 : key == .upArrow ? -step : step
            focus = min(n - 1, max(0, focus + delta))
            activity += 1
        } else {
            options.camera.pan(key == .leftArrow ? -40 : key == .rightArrow ? 40 : 0,
                               key == .upArrow ? -40 : key == .downArrow ? 40 : 0, span: 510)
        }
        #endif
    }
    private func run(_ index: Int) {
        let list = actions
        guard list.indices.contains(index) else { return }
        activity += 1
        list[index].run()
    }
    private func label(_ action: Action, _ index: Int) -> some View {
        let focusHere = television && focus == index
        return VStack(spacing: television ? 10 : 4) {
            Image(systemName: action.symbol).font(television ? .title3 : .body)
            Text(action.name).font(television ? .caption2 : .caption2.weight(.medium)).lineLimit(1).minimumScaleFactor(0.65)
        }
        .frame(maxWidth: .infinity, minHeight: television ? 90 : 46)
        .foregroundStyle(focusHere ? Color.black : .white)
        .contentShape(Rectangle())
        .background(focusHere ? Color.white : .clear, in: RoundedRectangle(cornerRadius: television ? 28 : 18))
    }
    @ViewBuilder private var dock: some View {
        let list = actions
        let columns = panel == .rooms ? (television ? 4 : 3) : list.count
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 2), count: columns), spacing: 4) {
            ForEach(list.indices, id: \.self) { i in
                #if os(tvOS)
                label(list[i], i)
                #else
                Button { run(i) } label: { label(list[i], i) }.buttonStyle(.plain)
                #endif
            }
        }.padding(television ? 16 : 8).roomGlass()
    }
    private var help: String {
        if panel == .lights { return "Room \(options.light < 0 ? "Auto" : "\(Int(options.light * 100))%")   ·   Screen \(Int(options.gain * 100))%" }
        if panel == .rooms { return "Rooms" }
        return television ? "Swipe to choose   ·   Press Back to look around" : "Drag to look around  ·  Pinch to zoom"
    }
    @ViewBuilder private var controls: some View {
        VStack(spacing: 10) {
            #if os(iOS)
            HStack {
                if let minimize {
                    Button(action: minimize) { Image(systemName: "chevron.down").frame(width: 46, height: 46).contentShape(Rectangle()) }
                        .roomGlass().accessibilityLabel("Minimize")
                }
                Spacer()
                Button(action: close) { Image(systemName: "xmark").frame(width: 46, height: 46).contentShape(Rectangle()) }
                    .roomGlass().accessibilityLabel("Close player")
            }.buttonStyle(.plain)
            #endif
            Spacer(minLength: 2)
            if let status { Text(status).font(.headline).padding().roomGlass() }
            if panel != .main {
                #if os(iOS)
                Button("Back") { open(.main) }.padding(10).roomGlass()
                #endif
            } else if duration > 0 {
                #if os(iOS)
                HStack {
                    Button { seek(position - 10) } label: { Image(systemName: "gobackward.10").frame(width: 44,height: 44).contentShape(Rectangle()) }
                    Slider(value: $position, in: 0...duration, onEditingChanged: { editing in
                        scrubbing = editing
                        if !editing { seek(position) }
                    }).tint(.white).accessibilityLabel("Position")
                    Button { seek(position + 10) } label: { Image(systemName: "goforward.10").frame(width: 44,height: 44).contentShape(Rectangle()) }
                }.padding(.horizontal, 16).frame(height: 46).roomGlass()
                #else
                ProgressView(value: min(duration, position), total: duration).tint(.white)
                #endif
            }
            Text(help).font(television ? .caption : .caption2).shadow(radius: 3)
            dock
        }
        .accessibilityIdentifier("bluefinRoomControls")
        .frame(maxWidth: television ? 1440 : 640)
        .padding(television ? 38 : 12)
        .foregroundStyle(.white)
    }

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            RoomSurface(player: player, settings: options, episode: !movie, ready: { ready = $0 },
                pan: { dx,dy,span in
                    options.camera.pan(dx,dy,span:span)
                    if visible { visible = false }
                }, menuOpen: television && visible, pinch: { options.camera.magnify($0); visible = false }, tap: tap,
                press: press, capture: !native).ignoresSafeArea()
            if ready == nil && !native {
                ZStack {
                    Color.black.ignoresSafeArea()
                    ProgressView("Opening " + Self.name(options.kind)).tint(.white)
                }.allowsHitTesting(false)
            } else if ready == false && !native {
                RoomSeat(player: player, kind: options.kind, enlarged: options.fill)
                    .ignoresSafeArea().allowsHitTesting(false)
            }
            if compact {
                HStack {
                    Spacer()
                    Button(action: toggle) { Image(systemName: playing ? "pause.fill" : "play.fill").frame(width: 42,height: 42).contentShape(Rectangle()) }
                    Button(action: close) { Image(systemName: "xmark").frame(width: 42,height: 42).contentShape(Rectangle()) }
                }.buttonStyle(.plain).foregroundStyle(.white)
            } else if visible {
                controls.transition(.opacity)
            } else if options.camera.buttonZoom || options.camera.holding {
                Text("Zoom  \(options.camera.zoom, specifier: "%.1f")×").padding().roomGlass()
                    .foregroundStyle(.white).allowsHitTesting(false).frame(maxHeight: .infinity, alignment: .bottom).padding()
            }
        }
        .animation(reduced ? nil : .easeOut(duration: 0.18), value: visible)
        #if os(tvOS)
        // Own Back at the presentation boundary, before the system dismisses
        // a library fullScreenCover. UIKit handles only the other buttons.
        .onExitCommand { press(.menu, down: true, cancelled: false) }
        #endif
        .environment(\.colorScheme, .dark)
        .onAppear {
            options.reduced = reduced
            if !started {
                started = true
                if let playback { playback.videoPresentationDidAppear() } else { player.play() }
            }
            guard progress == nil else { return }
            progress = player.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 2), queue: .main) { _ in
                MainActor.assumeIsolated {
                playing = player.rate > 0
                let total = playback?.item.RunTimeTicks.map { Double($0) / 10_000_000 } ?? player.currentItem?.duration.seconds ?? 0
                duration = total.isFinite ? max(0, total) : 0
                let current = playback?.lyricPositionSeconds ?? player.currentTime().seconds
                if !scrubbing && current.isFinite { position = min(duration, max(0, current)) }
                status = playback?.failure
                }
            }
        }
        .onDisappear {
            if let progress { player.removeTimeObserver(progress); self.progress = nil }
        }
        .task(id: activity) {
            guard !television else { return }
            try? await Task.sleep(nanoseconds: 4_000_000_000)
            if !Task.isCancelled && !scrubbing && panel == .main && status == nil { visible = false }
        }
        .fullScreenCover(isPresented: $native, onDismiss: {
            if resumeNative && player.rate == 0 {
                if let playback { playback.resume() } else { player.play() }
            } else if !resumeNative { player.pause() }
        }) { NativeRoomVideo(player: player, resume: $resumeNative).ignoresSafeArea() }
    }
}

private extension View {
    @ViewBuilder func roomGlass() -> some View {
        if #available(iOS 26, tvOS 26, *) {
            glassEffect(.regular, in: RoundedRectangle(cornerRadius: 28))
        } else {
            background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 28))
        }
    }
}

private struct NativeRoomVideo: UIViewControllerRepresentable {
    let player: AVPlayer
    @Binding var resume: Bool
    final class PlaybackState: NSObject {
        var observation: NSKeyValueObservation?
        var closing = false
    }
    func makeCoordinator() -> PlaybackState { PlaybackState() }
    func makeUIViewController(context: Context) -> AVPlayerViewController {
        let controller = AVPlayerViewController()
        controller.player = player
        let state = context.coordinator
        state.observation = player.observe(\.rate, options: [.new]) { [weak controller, weak state] _, change in
            let running = (change.newValue ?? 0) > 0
            DispatchQueue.main.async {
                guard state?.closing == false, let controller,
                      controller.viewIfLoaded?.window != nil,
                      !controller.isBeingDismissed, controller.transitionCoordinator == nil else { return }
                resume = running
            }
        }
        return controller
    }
    func updateUIViewController(_ controller: AVPlayerViewController, context: Context) {}
    static func dismantleUIViewController(_ controller: AVPlayerViewController, coordinator: PlaybackState) {
        coordinator.closing = true
        coordinator.observation = nil
        controller.player = nil
    }
}
#endif
