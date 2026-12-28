import CryptoKit
import Foundation
import Security

@main struct CredentialProtectionChecks {
    static func query(_ name: String) -> [String: Any] {
        [kSecAttrService as String: "test.bluefin.fixture", kSecAttrAccount as String: name,
         kSecAttrSynchronizable as String: false]
    }

    static func reject(_ data: Data, _ slot: String, limit: Int = 1024) {
        do {
            _ = try BluefinCredentialProtection.open(data, query: query(slot), limit: limit)
            fatalError("Unexpectedly opened an invalid or unrelated item")
        } catch {}
    }

    static func main() throws {
        typealias Vault = BluefinCredentialProtection
        let legacy = Data(#"{"synthetic":"disposable"}"#.utf8)
        let original = try Vault.open(legacy, query: query("device"), limit: 1024)
        precondition(original == legacy)
        reject(legacy, "device", limit: 2)
        reject(Data("BFKC2".utf8), "device")
        guard SecureEnclave.isAvailable else { throw Vault.Failure.unavailable }
        let record = try Vault.protect(legacy, query: query("device"))
        let second = try Vault.protect(legacy, query: query("device"))
        precondition(record != second && record.range(of: legacy) == nil && Vault.sealed(record))
        let clear = try Vault.open(record, query: query("device"), limit: legacy.count)
        precondition(clear == legacy)
        reject(record, "approval")
        reject(record, "device", limit: legacy.count - 1)
        reject(record.dropLast(), "device")
        for i in [0, 5, 6, 7, record.count - 1] {
            var edited = record
            edited[i] ^= 1
            reject(edited, "device")
        }
        print("Secure Enclave wrapping, legacy round trip, independent writes, scope, limits and tampering passed")
    }
}
