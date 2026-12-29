// xcrun swiftc -swift-version 6 -DBLUEFIN_NATIVE_REMOTE ../Sources/NativeRemoteHostInput.swift qa/HostInputTest.swift -o "$TMPDIR/host-input-test"
// Uses only a simulated layout, pointer, permission and event sink.
import Foundation
import CoreGraphics

private typealias Host = NativeRemoteHostInput
private typealias Display = Host.Display
private let left = Display(id: 1, bounds: CGRect(x: -1920, y: -400, width: 1920, height: 1080))
private let mainScreen = Display(id: 2, bounds: CGRect(x: 0, y: 0, width: 1920, height: 1080))
private let inside = CGPoint(x: -1, y: 50)

private final class Simulated: Host.Desktop {
    var allowed = true
    var pointer: CGPoint? = inside
    var layout: [Display]? = [left, mainScreen]
    var events: [Host.Event] = []
    var fail: Host.Event?

    func displays() -> [Display]? { layout }
    func post(_ event: Host.Event) -> Bool {
        precondition(allowed)
        guard fail != event else { return false }
        events.append(event)
        return true
    }

    func open() -> Host? { Host(display: left, content: left.bounds, desktop: self) }
}

@main
struct HostInputTest {
    static func main() {
        geometry()
        wire()
        mouse()
        termination()
        concurrentStop()
        print("HostInputTest passed (simulated)")
    }

    private static func geometry() {
        let d = Simulated()
        d.allowed = false
        precondition(d.open() == nil)
        d.allowed = true
        precondition(Host(display: left, content: mainScreen.bounds, desktop: d) != nil)
        precondition(Host(display: left, content: left.bounds.insetBy(dx: 1, dy: 1), desktop: d) == nil)
        precondition(Host(display: left, content: left.bounds.offsetBy(dx: 1, dy: 0), desktop: d) == nil)
        for invalid in [
            [], [mainScreen], [left, left], [Display(id: 3, bounds: left.bounds)],
            [left, Display(id: 1, bounds: mainScreen.bounds)],
            [left, Display(id: 3, bounds: mainScreen.bounds, mirrored: true)],
            [left, Display(id: 3, bounds: mainScreen.bounds.offsetBy(dx: -1, dy: 0))],
            [left, Display(id: 3, bounds: mainScreen.bounds.offsetBy(dx: 0.5, dy: 0))],
            [left, Display(id: 3, bounds: .zero)]
        ] {
            d.layout = invalid
            precondition(d.open() == nil)
        }
        d.layout = [left, mainScreen]
        let h = d.open()!
        precondition(h.receive(Data([2, 4, 1])))
        d.layout = [left, Display(id: 3, bounds: mainScreen.bounds)]
        precondition(!h.receive(Data([0])))
        precondition(d.events == [.key(0, true), .key(0, false)])
        d.layout = [left, mainScreen]
        precondition(!h.receive(Data([0])))
    }

    private static func wire() {
        for n in UInt8.min...UInt8.max {
            let d = Simulated()
            let h = d.open()!
            let valid = (4...69).contains(n) || (73...82).contains(n) || (224...231).contains(n)
            precondition(h.receive(Data([2, n, 1])) == valid)
            if valid {
                precondition(h.receive(Data([2, n, 0])))
                guard case let .key(code, true) = d.events.first else { preconditionFailure() }
                precondition(d.events == [.key(code, true), .key(code, false)])
            } else { precondition(d.events.isEmpty) }

            d.events.removeAll()
            let wheel = (1...15).contains(n) && n != 8
            precondition(d.open()!.receive(Data([5, n])) == wheel)
            precondition(d.events == (wheel ? [.wheel(8 - Int32(n), inside)] : []))
        }
        let invalid: [[UInt8]] = [
            [], [0, 0], [1, 0], [2, 4], [2, 4, 2], [2, 4, 0], [3, 0, 0], [3, 3, 1],
            [3, 1, 2], [4, 0, 1, 2], [4, 0, 1, 2, 3, 4], [5], [5, 1, 0], [6], [0, 2, 4, 1]
        ]
        for b in invalid {
            let d = Simulated()
            let h = d.open()!
            precondition(!h.receive(Data(b)) && !h.receive(Data([0])) && d.events.isEmpty)
        }
        for conflicting: [UInt8] in [[2, 50, 0], [2, 50, 1], [2, 49, 1]] {
            let d = Simulated()
            let h = d.open()!
            precondition(h.receive(Data([99, 2, 49, 1]).dropFirst()))
            precondition(!h.receive(Data(conflicting)))
            precondition(d.events == [.key(42, true), .key(42, false)])
        }
    }

    private static func mouse() {
        let d = Simulated()
        let h = d.open()!
        let packets: [[UInt8]] = [
            [4, 0, 0, 0, 0], [3, 1, 1], [4, 128, 0, 128, 0], [3, 2, 1],
            [4, 255, 255, 255, 255], [3, 0, 1], [4, 0, 0, 0, 0], [1], [1], [0]
        ]
        for b in packets { precondition(h.receive(Data(b))) }
        precondition(d.events == [
            .mouse(.mouseMoved, left.bounds.origin, .left), .mouse(.otherMouseDown, inside, .center),
            .mouse(.otherMouseDragged, CGPoint(x: -961, y: 139), .center), .mouse(.rightMouseDown, inside, .right),
            .mouse(.rightMouseDragged, CGPoint(x: -1, y: 679), .right), .mouse(.leftMouseDown, inside, .left),
            .mouse(.leftMouseDragged, left.bounds.origin, .left), .mouse(.leftMouseUp, inside, .left),
            .mouse(.otherMouseUp, inside, .center), .mouse(.rightMouseUp, inside, .right)
        ])
        d.events.removeAll()
        for point: CGPoint? in [.zero, CGPoint(x: -1, y: 680), CGPoint(x: CGFloat.nan, y: 0), nil] {
            d.pointer = point
            precondition(!d.open()!.receive(Data([5, 1])))
            precondition(!d.open()!.receive(Data([3, 0, 1])))
            precondition(d.events.isEmpty)
        }
    }

    private static func concurrentStop() {
        for _ in 0..<100 {
            let d = Simulated()
            let h = d.open()!
            precondition(h.receive(Data([2, 4, 1])))
            DispatchQueue.concurrentPerform(iterations: 2) { i in
                if i == 0 { h.stop() } else { _ = h.receive(Data([2, 5, 1])) }
            }
            precondition(!h.receive(Data([0])))
            precondition(d.events == [.key(0, true), .key(0, false)] ||
                         d.events == [.key(0, true), .key(11, true), .key(0, false), .key(11, false)])
        }
    }

    private static func termination() {
        let d = Simulated()
        let h = d.open()!
        precondition(h.receive(Data([2, 225, 1])) && h.receive(Data([3, 2, 1])))
        d.pointer = .zero
        d.fail = .key(56, false)
        h.stop()
        precondition(d.events == [.key(56, true), .mouse(.rightMouseDown, inside, .right),
                                  .mouse(.rightMouseUp, .zero, .right)])
        d.fail = nil
        h.stop()
        h.stop()
        precondition(d.events.count == 4 && d.events.last == .key(56, false))
        precondition(!h.receive(Data([2, 4, 1])))

        d.events.removeAll()
        var active = d.open()
        precondition(active!.receive(Data([2, 4, 1])))
        d.allowed = false
        precondition(!active!.receive(Data([0])))
        precondition(d.events == [.key(0, true)])
        d.allowed = true
        precondition(!active!.receive(Data([0])))
        active = nil
        precondition(d.events == [.key(0, true), .key(0, false)])

        d.events.removeAll()
        let failed = d.open()!
        d.fail = .key(0, true)
        precondition(failed.receive(Data([2, 79, 1])) && !failed.receive(Data([2, 4, 1])))
        precondition(d.events == [.key(124, true), .key(124, false)])
    }
}
