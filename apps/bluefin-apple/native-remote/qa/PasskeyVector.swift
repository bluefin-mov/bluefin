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
        let nonce = Data(repeating: 0xff, count: 32)
        let encoded = String(repeating: "_", count: 42) + "8"
        let input = ["type":"webauthn.get", "challenge":encoded, "origin":"https://bluefin.mov"]
        func accepted(_ fields: [String:Any], _ expected: Data) throws -> Bool {
            NativeRemotePasskey.matches(try JSONSerialization.data(withJSONObject: fields), challenge: expected)
        }
        let positive = try accepted(input, nonce)
        precondition(positive)
        let replay = try accepted(input, Data(repeating: 1, count: 32))
        precondition(!replay)
        for (field, value) in [("type", "webauthn.create"), ("challenge", encoded + "="),
                                ("origin", "https://example.org"), ("crossOrigin", "false")] {
            var invalid = input
            invalid[field] = value
            let matched = try accepted(invalid, nonce)
            precondition(!matched)
        }
        var cross: [String:Any] = input
        cross["crossOrigin"] = true
        let nested = try accepted(cross, nonce)
        precondition(!nested)
        let pin = RemoteDisplayPin(vendor: 1, model: 2, serial: 3, frame: CGRect(x: -80, y: 0, width: 80, height: 60))
        let recovered = try JSONDecoder().decode(RemoteDisplayPin.self, from: JSONEncoder().encode(pin))
        precondition(pin.valid && recovered == pin)
        for serial in [UInt32(0), .max] {
            precondition(!RemoteDisplayPin(vendor: 1, model: 2, serial: serial, frame: pin.frame).valid)
        }
        precondition(!RemoteDisplayPin(vendor: 1, model: 2, serial: 3, frame: .zero).valid)
        precondition(!RemoteDisplayPin(vendor: 1, model: 2, serial: 3, frame: .null).valid)
        for flags in 0..<16 {
            for attempt in UInt8(0)...4 {
                let delay = bf_native_retry_ms(attempt, flags & 1 != 0, flags & 2 != 0,
                                               flags & 4 != 0, flags & 8 != 0)
                let expected: UInt32 = flags == 7 && attempt < 3 ? 250 << attempt : 0
                precondition(delay == expected)
            }
        }
        print("Display pin validation and 80 recovery cases passed")
        print("Remote derivation, assertion binding and eleven invalid cases passed")
    }
}
