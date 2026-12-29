#if BLUEFIN_NATIVE_REMOTE && (os(macOS) || targetEnvironment(macCatalyst))
import CoreGraphics
import Foundation
import ScreenCaptureKit

/// One attended call. The owner must stop on withdrawal of consent or a picker
/// change. Quartz keyboard events go to the system focus, even on another screen.
nonisolated final class NativeRemoteHostInput: @unchecked Sendable {
    struct Display: Equatable {
        let id: CGDirectDisplayID
        let bounds: CGRect
        var mirrored = false

        var valid: Bool {
            let r = bounds
            return id != 0 && !mirrored && r.size.width > 0 && r.size.height > 0 &&
                [r.origin.x, r.origin.y, r.size.width, r.size.height, r.maxX, r.maxY]
                    .allSatisfy { Int32(exactly: $0) != nil }
        }

        func point(_ x: UInt16, _ y: UInt16) -> CGPoint {
            func offset(_ n: UInt16, _ extent: CGFloat) -> CGFloat {
                (CGFloat(n) * (extent - 1) / 65535).rounded(.down)
            }
            return CGPoint(x: bounds.minX + offset(x, bounds.width),
                           y: bounds.minY + offset(y, bounds.height))
        }
    }

    enum Event: Equatable {
        case key(CGKeyCode, Bool)
        case mouse(CGEventType, CGPoint, CGMouseButton)
        case wheel(Int32, CGPoint)
    }

    protocol Desktop {
        var allowed: Bool { get }
        var pointer: CGPoint? { get }
        func displays() -> [Display]?
        func post(_ event: Event) -> Bool
    }

    // Only the picker initializer can supply the real desktop.
    private struct Quartz: Desktop {
        var allowed: Bool { CGPreflightPostEventAccess() }
        var pointer: CGPoint? { CGEvent(source: nil)?.location }

        func displays() -> [Display]? {
            // One extra slot detects truncation.
            var ids = [CGDirectDisplayID](repeating: 0, count: 33)
            var count: UInt32 = 0
            guard CGGetActiveDisplayList(UInt32(ids.count), &ids, &count) == .success,
                  count < ids.count else { return nil }
            return ids.prefix(Int(count)).map {
                Display(id: $0, bounds: CGDisplayBounds($0), mirrored: CGDisplayIsInMirrorSet($0) != 0)
            }
        }

        func post(_ event: Event) -> Bool {
            let native: CGEvent?
            switch event {
            case let .key(code, down):
                native = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)
            case let .mouse(type, point, button):
                native = CGEvent(mouseEventSource: nil, mouseType: type,
                                 mouseCursorPosition: point, mouseButton: button)
            case let .wheel(lines, point):
                native = CGEvent(scrollWheelEvent2Source: nil, units: .line, wheelCount: 1,
                                 wheel1: lines, wheel2: 0, wheel3: 0)
                native?.location = point
            }
            guard let native, allowed else { return false }
            native.post(tap: .cghidEventTap)
            return true // Quartz does not report delivery.
        }
    }

    private let desktop: any Desktop
    private let target: Display
    private let layout: [Display]
    // Serialize validation, posting and ownership changes with synchronous stop.
    private let lock = NSLock()
    private var stopped = false
    private var keys = [UInt8: CGKeyCode]()
    private var buttons = Set<UInt8>()

    @available(macOS 12.3, macCatalyst 18.2, *)
    @MainActor convenience init?(selection: SCContentFilter) {
        #if os(macOS)
        guard #available(macOS 15.2, *) else { return nil }
        #endif
        guard selection.style == .display, selection.includeMenuBar,
              selection.includedWindows.isEmpty, selection.includedApplications.isEmpty,
              selection.includedDisplays.count == 1, let screen = selection.includedDisplays.first else {
            return nil
        }
        self.init(display: Display(id: screen.displayID, bounds: screen.frame),
                  content: selection.contentRect, desktop: Quartz())
    }

    init?(display: Display, content: CGRect, desktop: any Desktop) {
        // Content coordinates may be display-local. Always bind the global
        // frame AND display ID to the same entry in the active layout.
        guard desktop.allowed, display.valid, content.size == display.bounds.size,
              content.origin == .zero || content.origin == display.bounds.origin,
              let layout = desktop.displays(), layout.count <= 32, layout.contains(display) else {
            return nil
        }
        for (index, screen) in layout.enumerated() {
            guard screen.valid, !layout[..<index].contains(where: {
                $0.id == screen.id || !$0.bounds.intersection(screen.bounds).isEmpty
            }) else { return nil }
        }
        self.desktop = desktop
        self.target = display
        self.layout = layout
    }

    deinit { stop() }

    nonisolated func stop() {
        lock.withLock {
            stopped = true
            _ = releaseAll()
        }
    }

    nonisolated func receive(_ bytes: Data) -> Bool {
        lock.withLock {
            guard !stopped else { return false }
            guard (1...5).contains(bytes.count), desktop.allowed, desktop.displays() == layout,
                  apply(Array(bytes)) else {
                stopped = true
                _ = releaseAll()
                return false
            }
            return true
        }
    }

    // Exactly one unprefixed message from desktop/host/src/protocol.rs.
    private func apply(_ b: [UInt8]) -> Bool {
        switch (b[0], b.count) {
        case (0, 1): return true
        case (1, 1): return releaseAll()
        case (2, 3) where b[2] <= 1: return key(b[1], down: b[2] == 1)
        case (3, 3) where b[1] <= 2 && b[2] <= 1: return button(b[1], down: b[2] == 1)
        case (4, 5):
            let point = target.point(UInt16(b[1]) << 8 | UInt16(b[2]), UInt16(b[3]) << 8 | UInt16(b[4]))
            if buttons.contains(0) { return desktop.post(.mouse(.leftMouseDragged, point, .left)) }
            if buttons.contains(2) { return desktop.post(.mouse(.rightMouseDragged, point, .right)) }
            if buttons.contains(1) { return desktop.post(.mouse(.otherMouseDragged, point, .center)) }
            return desktop.post(.mouse(.mouseMoved, point, .left))
        case (5, 2) where (1...15).contains(b[1]) && b[1] != 8:
            guard let point = desktop.pointer, point.x.isFinite, point.y.isFinite,
                  target.bounds.contains(point) else { return false }
            return desktop.post(.wheel(8 - Int32(b[1]), point))
        default: return false
        }
    }

    private func key(_ usage: UInt8, down: Bool) -> Bool {
        guard let code = Self.keycode(usage) else { return false }
        // HID 49 and 50 both map to virtual key 42. Never release one
        // usage on behalf of the other or acquire the same key twice.
        guard down ? !keys.values.contains(code) : keys[usage] == code,
              desktop.post(.key(code, down)) else { return false }
        keys[usage] = down ? code : nil
        return true
    }

    private func button(_ number: UInt8, down: Bool) -> Bool {
        // An owned up must still be possible after the local user moves away.
        guard buttons.contains(number) != down, let point = desktop.pointer,
              point.x.isFinite, point.y.isFinite, !down || target.bounds.contains(point) else { return false }
        let event: Event
        switch number {
        case 0: event = .mouse(down ? .leftMouseDown : .leftMouseUp, point, .left)
        case 1: event = .mouse(down ? .otherMouseDown : .otherMouseUp, point, .center)
        case 2: event = .mouse(down ? .rightMouseDown : .rightMouseUp, point, .right)
        default: return false
        }
        guard desktop.post(event) else { return false }
        if down { buttons.insert(number) } else { buttons.remove(number) }
        return true
    }

    // No new input after failure. Keep failed releases for stop/deinit to
    // retry, and never try to override a withdrawn OS grant.
    private func releaseAll() -> Bool {
        guard !buttons.isEmpty || !keys.isEmpty else { return true }
        guard desktop.allowed else { return false }
        for n in buttons.sorted() { _ = button(n, down: false) }
        for usage in keys.keys.sorted() { _ = key(usage, down: false) }
        return buttons.isEmpty && keys.isEmpty
    }

    // Same physical USB usages as the desktop Mac host. No raw OS keycodes.
    private static let keyboard: [CGKeyCode] = [
        0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6,
        18, 19, 20, 21, 23, 22, 26, 28, 25, 29,
        36, 53, 51, 48, 49, 27, 24, 33, 30, 42, 42, 41, 39, 50, 43, 47, 44, 57,
        122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111
    ]
    private static let navigation: [CGKeyCode] = [114, 115, 116, 117, 119, 121, 124, 123, 125, 126]
    private static let modifiers: [CGKeyCode] = [59, 56, 58, 55, 62, 60, 61, 54]

    private static func keycode(_ usage: UInt8) -> CGKeyCode? {
        switch usage {
        case 4...69: return keyboard[Int(usage) - 4]
        case 73...82: return navigation[Int(usage) - 73]
        case 224...231: return modifiers[Int(usage) - 224]
        default: return nil
        }
    }
}
#endif
