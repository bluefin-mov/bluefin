import Foundation

/// An installation owns saved connection work. A screen only observes it.
/// Suspending the process pauses this task; the same saved key resumes at startup.
@MainActor final class BluefinConnectRecovery {
    typealias Wait = @MainActor (UInt64) async throws -> Void

    private let wait: Wait
    private var task: Task<Void, Never>?
    private var key: String?
    private var generation: UUID?
    var isRunning: Bool { task != nil }

    init(wait: @escaping Wait = { try await Task.sleep(nanoseconds: $0 * 1_000_000_000) }) {
        self.wait = wait
    }

    func resume(_ next: String, advance: @escaping @MainActor () async throws -> Bool,
                failed: @escaping @MainActor (Error) -> Void = { _ in }) {
        if key == next, task != nil { return }
        task?.cancel()
        let token = UUID()
        key = next
        generation = token
        task = Task { [weak self] in
            guard let self else { return }
            defer {
                if self.generation == token {
                    self.task = nil; self.key = nil; self.generation = nil
                }
            }
            let delays: [UInt64] = [1, 2, 4, 8, 15, 30]
            var retry = 0
            while self.generation == token, !Task.isCancelled {
                do {
                    let pending = try await advance()
                    guard self.generation == token, !Task.isCancelled, pending else { return }
                    retry = 0
                } catch is CancellationError { return }
                catch {
                    guard self.generation == token, !Task.isCancelled else { return }
                    failed(error)
                    retry = min(retry + 1, delays.count - 1)
                }
                do { try await self.wait(delays[retry]) }
                catch { return }
            }
        }
    }

    func cancel() {
        generation = nil; key = nil
        task?.cancel(); task = nil
    }
}
