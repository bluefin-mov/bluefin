import Foundation
import SwiftUI

enum PlayerJumpDirection: String {
    case backward, forward
    static let backwardKey = "bluefin.playback.jump-back-seconds"
    static let forwardKey = "bluefin.playback.jump-forward-seconds"
    init?(control: String) {
        switch control { case "rewind": self = .backward; case "forward": self = .forward; default: return nil }
    }
    var title: String { self == .backward ? "Jump back" : "Jump forward" }
}
enum PlayerJumpDuration {
    /// No preset list or arbitrary duration ceiling. The player clock must
    /// still be able to represent the entered whole number as a finite value.
    static func normalized(_ input: String) -> String? {
        let value = input.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !value.isEmpty, value.utf8.allSatisfy({ (48...57).contains($0) }) else { return nil }
        let digits = String(value.drop(while: { $0 == "0" }))
        guard let seconds = Double(digits), seconds.isFinite, seconds > 0 else { return nil }
        return digits
    }
    static func seconds(_ value: String) -> Double { normalized(value).flatMap(Double.init) ?? 10 }
}
/// A Select press either jumps or edits. Releasing a hold never does both.
struct PlayerJumpPress {
    private var active: (id: UUID, direction: PlayerJumpDirection, edited: Bool)?
    mutating func begin(_ direction: PlayerJumpDirection) -> UUID {
        let id = UUID(); active = (id, direction, false); return id
    }
    mutating func hold(_ id: UUID) -> PlayerJumpDirection? {
        guard var press = active, press.id == id, !press.edited else { return nil }
        press.edited = true; active = press; return press.direction
    }
    var pending: Bool { active != nil }
    mutating func end(cancelled: Bool) -> PlayerJumpDirection? {
        defer { active = nil }
        guard let press = active, !cancelled, !press.edited else { return nil }
        return press.direction
    }
}
struct PlayerJumpEditor: ViewModifier {
    @Binding var direction: PlayerJumpDirection?
    @Binding var draft: String
    @Binding var backward: String
    @Binding var forward: String
    func body(content: Content) -> some View {
        content.alert(direction?.title ?? "Jump duration", isPresented: Binding(
            get: { direction != nil }, set: { if !$0 { direction = nil } })) {
            TextField("Seconds", text: $draft)
                #if os(iOS)
                .keyboardType(.numberPad)
                #endif
            Button("Cancel", role: .cancel) { direction = nil }
            Button("Save") {
                guard let selected = direction, let value = PlayerJumpDuration.normalized(draft) else { return }
                if selected == .backward { backward = value } else { forward = value }
                direction = nil
            }.disabled(PlayerJumpDuration.normalized(draft) == nil)
        } message: { Text("Enter a positive whole number of seconds.") }
    }
}

/// The same exclusive gesture serves native touch, keyboard activation and
/// SwiftUI remote buttons. Accessibility also exposes the duration editor.
struct PlayerJumpButton<Label: View>: View {
    let tap: () -> Void
    let edit: () -> Void
    @ViewBuilder let label: () -> Label
    var body: some View {
        Button(action: tap, label: label)
            .highPriorityGesture(LongPressGesture(minimumDuration: 0.55).exclusively(before: TapGesture()).onEnded { value in
                switch value {
                case .first(true): edit()
                case .second: tap()
                default: break
                }
            })
            .accessibilityAction(named: Text("Set jump duration"), edit)
    }
}
