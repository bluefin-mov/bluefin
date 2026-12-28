import CryptoKit
import Foundation
import Security

/// Device-local wrapping only. The existing non-synchronizing Keychain item
/// remains the atomic unit of storage. No enclave operation enters playback.
enum BluefinCredentialProtection {
    enum Failure: Error { case invalid, unavailable }
    private static let magic = Data("BFKC1".utf8)
    private static let domain = Data("Bluefin Connect local Keychain v1".utf8)
    private typealias HardwareKey = SecureEnclave.P256.KeyAgreement.PrivateKey
    private static let publicSize = 65
    static let overhead = 4096

    private static func context(_ query: [String: Any]) throws -> Data {
        guard let service = query[kSecAttrService as String] as? String,
              let account = query[kSecAttrAccount as String] as? String,
              !service.isEmpty, !account.isEmpty, !service.utf8.contains(0),
              !account.utf8.contains(0), query[kSecAttrSynchronizable as String] as? Bool == false
        else { throw Failure.invalid }
        return domain + [0] + Data(service.utf8) + [0] + Data(account.utf8)
    }

    private static func wrappingKey(_ device: HardwareKey, _ point: Data, _ scope: Data) throws -> SymmetricKey {
        let peer = try P256.KeyAgreement.PublicKey(x963Representation: point)
        let shared = try device.sharedSecretFromKeyAgreement(with: peer)
        return shared.hkdfDerivedSymmetricKey(using: SHA384.self, salt: domain,
                                              sharedInfo: scope, outputByteCount: 32)
    }

    static func sealed(_ data: Data) -> Bool { data.starts(with: magic) }

    static func protect(_ clear: Data, query: [String: Any]) throws -> Data {
        let scope = try context(query)
        guard SecureEnclave.isAvailable else { return clear }
        // Only the opaque device-specific representation and a disposable
        // public point are retained. Each write gets a fresh wrapping key.
        let device = try HardwareKey()
        let blob = device.dataRepresentation
        let point = P256.KeyAgreement.PrivateKey().publicKey.x963Representation
        guard !blob.isEmpty, blob.count + publicSize + 35 <= overhead,
              point.count == publicSize else { throw Failure.invalid }
        let header = magic + [UInt8(blob.count >> 8), UInt8(blob.count & 255)] + blob + point
        let key = try wrappingKey(device, point, scope)
        guard let payload = try AES.GCM.seal(clear, using: key, authenticating: scope + header).combined
        else { throw Failure.invalid }
        return header + payload
    }

    static func open(_ data: Data, query: [String: Any], limit: Int) throws -> Data {
        let scope = try context(query)
        // Legacy values are JSON objects or arrays. The caller still decodes
        // the specific expected type before any read or migration succeeds.
        if data.first == 0x7b || data.first == 0x5b {
            guard data.count <= limit else { throw Failure.invalid }
            return data
        }
        guard sealed(data), data.count >= 7, data.count <= limit + overhead else { throw Failure.invalid }
        guard SecureEnclave.isAvailable else { throw Failure.unavailable }
        let size = Int(data[data.startIndex + 5]) * 256 + Int(data[data.startIndex + 6])
        let offset = 7 + size + publicSize
        guard size > 0, offset + 28 <= overhead, data.count >= offset + 28,
              data.count - offset - 28 <= limit else { throw Failure.invalid }
        let header = Data(data.prefix(offset))
        let blob = Data(header.dropFirst(7).prefix(size))
        let device = try HardwareKey(dataRepresentation: blob)
        let key = try wrappingKey(device, Data(header.suffix(publicSize)), scope)
        let box = try AES.GCM.SealedBox(combined: data.dropFirst(offset))
        return try AES.GCM.open(box, using: key, authenticating: scope + header)
    }
}
