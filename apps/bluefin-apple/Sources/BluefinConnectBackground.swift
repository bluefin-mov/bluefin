import SwiftUI
#if os(tvOS) || (os(iOS) && !targetEnvironment(macCatalyst))
import BackgroundTasks
import UIKit

/// The operating system owns scheduling after suspension. Intent and approvals remain in protected storage.
@MainActor enum BluefinConnectBackground {
    private static let identifier = "mov.bluefin.app.connect-recovery"
    private static weak var store: LibraryStore?
    private static var registered = false
    private static var continuation: Task<Void, Never>?
    private static var activeLease: ContinuationLease?
    @MainActor private final class ContinuationLease {
        var identifier = UIBackgroundTaskIdentifier.invalid
        func finish() {
            guard identifier != .invalid else { return }
            UIApplication.shared.endBackgroundTask(identifier)
            identifier = .invalid
        }
    }

    static func register(_ store: LibraryStore) {
        self.store = store
        guard !registered else { return }
        registered = BGTaskScheduler.shared.register(forTaskWithIdentifier: identifier, using: nil) { task in
            let work = Task { @MainActor in
                guard let store = self.store else { task.setTaskCompleted(success: false); return }
                let success = await recover(store)
                if BluefinLibraryLinks.shared.hasPendingWork || BluefinDeviceLinks.shared.hasPendingConnection { schedule() }
                task.setTaskCompleted(success: success)
            }
            task.expirationHandler = { work.cancel() }
        }
    }

    static func schedule() {
        guard registered, store != nil else { return }
        let request = BGProcessingTaskRequest(identifier: identifier)
        request.requiresNetworkConnectivity = true
        request.requiresExternalPower = false
        request.earliestBeginDate = Date(timeIntervalSinceNow: 15)
        // A pending request with this identifier already owns future recovery.
        try? BGTaskScheduler.shared.submit(request)
    }

    // Request execution time while the user is still interacting. A SwiftUI
    // background notification can arrive after suspension has already begun.
    private static var hasWork: Bool {
        BluefinDeviceLinks.shared.hasPendingConnection || BluefinLibraryLinks.shared.hasPendingWork
    }

    private static var hasLinks: Bool {
        BluefinDeviceLinks.shared.libraryLinkSnapshot()?.peers.isEmpty == false
    }

    static func prepareForTransfer() {
        guard activeLease == nil, let store, !store.preview, !store.signingOut,
              hasWork || hasLinks else { return }
        let lease = ContinuationLease()
        lease.identifier = UIApplication.shared.beginBackgroundTask(withName: "Finish Bluefin connection") {
            MainActor.assumeIsolated {
                if activeLease === lease {
                    continuation?.cancel()
                    continuation = nil
                    activeLease = nil
                }
                lease.finish()
            }
        }
        guard lease.identifier != .invalid else { return }
        activeLease = lease
    }

    static func returnedToForeground() {
        continuation?.cancel()
        continuation = nil
        activeLease?.finish()
        activeLease = nil
    }

    static func enteredBackground() {
        prepareForTransfer()
        guard continuation == nil, let lease = activeLease, let store else { return }
        if hasWork { schedule() }
        // The peer receipt may already be saved when the user switches
        // to Safari. Give the listener time for the independent library exchange.
        let deadline = ProcessInfo.processInfo.systemUptime + 16
        continuation = Task {
            _ = await recover(store, through: deadline)
            if activeLease === lease {
                lease.finish()
                activeLease = nil
                continuation = nil
            }
        }
    }

    private static func recover(_ store: LibraryStore, through deadline: TimeInterval = 0) async -> Bool {
        func shouldContinue() -> Bool {
            hasWork || (ProcessInfo.processInfo.systemUptime < deadline && hasLinks)
        }
        do {
            try Task.checkCancellation()
            guard !store.preview, !store.signingOut else { return false }
            // Keep the lease while saved work is advancing. A single pass can
            // return before the peer has seen its code or acknowledged a claim.
            defer { BluefinLibraryLinks.shared.bind(store) }
            var delay: UInt64 = 1
            while shouldContinue() {
                try Task.checkCancellation()
                guard !store.signingOut else { return false }
                await BluefinDeviceLinks.shared.startMesh()
                try Task.checkCancellation()
                // An unavailable library must not terminate the device
                // listener's background time. Its own recovery keeps running.
                do { try await BluefinLibraryLinks.shared.performBackgroundPass(store: store) }
                catch {
                    try Task.checkCancellation()
                    guard BluefinDeviceLinks.shared.hasPendingConnection || (hasLinks && ProcessInfo.processInfo.systemUptime < deadline) else { throw error }
                }
                if UIApplication.shared.applicationState == .active { break }
                guard shouldContinue() else { break }
                try await Task.sleep(nanoseconds: delay * 1_000_000_000)
                delay = min(5, delay * 2)
            }
            return true
        } catch { return false }
    }
}
#else
@MainActor enum BluefinConnectBackground {
    static func register(_ store: LibraryStore) {}
    static func schedule() {}
    static func prepareForTransfer() {}
    static func returnedToForeground() {}
    static func enteredBackground() {}
}
#endif

struct BluefinConnectProgressBanner: View {
    @ObservedObject private var links = BluefinLibraryLinks.shared
    @State private var hidden: String?
    var body: some View {
        if let status = links.status, hidden != status {
            HStack(spacing: 12) {
                Text(status).font(.callout).frame(maxWidth: .infinity, alignment: .leading)
                Button("Dismiss") { hidden = status }.font(.callout)
            }
            .padding(.horizontal, 16).padding(.vertical, 10)
            .background(.regularMaterial)
            .accessibilityElement(children: .contain)
        }
    }
}
