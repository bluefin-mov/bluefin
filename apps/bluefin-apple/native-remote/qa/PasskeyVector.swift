// Cross-check the web vault's Remote scope with public synthetic bytes.
// No keychain, saved credential or real authenticator is used here.
import Foundation
import CryptoKit

@available(macOS 15, *)
@main struct PasskeyVector {
    static func main() throws {
        let material = SymmetricKey(data: Data(0..<32))
        let id = Data([255,254,253,252]) // exercises slashes and padding in base64
        let header = Data(SHA256.hash(data: Data("bluefin.mov".utf8))) + Data([5,0,0,0,0])
        let proof = try NativeRemotePasskey.key(material, id: id, authenticator: header)
        let hash = proof.withUnsafeBytes { SHA256.hash(data: Data($0)) }
        precondition(hash.map {String(format:"%02x",$0)}.joined() ==
            "5c55fff183a9fe29832c1722f5315ea4d9bb0fe221c5c5a4a4ff4d54955bf6b6")
        for position in [0, 32] {
            var damaged = header
            damaged[position] ^= 1
            precondition((try? NativeRemotePasskey.key(material, id: id, authenticator: damaged)) == nil)
        }
        var noVerification = header
        noVerification[32] = 1
        precondition((try? NativeRemotePasskey.key(material, id: id, authenticator: noVerification)) == nil)
        precondition((try? NativeRemotePasskey.key(material, id: Data(), authenticator: header)) == nil)
        precondition((try? NativeRemotePasskey.key(material, id: id, authenticator: Data())) == nil)
        print("Web-compatible derivation and five rejected invalid cases passed")
    }
}
