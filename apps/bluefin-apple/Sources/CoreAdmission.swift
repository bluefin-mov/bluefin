import Foundation

/// Keep capacity for visible catalog and artwork while a background index is
/// refreshing. Playback cleanup keeps its separate route through the bridge.
actor CoreAdmission {
    static let shared = CoreAdmission()
    private enum Kind { case foreground, artwork, background }
    private struct Waiter {
        let id: UUID
        let kind: Kind
        let continuation: CheckedContinuation<UUID, Error>
    }
    private var active: [UUID: Kind] = [:]
    private var pending: [Waiter] = []
    private var preferArtwork = false
    var waitingCount: Int { pending.count }

    func acquire(artwork: Bool = false, background: Bool = false) async throws -> UUID {
        let id = UUID()
        let kind: Kind = artwork ? .artwork : background ? .background : .foreground
        return try await withTaskCancellationHandler(operation: {
            try await withCheckedThrowingContinuation { continuation in
                if Task.isCancelled { continuation.resume(throwing: CancellationError()); return }
                if pending.count < 64 || canAdmit(kind) {
                    pending.append(Waiter(id: id, kind: kind, continuation: continuation))
                    drain()
                } else {
                    continuation.resume(throwing: BluefinError.message("Your library is busy. Try again in a moment."))
                }
            }
        }, onCancel: { Task { await self.cancel(id) } })
    }

    private func canAdmit(_ kind: Kind) -> Bool {
        guard active.count < 3 else { return false }
        switch kind {
        case .foreground: return true
        case .artwork: return active.values.filter { $0 == .artwork }.count < 2
        case .background: return active.values.filter { $0 == .background }.count < 1
        }
    }
    private func cancel(_ id: UUID) {
        guard let index = pending.firstIndex(where: { $0.id == id }) else { return }
        pending.remove(at: index).continuation.resume(throwing: CancellationError())
        drain()
    }
    func release(_ id: UUID) {
        guard active.removeValue(forKey: id) != nil else { return }
        drain()
    }
    private func drain() {
        while active.count < 3 {
            // Alternate visible catalog and artwork when both are queued.
            // New arrivals join their class's FIFO instead of bypassing it.
            let preferred: Kind = preferArtwork ? .artwork : .foreground
            let other: Kind = preferArtwork ? .foreground : .artwork
            let next = pending.firstIndex(where: { $0.kind == preferred && canAdmit($0.kind) })
                ?? pending.firstIndex(where: { $0.kind == other && canAdmit($0.kind) })
                ?? pending.firstIndex(where: { $0.kind == .background && canAdmit($0.kind) })
            guard let index = next else { return }
            let request = pending.remove(at: index)
            active[request.id] = request.kind
            if request.kind != .background { preferArtwork = request.kind == .foreground }
            request.continuation.resume(returning: request.id)
        }
    }
}
