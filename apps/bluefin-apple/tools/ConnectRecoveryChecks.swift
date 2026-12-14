import Foundation

@main struct ConnectRecoveryChecks {
    enum Failure: Error { case network }
    @MainActor static func main() async throws {
        // A transport failure cannot end saved work when no Connect view exists.
        var attempts = 0
        var failures = 0
        var waits: [UInt64] = []
        let recovery = BluefinConnectRecovery(wait: { seconds in
            waits.append(seconds)
            await Task.yield()
        })
        recovery.resume("saved-request", advance: {
            attempts += 1
            if attempts == 1 { throw Failure.network }
            return attempts < 250
        }, failed: { _ in failures += 1 })
        for _ in 0..<2_000 {
            if !recovery.isRunning { break }
            await Task.yield()
        }
        precondition(attempts == 250, "Saved connection stopped before completing.")
        precondition(failures == 1, "Transient failure was not reported exactly once.")
        precondition(waits.first == 2 && waits.last == 1, "Retries did not back off and recover.")

        // Cancelling or replacing an operation fences its delayed completion.
        var oldFinished = false
        var newAttempts = 0
        let replacement = BluefinConnectRecovery(wait: { _ in await Task.yield() })
        replacement.resume("old", advance: {
            await Task.yield()
            oldFinished = true
            return true
        })
        replacement.resume("new", advance: { newAttempts += 1; return false })
        for _ in 0..<100 {
            if !replacement.isRunning { break }
            await Task.yield()
        }
        precondition(!oldFinished && newAttempts == 1, "A replaced operation retained ownership.")
        print("Connect recovery checks passed")
    }
}
