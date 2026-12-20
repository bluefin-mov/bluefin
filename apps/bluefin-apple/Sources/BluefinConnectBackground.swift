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

    static func enteredBackground() {
        guard continuation == nil, let store,
              BluefinLibraryLinks.shared.hasPendingWork || BluefinDeviceLinks.shared.hasPendingConnection else { return }
        schedule()
        let lease = ContinuationLease()
        lease.identifier = UIApplication.shared.beginBackgroundTask(withName: "Finish Bluefin connection") {
            Task { @MainActor in
                continuation?.cancel()
                lease.finish()
            }
        }
        continuation = Task {
            _ = await recover(store)
            lease.finish()
            continuation = nil
        }
    }

    private static func recover(_ store: LibraryStore) async -> Bool {
        do {
            try Task.checkCancellation()
            guard !store.preview, !store.signingOut else { return false }
            // Keep the lease while saved work is advancing. A single pass can
            // return before the peer has seen its code or acknowledged a claim.
            defer { BluefinLibraryLinks.shared.bind(store) }
            var delay: UInt64 = 1
            while BluefinDeviceLinks.shared.hasPendingConnection || BluefinLibraryLinks.shared.hasPendingWork {
                try Task.checkCancellation()
                guard !store.signingOut else { return false }
                await BluefinDeviceLinks.shared.startMesh()
                try Task.checkCancellation()
                try await BluefinLibraryLinks.shared.performBackgroundPass(store: store)
                if UIApplication.shared.applicationState == .active { break }
                guard BluefinDeviceLinks.shared.hasPendingConnection || BluefinLibraryLinks.shared.hasPendingWork else { break }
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
