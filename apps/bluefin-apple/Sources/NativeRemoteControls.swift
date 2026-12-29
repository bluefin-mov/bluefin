#if BLUEFIN_NATIVE_REMOTE && os(iOS)
import AVFoundation
import GameController
import UIKit

/// Install only for a granted control session, over the full video layer.
/// The transport owns framing. A rejected write ends this surface's grant.
@MainActor
final class NativeRemoteControls: UIView {
    var send: (([UInt8]) -> Bool)? {
        willSet { if newValue == nil { releaseInputs() } }
    }
    var videoSize: CGSize = .zero {
        didSet { if videoSize != oldValue { releaseInputs() } }
    }

    private var retired = false
    private var timer: Timer?
    private var keyboard = Set<UInt8>()
    private var gamepad = Set<UInt8>()
    private var heldKeys = Set<UInt8>()
    private var controllers = [GCController: NativeRemotePad]()
    private var button: UInt8?
    private var mouse: UITouch?
    private var pendingMotion: [UInt8]?
    private var lastMotion: [UInt8]?
    private var scrollDistance: CGFloat = 0

    override init(frame: CGRect = .zero) {
        super.init(frame: frame)
        isMultipleTouchEnabled = true
        let direct = [UITouch.TouchType.direct, .pencil].map { NSNumber(value: $0.rawValue) }
        for count in 1...2 {
            let tap = UITapGestureRecognizer(target: self, action: #selector(tapped))
            tap.numberOfTouchesRequired = count
            tap.allowedTouchTypes = direct
            tap.allowedPressTypes = []
            addGestureRecognizer(tap)
        }
        let drag = UIPanGestureRecognizer(target: self, action: #selector(dragged))
        drag.maximumNumberOfTouches = 1
        drag.allowedTouchTypes = direct
        addGestureRecognizer(drag)

        let scroll = UIPanGestureRecognizer(target: self, action: #selector(scrolled))
        scroll.minimumNumberOfTouches = 2
        scroll.maximumNumberOfTouches = 2
        scroll.allowedTouchTypes = direct
        addGestureRecognizer(scroll)

        // A mouse wheel or trackpad scroll has no direct touches. Keep it
        // independent of the two-finger pan and of physical button drags.
        let wheel = UIPanGestureRecognizer(target: self, action: #selector(scrolled))
        wheel.allowedTouchTypes = []
        wheel.allowedScrollTypesMask = .all
        addGestureRecognizer(wheel)
        addGestureRecognizer(UIHoverGestureRecognizer(target: self, action: #selector(hovered)))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override var canBecomeFirstResponder: Bool { !retired }

    private func stopSampling() {
        timer?.invalidate()
        timer = nil
        let center = NotificationCenter.default
        center.removeObserver(self, name: UIWindow.didResignKeyNotification, object: nil)
        center.removeObserver(self, name: UIScene.willDeactivateNotification, object: nil)
        releaseInputs()
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        stopSampling()
        guard !retired, let window else { return }
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(lostFocus),
                           name: UIWindow.didResignKeyNotification, object: window)
        center.addObserver(self, selector: #selector(lostFocus),
                           name: UIScene.willDeactivateNotification, object: window.windowScene)
        becomeFirstResponder()
        // One sample per tick for motion, wheel and gamepads. No device handlers
        // are installed or replaced, even if controllers change during a call.
        // Keep pointer and gamepad polling independent of video cadence.
        let timer = Timer(timeInterval: 1.0 / 120, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.sample() }
        }
        self.timer = timer
        RunLoop.main.add(timer, forMode: .common)
    }

    override func resignFirstResponder() -> Bool {
        let resigned = super.resignFirstResponder()
        if resigned { releaseInputs() }
        return resigned
    }

    func retire() {
        guard !retired else { return }
        retired = true
        stopSampling()
        send = nil
        _ = resignFirstResponder()
        isUserInteractionEnabled = false
    }

    @objc private func lostFocus(_ notification: Notification) { releaseInputs() }

    private func releaseInputs() {
        let held = !heldKeys.isEmpty || button != nil
        heldKeys.removeAll()
        keyboard.removeAll()
        gamepad.removeAll()
        controllers.removeAll()
        button = nil
        mouse = nil
        pendingMotion = nil
        lastMotion = nil
        scrollDistance = 0
        if held, send?([1]) != true { retire() }
    }

    private var active: Bool {
        guard !retired, send != nil, isFirstResponder, let window, window.isKeyWindow,
              window.windowScene?.activationState == .foregroundActive, picture != nil else { return false }
        var view: UIView? = self
        while let current = view {
            guard current.isUserInteractionEnabled, !current.isHidden, current.alpha > 0.01 else { return false }
            view = current.superview
        }
        return true
    }

    @discardableResult
    private func emit(_ bytes: [UInt8]) -> Bool {
        guard active else { releaseInputs(); return false }
        guard send?(bytes) == true else { retire(); return false }
        return !retired
    }

    // The canvas uses AVLayerVideoGravity.resizeAspect. Ignore the bars on
    // entry, but clamp an existing drag to the nearest edge until button up.
    private var picture: CGRect? {
        guard videoSize.width.isFinite, videoSize.height.isFinite,
              videoSize.width > 0, videoSize.height > 0, !bounds.isEmpty else { return nil }
        return AVMakeRect(aspectRatio: videoSize, insideRect: bounds)
    }

    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        !retired && picture?.contains(point) == true
    }

    private func motion(_ point: CGPoint, clamped: Bool = false) -> [UInt8]? {
        guard let rect = picture, clamped || rect.contains(point) else { return nil }
        let x = (point.x - rect.minX) / rect.width
        let y = (point.y - rect.minY) / rect.height
        guard x.isFinite, y.isFinite else { return nil }
        let a = UInt16((min(1, max(0, x)) * 65535).rounded())
        let b = UInt16((min(1, max(0, y)) * 65535).rounded())
        return [4, UInt8(a >> 8), UInt8(truncatingIfNeeded: a), UInt8(b >> 8), UInt8(truncatingIfNeeded: b)]
    }

    private func flushMotion() -> Bool {
        guard let packet = pendingMotion else { return true }
        pendingMotion = nil
        guard packet != lastMotion else { return true }
        guard emit(packet) else { return false }
        lastMotion = packet
        return true
    }

    private func down(_ number: UInt8, at point: CGPoint) {
        guard button == nil, let packet = motion(point) else { return }
        if !isFirstResponder { becomeFirstResponder() }
        guard active else { return }
        scrollDistance = 0
        // The host may have moved its own cursor since our last hover.
        lastMotion = nil
        pendingMotion = packet
        guard flushMotion() else { return }
        button = number
        emit([3, number, 1])
    }

    private func up(at point: CGPoint) {
        guard let button else { return }
        pendingMotion = motion(point, clamped: true)
        guard flushMotion(), emit([3, button, 0]) else { return }
        self.button = nil
        mouse = nil
    }

    @objc private func tapped(_ tap: UITapGestureRecognizer) {
        guard tap.state == .ended, button == nil else { return }
        let point = tap.location(in: self)
        down(tap.numberOfTouchesRequired == 1 ? 0 : 2, at: point)
        up(at: point)
    }

    @objc private func dragged(_ drag: UIPanGestureRecognizer) {
        guard mouse == nil else { return }
        let point = drag.location(in: self)
        switch drag.state {
        case .began:
            let delta = drag.translation(in: self)
            down(0, at: CGPoint(x: point.x - delta.x, y: point.y - delta.y))
            if button != nil { pendingMotion = motion(point, clamped: true) }
        case .changed:
            if button != nil { pendingMotion = motion(point, clamped: true) }
        case .ended: up(at: point)
        case .cancelled, .failed: releaseInputs()
        default: break
        }
    }

    @objc private func hovered(_ hover: UIHoverGestureRecognizer) {
        guard active, button == nil else { return }
        pendingMotion = hover.state == .ended || hover.state == .cancelled
            ? nil : motion(hover.location(in: self))
    }

    @objc private func scrolled(_ pan: UIPanGestureRecognizer) {
        guard active, button == nil else { return }
        guard pan.state != .cancelled, pan.state != .failed,
              let packet = motion(pan.location(in: self)) else {
            pendingMotion = nil
            scrollDistance = 0
            return
        }
        if pan.state == .began { scrollDistance = 0 }
        pendingMotion = packet
        let delta = pan.translation(in: self).y
        pan.setTranslation(.zero, in: self)
        if delta.isFinite { scrollDistance -= delta }
        if pan.state == .ended { flushScroll(final: true) }
    }

    private func flushScroll(final: Bool) {
        let amount = min(7, max(-7, scrollDistance / 32))
        var steps = Int(amount)
        if final && steps == 0 && abs(scrollDistance) >= 4 { steps = scrollDistance > 0 ? 1 : -1 }
        scrollDistance = final || abs(steps) == 7 ? 0 : scrollDistance - CGFloat(steps * 32)
        if steps != 0, flushMotion() { emit([5, UInt8(8 + steps)]) }
    }

    // UIKit delivers physical mouse/trackpad clicks independently of direct
    // touch recognizers. The protocol uses DOM button order (left, middle, right).
    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard button == nil, let touch = touches.first(where: { $0.type == .indirectPointer }) else { return }
        let mask = event?.buttonMask ?? []
        let number: UInt8
        if mask.contains(.secondary) { number = 2 }
        else if mask.contains(UIEvent.ButtonMask(rawValue: 4)) { number = 1 }
        else if mask.isEmpty || mask.contains(.primary) { number = 0 }
        else { return }
        down(number, at: touch.location(in: self))
        if button != nil { mouse = touch }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let mouse, touches.contains(mouse) else { return }
        pendingMotion = motion(mouse.location(in: self), clamped: true)
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        if let mouse, touches.contains(mouse) { up(at: mouse.location(in: self)) }
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        if let mouse, touches.contains(mouse) { releaseInputs() }
    }

    // Only physical HID usages admitted by desktop/host/src/protocol.rs.
    private func usage(_ press: UIPress) -> UInt8? {
        guard let code = press.key?.keyCode.rawValue, let id = UInt8(exactly: code) else { return nil }
        switch id {
        case 4...69, 73...82, 224...231: return id
        default: return nil
        }
    }

    // Modifier usages sort above ordinary keys. Apply them first on press
    // and last on release. Keep ownership through each write, including a
    // partially accepted chord, so a failure can still send release-all.
    private func syncKeys() {
        let wanted = keyboard.union(gamepad)
        for id in heldKeys.subtracting(wanted).sorted() {
            guard emit([2, id, 0]) else { return }
            heldKeys.remove(id)
        }
        for id in wanted.subtracting(heldKeys).sorted(by: >) {
            heldKeys.insert(id)
            guard emit([2, id, 1]) else { return }
        }
    }

    private func handle(_ presses: Set<UIPress>, down: Bool) -> Set<UIPress> {
        guard active else { releaseInputs(); return presses }
        var unhandled = Set<UIPress>()
        for press in presses {
            guard let id = usage(press) else { unhandled.insert(press); continue }
            if down { keyboard.insert(id) } else { keyboard.remove(id) }
        }
        syncKeys()
        return unhandled
    }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let rest = handle(presses, down: true)
        if !rest.isEmpty { super.pressesBegan(rest, with: event) }
    }

    override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let rest = handle(presses, down: false)
        if !rest.isEmpty { super.pressesEnded(rest, with: event) }
    }

    override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        releaseInputs()
        super.pressesCancelled(presses, with: event)
    }

    private func sample() {
        guard active else { releaseInputs(); return }
        guard flushMotion() else { return }
        flushScroll(final: false)

        guard active else { releaseInputs(); return }
        // Keep focus and attachment history per controller. No press may
        // leak into a new grant because another controller was already idle.
        let attached = GCController.controllers()
        for controller in controllers.keys where !attached.contains(where: { $0 === controller }) {
            controllers.removeValue(forKey: controller)
        }
        var current = Set<UInt8>()
        for controller in attached {
            guard let pad = controller.extendedGamepad else {
                controllers.removeValue(forKey: controller)
                continue
            }
            var buttons = Set<UInt8>()
            if pad.dpad.right.isPressed { buttons.insert(79) }
            if pad.dpad.left.isPressed { buttons.insert(80) }
            if pad.dpad.down.isPressed { buttons.insert(81) }
            if pad.dpad.up.isPressed { buttons.insert(82) }
            if pad.buttonA.isPressed { buttons.insert(44) }
            if pad.buttonB.isPressed { buttons.insert(41) }
            if pad.buttonX.isPressed { buttons.insert(27) }
            if pad.buttonY.isPressed { buttons.insert(28) }
            if pad.leftShoulder.isPressed { buttons.insert(20) }
            if pad.rightShoulder.isPressed { buttons.insert(8) }
            if pad.buttonMenu.isPressed { buttons.insert(40) }
            current.formUnion(controllers[controller, default: NativeRemotePad()].sample(
                buttons: buttons, x: pad.leftThumbstick.xAxis.value, y: pad.leftThumbstick.yAxis.value))
        }
        guard current != gamepad else { return }
        gamepad = current
        syncKeys()
    }
}
#endif

#if BLUEFIN_NATIVE_REMOTE && (os(iOS) || os(macOS))
/// Translate a single extended controller into the existing keyboard grant.
/// GameController reports positive Y upwards. The D-pad wins on its axis.
/// A newly attached or refocused stick must enter neutral before it can move.
struct NativeRemotePad {
    private var suppressed: Set<UInt8>?
    private var centered = false
    private var arrows: UInt8 = 0

    mutating func sample(buttons: Set<UInt8>, x: Float, y: Float) -> Set<UInt8> {
        guard x.isFinite, y.isFinite, abs(x) <= 1, abs(y) <= 1 else {
            self = Self()
            return []
        }
        let ignored = suppressed?.intersection(buttons) ?? buttons
        suppressed = ignored
        var result = buttons.subtracting(ignored)
        if !centered {
            centered = abs(x) < 0.30 && abs(y) < 0.30
            return result
        }
        // Match the Android stick thresholds. Never mix a digital direction
        // and its opposite from the same controller.
        let old = arrows
        arrows = 0
        if !buttons.contains(79) && !buttons.contains(80) {
            if x >= (old & 1 != 0 ? 0.35 : 0.55) { arrows |= 1; result.insert(79) }
            if -x >= (old & 2 != 0 ? 0.35 : 0.55) { arrows |= 2; result.insert(80) }
        }
        if !buttons.contains(81) && !buttons.contains(82) {
            if -y >= (old & 4 != 0 ? 0.35 : 0.55) { arrows |= 4; result.insert(81) }
            if y >= (old & 8 != 0 ? 0.35 : 0.55) { arrows |= 8; result.insert(82) }
        }
        return result
    }
}
#endif
