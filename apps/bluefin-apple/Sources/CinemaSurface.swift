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
        #if os(tvOS)
        screen.matchContent()
        #endif
        screen.video.videoGravity = zoom ? .resizeAspectFill : .resizeAspect
    }
    static func dismantleUIView(_ view: Screen, coordinator: ()) {
        #if os(tvOS)
        view.restoreDisplay()
        #endif
        view.video.player = nil
    }

    final class Screen: UIView {
        override class var layerClass: AnyClass { AVPlayerLayer.self }
        var video: AVPlayerLayer { layer as! AVPlayerLayer }
        var owner: CinemaSurface
        #if os(tvOS)
        private var matching: Task<Void, Never>?
        private weak var matchedItem: AVPlayerItem?
        private weak var displayWindow: UIWindow?
        private var applied: AVDisplayCriteria?
        private var previous: AVDisplayCriteria?

        // AVPlayerLayer is not an AVPlayerViewController. Ask the asset for
        // real criteria asynchronously, honoring Match Content on this TV.
        override func didMoveToWindow() {
            super.didMoveToWindow()
            matchContent()
        }

        func matchContent() {
            guard let window, let item = video.player?.currentItem,
                  window.avDisplayManager.isDisplayCriteriaMatchingEnabled else { restoreDisplay(); return }
            guard window !== displayWindow || item !== matchedItem else { return }
            restoreDisplay()
            displayWindow = window
            matchedItem = item
            matching = Task { [weak self, weak window, weak item] in
                guard let item, let criteria = try? await item.asset.load(.preferredDisplayCriteria),
                      !Task.isCancelled, let window, let self, window === self.window,
                      item === self.video.player?.currentItem else { return }
                let manager = window.avDisplayManager
                guard manager.isDisplayCriteriaMatchingEnabled else { return }
                self.previous = manager.preferredDisplayCriteria
                manager.preferredDisplayCriteria = criteria
                self.applied = manager.preferredDisplayCriteria
            }
        }

        func restoreDisplay() {
            matching?.cancel()
            matching = nil
            if let manager = displayWindow?.avDisplayManager, let applied,
               manager.preferredDisplayCriteria === applied {
                manager.preferredDisplayCriteria = previous
            }
            displayWindow = nil
            matchedItem = nil
            previous = nil
            applied = nil
        }
        #endif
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
