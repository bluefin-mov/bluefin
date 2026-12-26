#if (os(iOS) || os(tvOS)) && (BLUEFIN_GPUI_FIRST || BLUEFIN_GPUI_TV || BLUEFIN_ROOMS)
import AVFoundation
import Metal
import SwiftUI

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
    var brightness = 100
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
    var fit = 0
    var reduced = false
    var returning = false
}

/// The decoder and its clock stay on the same AVPlayerItem. Only a Metal
/// texture crosses to the Rust renderer. A busy GPU drops stale display
/// callbacks instead of queuing frames or blocking navigation.
private final class RoomRenderer: @unchecked Sendable {
    private let work = DispatchQueue(label: "mov.bluefin.room", qos: .userInteractive)
    private var renderer: UnsafeMutableRawPointer?
    private var cache: CVMetalTextureCache?
    private let layer: CAMetalLayer
    private var attempted = false

    private static let pressure = DispatchSource.makeMemoryPressureSource(eventMask: [.warning, .critical], queue: .global(qos: .utility))
    private static let observePressure: Void = {
        pressure.setEventHandler { bluefin_room_trim() }
        pressure.resume()
    }()
    init(_ layer: CAMetalLayer) {
        self.layer = layer
        _ = Self.observePressure
    }
    func stop() {
        work.async { [self] in
            if let renderer { bluefin_room_destroy(renderer) }
            renderer = nil
            cache = nil
        }
    }

    func seatHit(_ u: Float, _ v: Float, done: @escaping @MainActor (Bool) -> Void) {
        work.async { [self] in
            let hit = renderer.map { bluefin_room_seat_hit($0, u, v) } ?? false
            DispatchQueue.main.async { done(hit) }
        }
    }

    func submit(_ params: BluefinRoomFrame, buffer: CVPixelBuffer?, done: @escaping @MainActor (Bool) -> Void) {
        work.async { [self] in
            let success = autoreleasepool { () -> Bool in
                if !attempted {
                    attempted = true
                    guard let url = Bundle.main.url(forResource: "furnishings", withExtension: "bin",
                        subdirectory: "GPUIWeb/dist") ?? Bundle.main.url(forResource: "furnishings", withExtension: "bin"),
                        let device = layer.device,
                        CVMetalTextureCacheCreate(nil, nil, device, nil, &cache) == kCVReturnSuccess else { return false }
                    renderer = bluefin_room_create(Unmanaged.passUnretained(layer).toOpaque(),
                        url.deletingLastPathComponent().path, TimeZone.current.identifier)
                }
                guard let renderer, let cache else { return false }
                var frame = params
                guard let buffer else { return bluefin_room_draw(renderer, &frame, nil, nil) }
                var image: CVMetalTexture?
                guard CVPixelBufferGetPixelFormatType(buffer) == kCVPixelFormatType_32BGRA,
                      CVMetalTextureCacheCreateTextureFromImage(nil, cache, buffer, nil, .bgra8Unorm,
                        Int(frame.video_w), Int(frame.video_h), 0, &image) == kCVReturnSuccess,
                      let image, let texture = CVMetalTextureGetTexture(image) else { return false }
                return withExtendedLifetime((image, texture)) {
                    bluefin_room_draw(renderer, &frame, Unmanaged.passUnretained(texture as AnyObject).toOpaque(),
                        Unmanaged.passUnretained(image).toOpaque())
                }
            }
            DispatchQueue.main.async { done(success) }
        }
    }
}

struct RoomSurface: UIViewRepresentable {
    let player: AVPlayer
    let settings: RoomSettings
    let episode: Bool
    let ready: (Bool) -> Void
    let pan: (Float, Float, Float) -> Void
    let menuOpen: Bool
    let pinch: (Float) -> Void
    let tap: (Bool) -> Void
    let press: (UIPress.PressType, Bool, Bool) -> Void
    let capture: Bool
    var seeking: () -> Bool = { false }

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
        private var busy = false
        private var size: (UInt32, UInt32) = (0, 0)
        private var displaySize: CGSize = .zero
        private var status: Bool?
        private var failures = 0
        var refineAfter: CFTimeInterval?
        var cameraChanged = false
        private var shutdown = 0.0
        private var powerTime = 0.0
        private var lastChange = 0.0
        private var currentKind = -1
        private var firstPlaying: CFTimeInterval?
        private var lastSecond = -1
        override class var layerClass: AnyClass { CAMetalLayer.self }
        override func layoutSubviews() { super.layoutSubviews(); dirty = true }
        override func didMoveToWindow() {
            super.didMoveToWindow()
            clock?.isPaused = window == nil
            dirty = true
        }
        init(_ owner: RoomSurface) {
            self.owner = owner
            super.init(frame: .zero)
            let metal = layer as! CAMetalLayer
            metal.device = MTLCreateSystemDefaultDevice()
            metal.pixelFormat = .bgra8Unorm
            metal.isOpaque = true
            renderer = RoomRenderer(metal)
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
            if let output { item?.remove(output) }
            output = nil
            renderer.stop()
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
                owner.tap(false)
                return
            }
            let point = input.location(in: self)
            let kind = owner.settings.kind
            renderer.seatHit(Float(point.x / bounds.width), Float(point.y / bounds.height)) { [weak self] hit in
                guard let self, self.owner.settings.kind == kind else { return }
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
        var hasPresentedFrame: Bool { status == true && size.0 > 0 }
        private func report(_ ok: Bool) {
            if status != ok { status = ok; owner.ready(ok) }
        }
        @objc private func displayFrame(_ link: CADisplayLink) {
            guard !busy, !owner.seeking(), window != nil, bounds.width > 0, bounds.height > 0,
                  UIApplication.shared.applicationState == .active,
                  let native = owner.player.currentItem else { return }
            if item !== native {
                if let output { item?.remove(output) }
                item = native
                firstPlaying = nil
                size = (0, 0)
                displaySize = .zero
                let stream = AVPlayerItemVideoOutput(pixelBufferAttributes: [
                    kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
                    kCVPixelBufferMetalCompatibilityKey as String: true,
                    kCVPixelBufferIOSurfacePropertiesKey as String: [:] as [String:Any]
                ])
                native.add(stream)
                output = stream
                dirty = true
            }
            guard let output else { return }
            let time = output.itemTime(forHostTime: link.targetTimestamp)
            var presented = CMTime.invalid
            var buffer = output.hasNewPixelBuffer(forItemTime: time) ?
                output.copyPixelBuffer(forItemTime: time, itemTimeForDisplay: &presented) : nil
            // Keep the previous texture while the decoder flushes pre-seek frames.
            if presented.isNumeric && abs(presented.seconds - time.seconds) > 0.25 { buffer = nil }
            if let buffer {
                size = (UInt32(CVPixelBufferGetWidth(buffer)), UInt32(CVPixelBufferGetHeight(buffer)))
                displaySize = CVImageBufferGetDisplaySize(buffer)
            }
            if size.0 == 0 {
                if owner.player.timeControlStatus == .playing {
                    if let firstPlaying {
                        if link.timestamp - firstPlaying > 3 { report(false) }
                    } else { firstPlaying = link.timestamp }
                }
                return
            }
            let options = owner.settings
            if currentKind != options.kind { currentKind = options.kind; lastChange = link.timestamp }
            let animate = !options.reduced && link.timestamp - lastChange < 2.4
            let tick = options.kind == 10 && lastSecond != Int(link.timestamp)
            // A paused decoder won't deliver another picture to restore full detail.
            if cameraChanged {
                cameraChanged = false
                refineAfter = link.timestamp + 0.25
            } else if let refineAfter, link.timestamp >= refineAfter {
                self.refineAfter = nil
                dirty = true
            }
            let target = options.powerOff ? 1.0 : 0.0
            if shutdown != target {
                let step = options.reduced ? 1.0 : min(0.06, max(0, link.timestamp - powerTime)) / 0.36
                shutdown = target == 1 ? min(1, shutdown + step) : max(0, shutdown - step)
                dirty = true
            }
            powerTime = link.timestamp
            guard buffer != nil || dirty || animate || tick else { return }
            lastSecond = Int(link.timestamp)
            dirty = false
            let scale = window?.screen.scale ?? 1
            var f = BluefinRoomFrame()
            f.time = link.timestamp
            f.utc = Date().timeIntervalSince1970
            f.offset = Int32(TimeZone.current.secondsFromGMT()/60)
            f.seconds = time.seconds.isFinite ? time.seconds : 0
            f.duration = native.duration.seconds
            f.width = UInt32((bounds.width * scale).rounded())
            f.height = UInt32((bounds.height * scale).rounded())
            (f.video_w, f.video_h) = size
            // SD transfers can share the exact same buffer dimensions
            // while representing either a 4:3 or an anamorphic 16:9 image.
            let presentation = native.presentationSize
            let picture = presentation.width > 0 && presentation.height > 0 ? presentation : displaySize
            if picture.width > 0 && picture.height > 0 {
                f.display_aspect = Float(picture.width / picture.height)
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
            if f.seconds >= f.duration && f.duration > 0 { f.flags |= 16 }
            if owner.episode { f.flags |= 32 }
            if options.walking { f.flags |= 64 }
            if options.autoWhite { f.flags |= 128 }
            if options.rear { f.flags |= 1024 }
            if options.returning { f.flags |= 2048 }
            if options.receiver { f.flags |= 4096 }
            busy = true
            renderer.submit(f, buffer: buffer) { [weak self] success in
                guard let self, clock != nil else { return }
                busy = false
                guard owner.settings.kind == options.kind, item === native else { dirty = true; return }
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
    func makeUIView(context: Context) -> Seat { Seat() }
    func updateUIView(_ seat: Seat, context: Context) {
        seat.video.player = player
        seat.kind = kind
        seat.enlarged = enlarged
        seat.setNeedsLayout()
    }
    static func dismantleUIView(_ view: Seat, coordinator: ()) { view.video.player = nil }

    final class Seat: UIView {
        let video = AVPlayerLayer()
        private let photo = UIImageView()
        var kind = 0
        var enlarged = false
        private var loaded = ""
        override init(frame: CGRect) {
            super.init(frame: frame)
            clipsToBounds = true
            backgroundColor = .black
            addSubview(photo)
            video.backgroundColor = UIColor.black.cgColor
            video.masksToBounds = true
            video.videoGravity = .resizeAspect
            layer.addSublayer(video)
        }
        required init?(coder: NSCoder) { nil }
        override func layoutSubviews() {
            super.layoutSubviews()
            let name = (bounds.width < bounds.height * 0.85 ? "upright-" : "seat-") + String(kind)
            if loaded != name {
                loaded = name
                let url = Bundle.main.url(forResource: name, withExtension: "webp", subdirectory: "GPUIWeb/dist") ??
                    Bundle.main.url(forResource: name, withExtension: "webp")
                photo.image = url.flatMap { UIImage(contentsOfFile: $0.path) }
            }
            let r = bluefin_room_seat(UInt32(kind), Float(bounds.width), Float(bounds.height), enlarged)
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            photo.frame = CGRect(x: CGFloat(r.left), y: CGFloat(r.top), width: CGFloat(r.width), height: CGFloat(r.height))
            video.frame = photo.image == nil ? bounds :
                CGRect(x: CGFloat(r.x), y: CGFloat(r.y), width: CGFloat(r.w), height: CGFloat(r.h))
            video.cornerRadius = kind == 0 ? video.bounds.height * 0.09 : 0
            CATransaction.commit()
        }
    }
}
#endif
