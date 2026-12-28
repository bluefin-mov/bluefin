import Foundation
import Security
import Combine

struct BluefinSavedLibrary: Codable, Identifiable, Equatable {
    let account: AccountSession
    let label: String
    var id: String { account.meshSessionId ?? "" }
}

/// Protected references to independently issued device sessions. The selected account stays in SessionVault.
@MainActor final class BluefinSavedLibraries: ObservableObject {
    static let shared = BluefinSavedLibraries()
    @Published private(set) var libraries: [BluefinSavedLibrary] = []
    private let read: () throws -> [BluefinSavedLibrary]
    private let write: ([BluefinSavedLibrary]) throws -> Void
    init(read: @escaping () throws -> [BluefinSavedLibrary] = BluefinSavedLibraryVault.load,
         write: @escaping ([BluefinSavedLibrary]) throws -> Void = BluefinSavedLibraryVault.save) {
        self.read = read; self.write = write
    }
    func load() throws -> [BluefinSavedLibrary] {
        let saved = try read()
        guard saved.count <= 32, Set(saved.map(\.id)).count == saved.count,
              saved.allSatisfy({ !$0.id.isEmpty && $0.account.token.isEmpty &&
                  $0.account.meshServerIdentity.map(MeshServerIdentity.valid) == true && $0.label.utf8.count <= 256 }) else {
            throw BluefinError.message("Saved library connections could not be verified.")
        }
        libraries = saved
        return saved
    }
    func save(_ account: AccountSession, label: String) throws {
        guard account.meshSessionId != nil, account.token.isEmpty, account.meshServerIdentity != nil else {
            throw BluefinError.message("Only protected device connections can be saved.")
        }
        var saved = try load()
        if let index = saved.firstIndex(where: { $0.id == account.meshSessionId }) {
            let previous = saved[index].account
            guard previous.server == account.server, previous.userId == account.userId,
                  previous.deviceId == account.deviceId, previous.meshServerIdentity == account.meshServerIdentity,
                  previous.token == account.token, previous.allowHttp == account.allowHttp else {
                throw BluefinError.message("The saved library owner changed.")
            }
            return
        }
        guard saved.count < 32 else { throw BluefinError.message("Remove a saved library before adding another.") }
        let safeLabel = String(label.unicodeScalars.filter { !CharacterSet.controlCharacters.contains($0) }.prefix(80))
        saved.append(.init(account: account, label: safeLabel.isEmpty ? "Connected library" : safeLabel))
        try write(saved); libraries = saved
    }
    func remove(_ reference: String) throws {
        let saved = try load().filter { $0.id != reference }
        try write(saved); libraries = saved
    }
}

private enum BluefinSavedLibraryVault {
    private static var query: [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: BluefinKeychainServices.service("saved-libraries"),
         kSecAttrAccount as String: "current", kSecAttrSynchronizable as String: false]
    }
    static func load() throws -> [BluefinSavedLibrary] {
        var request = query; request[kSecReturnData as String] = true
        request[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(request as CFDictionary, &result)
        if status == errSecItemNotFound { return [] }
        guard status == errSecSuccess, let data = result as? Data, data.count <= 256 * 1024 + BluefinCredentialProtection.overhead else {
            throw BluefinError.message("Unlock your device to read its saved libraries.")
        }
        return try JSONDecoder().decode([BluefinSavedLibrary].self, from:
            BluefinCredentialProtection.open(data, query: query, limit: 256 * 1024))
    }
    static func save(_ values: [BluefinSavedLibrary]) throws {
        let clear = try JSONEncoder().encode(values)
        guard clear.count <= 256 * 1024 else { throw BluefinError.message("Too many saved libraries.") }
        let data = try BluefinCredentialProtection.protect(clear, query: query)
        var status = SecItemUpdate(query as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        if status == errSecItemNotFound {
            var request = query; request[kSecValueData as String] = data
            request[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            status = SecItemAdd(request as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw BluefinError.message("The library connection could not be saved.") }
    }
}
