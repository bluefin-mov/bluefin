import Foundation

/// An inspected origin belongs to the account that opened it. Redirects cannot
/// acquire another server's credentials or retain a retired Bluefin account.
struct AssistantPage: Identifiable, Sendable {
    let id = UUID()
    let url: URL
    let account: UUID

    init?(server: String, allowLocal: Bool, account: UUID) {
        guard server.utf8.count <= 4096,
              let components = URLComponents(string: server),
              components.scheme == "https" || (allowLocal && components.scheme == "http"),
              let host = components.host, !host.isEmpty,
              components.user == nil, components.password == nil,
              components.query == nil, components.fragment == nil,
              let address = components.url else { return nil }
        url = address
        self.account = account
    }

    func permits(_ candidate: URL?, account currentAccount: UUID?) -> Bool {
        guard account == currentAccount, let candidate,
              candidate.absoluteString.utf8.count <= 4096,
              candidate.user == nil, candidate.password == nil,
              url.scheme == candidate.scheme,
              url.host?.lowercased() == candidate.host?.lowercased() else { return false }
        let standard = url.scheme == "https" ? 443 : 80
        return (candidate.port ?? standard) == (url.port ?? standard)
    }
}
