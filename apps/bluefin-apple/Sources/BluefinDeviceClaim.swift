import Foundation

struct BluefinDevicePeer: Codable, Sendable, Equatable, Identifiable {
    let endpointID: [UInt8]
    let certificateSHA256: [UInt8]

    enum CodingKeys: String, CodingKey {
        case endpointID = "endpoint_id"
        case certificateSHA256 = "certificate_sha256"
    }

    var id: String { endpointID.map { String(format: "%02x", $0) }.joined() }
}

struct BluefinDeviceClaim: Codable {
    enum Phase: Codable {
        case preparing
        case confirming(BluefinDevicePeer)
        case acknowledging(BluefinDevicePeer)
    }

    let requestId: String
    var code: String
    var phase: Phase
    // Only a private code that has not resolved to a capsule has a local
    // deadline. The capsule itself always supplies its own, verified expiry.
    var lookupDeadline: Date? = nil
    var expired: Bool? = nil
    /// An authenticated Pending Confirm permits only the library exchange, never generic peer access.
    struct LibraryRoute: Codable, Equatable {
        let relayURLs: [String]
        let directAddresses: [String]
    }
    var libraryPeerRoute: LibraryRoute? = nil

    mutating func resolve(_ invite: MeshInvitePreview, now: Date = .now) throws {
        guard case .preparing = phase, let deadline = lookupDeadline, now < deadline,
              BluefinShortCode.peer(code) != nil, invite.singleUse, !invite.accountLinked,
              invite.service == "bluefin/device-link/2",
              Double(invite.expiresAtUnixMs) > now.timeIntervalSince1970 * 1000 else {
            throw BluefinError.message("This connection code is invalid or has expired.")
        }
        code = invite.code
        lookupDeadline = nil
    }

    var provisionalLibraryPeer: BluefinDevicePeer? {
        guard expired != true, libraryPeerRoute != nil, case .confirming(let peer) = phase else { return nil }
        return peer
    }

    var isComplete: Bool {
        if case .acknowledging = phase { return true }
        return false
    }

    var canCancel: Bool {
        if expired == true, !isComplete { return true }
        if case .preparing = phase { return true }
        return false
    }

    /// Confirm may have reached the peer even when its reply was lost. Keep the
    /// journal until the existing recovery flow resolves that exact request.
    static func cancel(_ claim: inout Self?) -> Bool {
        guard claim?.canCancel == true else { return false }
        claim = nil
        return true
    }
}
