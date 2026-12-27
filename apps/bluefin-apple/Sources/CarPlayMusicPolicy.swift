import Foundation

/// An index represents a particular occurrence in the displayed queue, including
/// duplicates. A stale CarPlay list cannot act on a different live queue.
enum CarPlayQueueSelection {
    static func index<ID: Equatable>(snapshot: [ID], current: [ID], selected: Int) -> Int? {
        guard snapshot.indices.contains(selected), snapshot == current else { return nil }
        return selected
    }
}
