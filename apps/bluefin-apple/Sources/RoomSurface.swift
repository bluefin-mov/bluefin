#if (os(iOS) || os(tvOS)) && (BLUEFIN_GPUI_FIRST || BLUEFIN_GPUI_TV || BLUEFIN_ROOMS)
import AVFoundation
import Metal
import SwiftUI

/// Range is fixed for the renderer lifetime. AVFoundation, Core Video and
/// the drawable must agree before the first pixel buffer is imported.
enum RoomVideoConfiguration {
    static func supportsExtendedVideo(nativeHDR: Bool, lowPower: Bool) -> Bool {
        guard nativeHDR, !lowPower else { return false }
        if #available(iOS 26.0, tvOS 26.0, *) { return true }
        return false
    }

    static var extendedOutputSettings: [String: Any] {
        [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_64RGBAHalf,
            kCVPixelBufferMetalCompatibilityKey as String: true,
            kCVPixelBufferIOSurfacePropertiesKey as String: [:] as [String: Any],
            AVVideoColorPropertiesKey: [
                AVVideoColorPrimariesKey: AVVideoColorPrimaries_ITU_R_709_2,
                AVVideoTransferFunctionKey: AVVideoTransferFunction_Linear,
                AVVideoYCbCrMatrixKey: AVVideoYCbCrMatrix_ITU_R_709_2
            ]
        ]
    }

    static func configure(_ metal: CAMetalLayer, extended: Bool) {
        if extended, #available(iOS 26.0, tvOS 26.0, *) {
            metal.pixelFormat = .rgba16Float
            metal.colorspace = CGColorSpace(name: CGColorSpace.extendedLinearSRGB)
            metal.preferredDynamicRange = .high
            metal.contentsHeadroom = 5
            metal.toneMapMode = .ifSupported
        } else {
            metal.pixelFormat = .bgra8Unorm
            metal.colorspace = CGColorSpace(name: CGColorSpace.sRGB)
        }
    }

    // On older or constrained systems request the system SDR conversion.
    static var pixelBufferAttributes: [String: Any] {
        [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
            kCVPixelBufferMetalCompatibilityKey as String: true,
            kCVPixelBufferIOSurfacePropertiesKey as String: [:] as [String: Any],
            kCVImageBufferColorPrimariesKey as String: kCVImageBufferColorPrimaries_ITU_R_709_2,
            kCVImageBufferTransferFunctionKey as String: kCVImageBufferTransferFunction_ITU_R_709_2,
            kCVImageBufferYCbCrMatrixKey as String: kCVImageBufferYCbCrMatrix_ITU_R_709_2
        ]
    }
}

/// A Select click and a pan are independent inputs on the Siri Remote.
/// Only a click with no drag opens the controls. Ending or cancelling a
/// drag leaves the lens where the user put it and restores normal panning.
struct RoomCamera: Equatable {
    var yaw: Float = 0
    var pitch: Float = 0
    var zoom: Float = 1
    var buttonZoom = false
    private(set) var holding = false
    private var travel: Float = 0

    mutating func beginSelect() { holding = true; travel = 0 }
    mutating func endSelect(cancelled: Bool = false) -> Bool {
        defer { holding = false; travel = 0 }
        return holding && !cancelled && travel < 3
    }
    mutating func magnify(_ factor: Float) { zoom = min(4, max(0.42, zoom * factor)) }
    mutating func pan(_ dx: Float, _ dy: Float, span: Float) {
        let scale = max(100, span)
        if holding || buttonZoom {
            if holding { travel += abs(dx) + abs(dy) }
            magnify(exp(-dy * 2.2 / scale))
        } else {
            yaw = (yaw - dx * 2.5 / scale / zoom).truncatingRemainder(dividingBy: 2 * .pi)
            pitch = min(1.39, max(-1.39, pitch - dy * 2.5 / scale / zoom))
        }
    }
}

struct RoomBulb: Equatable {
    private(set) var lastBrightness = 100
    var brightness = 100 {
        didSet { if brightness > 0 { lastBrightness = brightness } }
    }
    mutating func setPower(_ on: Bool) {
        brightness = on ? lastBrightness : 0
    }
    var kelvin = 0
    var rgb: UInt32?
    var word: UInt32 {
        let light = rgb.map { 0x80000000 | ($0 & 0xffffff) } ?? UInt32(kelvin)
        return light | (UInt32(100 - brightness) << 24)
    }
}

struct RoomSettings: Equatable {
    var lamps = RoomLayout.shared.fixtures.map { Array(repeating: RoomBulb(), count: $0.count) }
    var interior: Int { RoomLayout.shared.interiors[kind] }

    // The camera starts at the room's authored seat. Only an explicit
    // camera action can move closer, independently of the picture fit.
    mutating func centerCamera() {
        camera = RoomCamera()
    }

    var camera = RoomCamera()
    var kind: Int
    var light: Float = -1
    var levels = Array(repeating: Float(0.65), count: RoomLayout.shared.interiors.count)
    var gain: Float {
        get { levels[kind] }
        set { levels[kind] = min(1, max(0.01, newValue)) }
    }
    var autoWhite = false
    var hue: UInt32 = 0
    var receiver = false
    var rear = false
    var walking = false
    var eye = SIMD3<Float>.zero
    mutating func step(_ distance: Float, reset: Bool = false) {
        if walking || reset {
            let next = bluefin_room_step(UInt32(kind), BluefinRoomEye(x: eye.x, y: eye.y, z: eye.z),
                                         camera.yaw, distance, reset)
            eye = SIMD3(next.x, next.y, next.z)
        } else {
            camera.magnify(exp(distance))
        }
    }
    var lines = true
    var curve = true
    var fill = false
    var powerOff = false
    var remoteOpen = false
    var hasPictureFit: Bool { kind == 0 || kind == 10 }
    var fit = 0
    var reduced = false
    var returning = false
}

/// Keep one render in progress and one replaceable display deadline. A draw
/// that finishes just after vsync can immediately service the latest tick,
/// without accumulating old camera snapshots or decoded pictures.
struct RoomFrameSchedule {
    private var inFlight = false
    private var latest: CFTimeInterval?

    mutating func begin(_ target: CFTimeInterval) -> Bool {
        guard !inFlight else { latest = target; return false }
        inFlight = true
        return true
    }
    mutating func finish() -> CFTimeInterval? {
        defer { latest = nil; inFlight = false }
        return latest
    }
}

/// The decoder and its clock stay on the same AVPlayerItem. Only a Metal
/// texture crosses to the Rust renderer. A busy GPU drops stale display
/// callbacks instead of queuing frames or blocking navigation.
private final class RoomRenderer: @unchecked Sendable {
    enum Result { case presented(refineAt: CFTimeInterval?, newPicture: Bool), idle, waiting, busy, unavailable }
    private let work = DispatchQueue(label: "mov.bluefin.room", qos: .userInteractive)
    private var renderer: UnsafeMutableRawPointer?
    private var cache: CVMetalTextureCache?
    private let layer: CAMetalLayer
    // Accessed only on work. An item switch invalidates all decoder metadata.
    private weak var source: AVPlayerItemVideoOutput?
    private var size: (UInt32, UInt32) = (0, 0)
    private var displaySize: CGSize = .zero

    private static let pressure = DispatchSource.makeMemoryPressureSource(eventMask: [.warning, .critical], queue: .global(qos: .utility))
    private static let observePressure: Void = {
        pressure.setEventHandler { bluefin_room_trim() }
        pressure.resume()
    }()
    private let extended: Bool
    init(_ layer: CAMetalLayer, extended: Bool) {
        self.extended = extended
        self.layer = layer
        _ = Self.observePressure
    }
    // Start Metal and read room assets while AVFoundation buffers and
    // seeks. A decoded picture must never wait in the pipeline-build queue.
    func prepare(kind: Int, ready: @escaping @MainActor (Bool) -> Void) {
        work.async { [self] in
            let available = autoreleasepool { () -> Bool in
                guard let url = Bundle.main.url(forResource: "furnishings", withExtension: "bin",
                    subdirectory: "NativeRooms") ?? Bundle.main.url(forResource: "furnishings", withExtension: "bin"),
                    let device = layer.device,
                    CVMetalTextureCacheCreate(nil, nil, device, nil, &cache) == kCVReturnSuccess else { return false }
                renderer = bluefin_room_create_with_range(Unmanaged.passUnretained(layer).toOpaque(),
                    url.deletingLastPathComponent().path, TimeZone.current.identifier, extended)
                guard let renderer else { return false }
                if kind == 0 { bluefin_room_prepare_den(renderer) }
                return true
            }
            DispatchQueue.main.async { ready(available) }
        }
    }

    func stop(detach: @escaping @MainActor () -> Void) {
        work.async { [self] in
            // A final decoder pull must finish before AVFoundation detaches
            // its output. Never wait for this queue from the main thread.
            DispatchQueue.main.async { detach() }
            if let renderer { bluefin_room_destroy(renderer) }
            renderer = nil
            cache = nil
            source = nil
        }
    }

    func seatHit(_ u: Float, _ v: Float, done: @escaping @MainActor (RoomTap) -> Void) {
        work.async { [self] in
            let hit = renderer.flatMap { RoomTap(rawValue: bluefin_room_tap($0, u, v)) } ?? .controls
            DispatchQueue.main.async { done(hit) }
        }
    }

    private func rendered(_ renderer: UnsafeMutableRawPointer, newPicture: Bool, success: Bool) -> Result {
        guard success else { return .unavailable }
        let refineAt = bluefin_room_refine_at(renderer)
        return .presented(refineAt: refineAt > 0 ? refineAt : nil, newPicture: newPicture)
    }

    func submit(_ params: BluefinRoomFrame, output: AVPlayerItemVideoOutput, redraw: Bool,
                done: @escaping @MainActor (Result) -> Void) {
        work.async { [self] in
            let result = autoreleasepool { () -> Result in
                guard let renderer, let cache else { return .unavailable }
                if source !== output {
                    source = output
                    size = (0, 0)
                    displaySize = .zero
                }
                var frame = params
                frame.time = max(frame.time, CACurrentMediaTime())
                let time = output.itemTime(forHostTime: frame.time)
                let newPicture = time.isNumeric && output.hasNewPixelBuffer(forItemTime: time)
                if !newPicture && size.0 == 0 { return .waiting }
                guard newPicture || redraw else { return .idle }
                // Poll before consuming the decoder's frame. In particular, a
                // paused final picture must still be available after a retry.
                if bluefin_room_busy(renderer, frame.time * 1000) { return .busy }
                var presented = CMTime.invalid
                var buffer = newPicture ? output.copyPixelBuffer(forItemTime: time, itemTimeForDisplay: &presented) : nil
                // Discard pre-seek frames while the decoder flushes.
                if presented.isNumeric && abs(presented.seconds - time.seconds) > 0.25 { buffer = nil }
                if let buffer {
                    size = (UInt32(CVPixelBufferGetWidth(buffer)), UInt32(CVPixelBufferGetHeight(buffer)))
                    displaySize = CVImageBufferGetDisplaySize(buffer)
                } else if size.0 == 0 { return .waiting }
                else if !redraw { return .idle }
                (frame.video_w, frame.video_h) = size
                if frame.display_aspect <= 0 && displaySize.width > 0 && displaySize.height > 0 {
                    frame.display_aspect = Float(displaySize.width / displaySize.height)
                }
                frame.utc = Date().timeIntervalSince1970
                frame.offset = Int32(TimeZone.current.secondsFromGMT() / 60)
                frame.seconds = time.seconds.isFinite ? time.seconds : 0
                if frame.seconds >= frame.duration && frame.duration > 0 { frame.flags |= 16 }
                guard let buffer else {
                    return rendered(renderer, newPicture: false, success: bluefin_room_draw(renderer, &frame, nil, nil))
                }
                var image: CVMetalTexture?
                let expected = extended ? kCVPixelFormatType_64RGBAHalf : kCVPixelFormatType_32BGRA
                guard CVPixelBufferGetPixelFormatType(buffer) == expected,
                      CVMetalTextureCacheCreateTextureFromImage(nil, cache, buffer, nil, extended ? .rgba16Float : .bgra8Unorm,
                        Int(frame.video_w), Int(frame.video_h), 0, &image) == kCVReturnSuccess,
                      let image, let texture = CVMetalTextureGetTexture(image) else { return .unavailable }
                return withExtendedLifetime((image, texture)) {
                    rendered(renderer, newPicture: true, success: bluefin_room_draw(renderer, &frame,
                        Unmanaged.passUnretained(texture as AnyObject).toOpaque(),
                        Unmanaged.passUnretained(image).toOpaque()))
                }
            }
            DispatchQueue.main.async { done(result) }
        }
    }
}

enum RoomTap: UInt8, Sendable {
    case controls = 0, switchSeat = 1, movie = 2
}

struct RoomSurface: UIViewRepresentable {
    let player: AVPlayer
    let settings: RoomSettings
    let episode: Bool
    let extended: Bool
    let ready: (Bool) -> Void
    let pan: (Float, Float, Float) -> Void
    let menuOpen: Bool
    let pinch: (Float) -> Void
    let tap: (RoomTap) -> Void
    let press: (UIPress.PressType, Bool, Bool) -> Void
    let capture: Bool
    var seeking: () -> Bool = { false }
    var reportRate: ((Double) -> Void)? = nil

    func makeUIView(context: Context) -> Screen { Screen(self) }
    func updateUIView(_ screen: Screen, context: Context) {
        if screen.owner.settings.kind != settings.kind { screen.resetScene() }
        if screen.owner.settings.camera != settings.camera || screen.owner.settings.eye != settings.eye {
            screen.cameraChanged = true
        }
        if screen.owner.settings != settings { screen.dirty = true }
        let change = screen.owner.capture != capture
        screen.owner = self
        #if os(tvOS)
        if change { screen.setNeedsFocusUpdate(); screen.updateFocusIfNeeded() }
        #endif
    }
    static func dismantleUIView(_ screen: Screen, coordinator: ()) { screen.stop() }

    final class Screen: UIView {
        var owner: RoomSurface
        var dirty = true
        private var renderer: RoomRenderer!
        private var clock: CADisplayLink?
        private weak var item: AVPlayerItem?
        private var output: AVPlayerItemVideoOutput?
        private var preparing = true
        private var schedule = RoomFrameSchedule()
        private var sampleStart: CFTimeInterval?
        private var pictures = 0
        private func measure(_ picture: Bool) {
            guard let report = owner.reportRate, owner.player.rate > 0 else {
                sampleStart = nil
                return
            }
            // Count submissions of distinct decoder images. Redrawing the
            // camera or the same paused frame cannot increase this rate.
            let now = CACurrentMediaTime()
            guard let start = sampleStart else {
                if picture { sampleStart = now; pictures = 0 }
                return
            }
            if picture { pictures += 1 }
            if now - start >= 3 {
                report(Double(pictures) / (now - start))
                sampleStart = now
                pictures = 0
            }
        }
        private var status: Bool?
        private var failures = 0
        var refineAfter: CFTimeInterval?
        private var rendererRefineAt: CFTimeInterval?
        var cameraChanged = false
        private var shutdown = 0.0
        private var powerTime = 0.0
        private var lastChange = 0.0
        private var currentKind = -1
        private var firstPlaying: CFTimeInterval?
        private var lastSecond = -1
        override class var layerClass: AnyClass { CAMetalLayer.self }
        override func layoutSubviews() {
            super.layoutSubviews()
            // tvOS may use a 1080p logical canvas on a 4K output. Metal needs
            // native pixels rather than the UIKit compatibility scale.
            if let scale = window?.screen.nativeScale, scale > 0 {
                contentScaleFactor = scale
                layer.contentsScale = scale
            }
            dirty = true
        }
        override func didMoveToWindow() {
            super.didMoveToWindow()
            if let clock { BluefinDisplayRefresh.configure(clock, screen: window?.screen) }
            clock?.isPaused = window == nil
            dirty = true
        }
        init(_ owner: RoomSurface) {
            self.owner = owner
            super.init(frame: .zero)
            let metal = layer as! CAMetalLayer
            metal.device = MTLCreateSystemDefaultDevice()
            RoomVideoConfiguration.configure(metal, extended: owner.extended)
            metal.isOpaque = true
            renderer = RoomRenderer(metal, extended: owner.extended)
            renderer.prepare(kind: owner.settings.kind) { [weak self] available in
                guard let self, clock != nil else { return }
                preparing = false
                if !available { report(false) }
            }
            let drag = UIPanGestureRecognizer(target: self, action: #selector(dragged))
            #if os(tvOS)
            drag.allowedTouchTypes = [NSNumber(value: UITouch.TouchType.indirect.rawValue)]
            drag.allowedPressTypes = []
            drag.cancelsTouchesInView = false
            #else
            addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapped(_:))))
            addGestureRecognizer(UIPinchGestureRecognizer(target: self, action: #selector(pinched)))
            drag.maximumNumberOfTouches = 1
            #endif
            addGestureRecognizer(drag)
            clock = CADisplayLink(target: self, selector: #selector(displayFrame(_:)))
            clock?.add(to: .main, forMode: .common)
        }
        required init?(coder: NSCoder) { nil }
        func stop() {
            clock?.invalidate()
            clock = nil
            renderer.stop { [item, output] in
                if let output { item?.remove(output) }
            }
            output = nil
            item = nil
        }
        #if os(tvOS)
        override var canBecomeFocused: Bool { owner.capture }
        private func route(_ presses: Set<UIPress>, down: Bool, cancel: Bool = false) -> Set<UIPress> {
            presses.filter {
                switch $0.type {
                case .select, .playPause, .upArrow, .downArrow, .leftArrow, .rightArrow:
                    owner.press($0.type, down, cancel)
                    return false
                default: return true
                }
            }
        }
        override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
            let rest = route(presses, down: true)
            if !rest.isEmpty { super.pressesBegan(rest, with: event) }
        }
        override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
            let rest = route(presses, down: false)
            if !rest.isEmpty { super.pressesEnded(rest, with: event) }
        }
        override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
            let rest = route(presses, down: false, cancel: true)
            if !rest.isEmpty { super.pressesCancelled(rest, with: event) }
        }
        override func didUpdateFocus(in context: UIFocusUpdateContext, with coordinator: UIFocusAnimationCoordinator) {
            super.didUpdateFocus(in: context, with: coordinator)
            if context.previouslyFocusedView === self { owner.press(.select, false, true) }
        }
        #else
        @objc private func tapped(_ input: UITapGestureRecognizer) {
            guard bounds.width > 0, bounds.height > 0, !owner.settings.walking else {
                owner.tap(.controls)
                return
            }
            let point = input.location(in: self)
            let kind = owner.settings.kind
            let receiver = owner.settings.receiver
            let item = owner.player.currentItem
            renderer.seatHit(Float(point.x / bounds.width), Float(point.y / bounds.height)) { [weak self] hit in
                guard let self, self.owner.capture, self.window != nil,
                      !self.owner.settings.walking, self.owner.settings.kind == kind,
                      self.owner.settings.receiver == receiver,
                      self.owner.player.currentItem === item else { return }
                self.owner.tap(hit)
            }
        }
        @objc private func pinched(_ input: UIPinchGestureRecognizer) {
            owner.pinch(Float(input.scale))
            input.scale = 1
        }
        #endif
        #if os(tvOS)
        private var menuGesture = false
        private var menuPan = GPUIRemotePan()
        #endif
        @objc private func dragged(_ input: UIPanGestureRecognizer) {
            #if os(tvOS)
            if input.state == .began { menuGesture = owner.menuOpen }
            // Never hand the second half of a menu swipe to the camera.
            guard owner.menuOpen == menuGesture else { return }
            if menuGesture {
                if let key = menuPan.update(input.state, translation: input.translation(in: self),
                                             velocity: input.velocity(in: self)) {
                    switch key {
                    case .up: owner.press(.upArrow, true, false)
                    case .down: owner.press(.downArrow, true, false)
                    case .left: owner.press(.leftArrow, true, false)
                    case .right: owner.press(.rightArrow, true, false)
                    default: break
                    }
                }
                return
            }
            #endif
            guard input.state == .began || input.state == .changed else { return }
            let d = input.translation(in: self)
            input.setTranslation(.zero, in: self)
            #if os(tvOS)
            owner.pan(Float(d.x), Float(d.y), 650)
            #else
            owner.pan(Float(d.x), Float(d.y), Float(min(bounds.width, bounds.height)))
            #endif
        }
        func resetScene() {
            status = nil
            failures = 0
            currentKind = -1
        }
        #if DEBUG && os(tvOS)
        private(set) var submittedNewPicture = false
        #endif
        var hasPresentedFrame: Bool { status == true && item != nil && item === owner.player.currentItem }
        private func report(_ ok: Bool) {
            if status != ok { status = ok; owner.ready(ok) }
        }
        @objc private func displayFrame(_ link: CADisplayLink) {
            BluefinDisplayRefresh.configure(link, screen: window?.screen)
            submitFrame(at: link.targetTimestamp)
        }
        private func submitFrame(at targetTime: CFTimeInterval) {
            guard clock != nil, !owner.seeking(), window != nil, bounds.width > 0, bounds.height > 0,
                  UIApplication.shared.applicationState == .active,
                  let native = owner.player.currentItem, schedule.begin(targetTime) else { return }
            if item !== native {
                #if DEBUG && os(tvOS)
                submittedNewPicture = false
                #endif
                if let output { item?.remove(output) }
                item = native
                sampleStart = nil
                firstPlaying = nil
                status = nil
                failures = 0
                let stream = owner.extended
                    ? AVPlayerItemVideoOutput(outputSettings: RoomVideoConfiguration.extendedOutputSettings)
                    : AVPlayerItemVideoOutput(pixelBufferAttributes: RoomVideoConfiguration.pixelBufferAttributes)
                native.add(stream)
                output = stream
                dirty = true
            }
            guard !preparing, let output else { _ = schedule.finish(); return }
            let timestamp = max(targetTime, CACurrentMediaTime())
            let options = owner.settings
            if currentKind != options.kind { currentKind = options.kind; lastChange = timestamp }
            let animate = !options.reduced && timestamp - lastChange < 2.4
            let tick = options.kind == 10 && lastSecond != Int(timestamp)
            // A paused decoder won't deliver another picture to restore full detail.
            if cameraChanged {
                cameraChanged = false
                refineAfter = timestamp + 0.25
            } else if let refineAfter, timestamp >= refineAfter {
                self.refineAfter = nil
                dirty = true
            }
            if let rendererRefineAt, timestamp >= rendererRefineAt {
                self.rendererRefineAt = nil
                dirty = true
            }
            let target = options.powerOff ? 1.0 : 0.0
            if shutdown != target {
                let step = options.reduced ? 1.0 : min(0.06, max(0, timestamp - powerTime)) / 0.36
                shutdown = target == 1 ? min(1, shutdown + step) : max(0, shutdown - step)
                dirty = true
            }
            powerTime = timestamp
            let redraw = dirty || animate || tick
            lastSecond = Int(timestamp)
            dirty = false
            let scale = window?.screen.nativeScale ?? contentScaleFactor
            var f = BluefinRoomFrame()
            f.time = timestamp
            f.duration = native.duration.seconds
            f.width = UInt32((bounds.width * scale).rounded())
            f.height = UInt32((bounds.height * scale).rounded())
            // Anamorphic transfers can share the same decoder dimensions.
            let presentation = native.presentationSize
            if presentation.width > 0 && presentation.height > 0 {
                f.display_aspect = Float(presentation.width / presentation.height)
            }
            f.kind = UInt32(options.kind)
            f.yaw = options.camera.yaw
            f.pitch = options.camera.pitch
            f.zoom = options.camera.zoom
            f.gain = options.gain
            f.light = options.light
            f.eye = BluefinRoomEye(x: options.eye.x, y: options.eye.y, z: options.eye.z)
            f.hue = options.hue
            withUnsafeMutableBytes(of: &f.fixtures) { bytes in
                let words = bytes.bindMemory(to: UInt32.self)
                for (i, bulb) in options.lamps[options.interior].enumerated() {
                    words[i] = bulb.word
                }
            }
            f.rate = owner.player.rate
            f.flags = UInt32(options.fit << 8) | (UInt32((shutdown * 255).rounded()) << 16)
            if options.remoteOpen { f.flags |= 8192 }
            if options.curve { f.flags |= 1 }
            if options.lines { f.flags |= 2 }
            if options.reduced { f.flags |= 4 }
            if options.fill { f.flags |= 8 }
            if owner.episode { f.flags |= 32 }
            if options.walking { f.flags |= 64 }
            if options.autoWhite { f.flags |= 128 }
            if options.rear { f.flags |= 1024 }
            if options.returning { f.flags |= 2048 }
            if options.receiver { f.flags |= 4096 }
            renderer.submit(f, output: output, redraw: redraw) { [weak self] result in
                guard let self, clock != nil else { return }
                defer {
                    if let next = self.schedule.finish() { self.submitFrame(at: next) }
                }
                guard owner.settings.kind == options.kind, owner.player.currentItem === native else {
                    dirty = true
                    return
                }
                if case .presented(_, let picture) = result {
                    #if DEBUG && os(tvOS)
                    if picture { submittedNewPicture = true }
                    #endif
                    measure(picture)
                } else if sampleStart != nil {
                    measure(false)
                }
                if case .idle = result { return }
                if case .waiting = result {
                    if owner.player.timeControlStatus == .playing {
                        if let firstPlaying {
                            if timestamp - firstPlaying > 3 { report(false) }
                        } else { firstPlaying = timestamp }
                    }
                    return
                }
                if case .busy = result { dirty = true; return }
                let success: Bool
                if case .presented(let refineAt, _) = result {
                    rendererRefineAt = refineAt
                    success = true
                } else { success = false }
                failures = success ? 0 : failures + 1
                if success || failures > 2 { report(success) }
                if !success && failures <= 2 { dirty = true }
            }
        }
    }
}

/// Compatibility seat for decoders restricted to an AVPlayerLayer.
struct RoomSeat: UIViewRepresentable {
    let player: AVPlayer
    let kind: Int
    let enlarged: Bool
    let fit: Int
    func makeUIView(context: Context) -> Seat { Seat() }
    func updateUIView(_ seat: Seat, context: Context) {
        seat.video.player = player
        seat.kind = kind
        seat.enlarged = enlarged
        seat.fit = fit
        seat.setNeedsLayout()
    }
    static func dismantleUIView(_ view: Seat, coordinator: ()) { view.video.player = nil }

    final class Seat: UIView {
        let video = AVPlayerLayer()
        private let aperture = CALayer()
        private let photo = UIImageView()
        var kind = 0
        var enlarged = false
        var fit = 0
        private var loaded = ""
        override init(frame: CGRect) {
            super.init(frame: frame)
            clipsToBounds = true
            backgroundColor = .black
            addSubview(photo)
            video.backgroundColor = UIColor.black.cgColor
            video.masksToBounds = true
            video.videoGravity = .resizeAspect
            aperture.masksToBounds = true
            layer.addSublayer(aperture)
            aperture.addSublayer(video)
        }
        required init?(coder: NSCoder) { nil }
        override func layoutSubviews() {
            super.layoutSubviews()
            let name = (bounds.width < bounds.height * 0.85 ? "upright-" : "seat-") + String(kind)
            if loaded != name {
                loaded = name
                let url = Bundle.main.url(forResource: name, withExtension: "webp", subdirectory: "NativeRooms") ??
                    Bundle.main.url(forResource: name, withExtension: "webp")
                photo.image = url.flatMap { UIImage(contentsOfFile: $0.path) }
            }
            let r = bluefin_room_seat(UInt32(kind), Float(bounds.width), Float(bounds.height), enlarged)
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            photo.frame = CGRect(x: CGFloat(r.left), y: CGFloat(r.top), width: CGFloat(r.width), height: CGFloat(r.height))
            aperture.frame = photo.image == nil ? bounds :
                CGRect(x: CGFloat(r.x), y: CGFloat(r.y), width: CGFloat(r.w), height: CGFloat(r.h))
            aperture.cornerRadius = kind == 0 ? aperture.bounds.height * 0.09 : 0
            video.videoGravity = fit == 2 ? .resize : (fit == 1 ? .resizeAspectFill : .resizeAspect)
            let size = video.player?.currentItem?.presentationSize ?? .zero
            let box = aperture.bounds
            let match = size.height > 0 && box.height > 0 &&
                abs(size.width * box.height - box.width * size.height) <= box.width * size.height * 0.003
            let inset = fit == 1 && match ? (1 - 1 / CGFloat(0.94)) / 2 : 0
            video.frame = box.insetBy(dx: box.width * inset, dy: box.height * inset)
            CATransaction.commit()
        }
    }
}
#endif
