#if os(iOS) || os(tvOS)
import AVKit
import SwiftUI

/// Full screen consumes the same player as the Metal room. There is no
/// decoder copy, network handoff, or replay of the session's start event.
struct CinemaSurface: UIViewRepresentable {
    let player: AVPlayer
    let zoom: Bool
    let capture: Bool
    let press: (UIPress.PressType, Bool, Bool) -> Void
    let tap: () -> Void

    func makeUIView(context: Context) -> Screen { Screen(self) }
    func updateUIView(_ screen: Screen, context: Context) {
        screen.owner = self
        screen.video.player = player
        screen.video.videoGravity = zoom ? .resizeAspectFill : .resizeAspect
    }
    static func dismantleUIView(_ view: Screen, coordinator: ()) { view.video.player = nil }

    final class Screen: UIView {
        override class var layerClass: AnyClass { AVPlayerLayer.self }
        var video: AVPlayerLayer { layer as! AVPlayerLayer }
        var owner: CinemaSurface
        init(_ owner: CinemaSurface) {
            self.owner = owner
            super.init(frame: .zero)
            #if os(tvOS)
            for direction in [UISwipeGestureRecognizer.Direction.left, .right, .up, .down] {
                let swipe = UISwipeGestureRecognizer(target: self, action: #selector(moved))
                swipe.direction = direction
                swipe.allowedTouchTypes = [NSNumber(value: UITouch.TouchType.indirect.rawValue)]
                addGestureRecognizer(swipe)
            }
            #else
            addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapped)))
            #endif
        }
        required init?(coder: NSCoder) { nil }
        #if os(tvOS)
        override var canBecomeFocused: Bool { owner.capture }
        @objc private func moved(_ swipe: UISwipeGestureRecognizer) {
            guard owner.capture else { return }
            switch swipe.direction {
            case .left: owner.press(.leftArrow, true, false)
            case .right: owner.press(.rightArrow, true, false)
            case .up: owner.press(.upArrow, true, false)
            default: owner.press(.downArrow, true, false)
            }
        }
        private func route(_ keys: Set<UIPress>, down: Bool, cancelled: Bool = false) -> Set<UIPress> {
            keys.filter { key in
                guard owner.capture, [.select, .playPause, .leftArrow, .rightArrow, .upArrow, .downArrow].contains(key.type)
                    else { return true }
                owner.press(key.type, down, cancelled)
                return false
            }
        }
        override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
            let others = route(presses, down: true)
            if !others.isEmpty { super.pressesBegan(others, with: event) }
        }
        override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
            let others = route(presses, down: false)
            if !others.isEmpty { super.pressesEnded(others, with: event) }
        }
        override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
            let others = route(presses, down: false, cancelled: true)
            if !others.isEmpty { super.pressesCancelled(others, with: event) }
        }
        #else
        @objc private func tapped() { owner.tap() }
        #endif
    }
}
#endif
