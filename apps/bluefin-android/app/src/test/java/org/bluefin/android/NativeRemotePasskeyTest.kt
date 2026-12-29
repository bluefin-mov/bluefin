package org.bluefin.android

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import java.security.MessageDigest
import java.util.Base64

class NativeRemotePasskeyTest {
    private val challenge = ByteArray(32) { 15 }
    private val signer = byteArrayOf(2, 7)
    private fun sha(value: ByteArray) = MessageDigest.getInstance("SHA-256").digest(value)
    private fun url(value: ByteArray) = Base64.getUrlEncoder().withoutPadding().encodeToString(value)
    private val id = url(byteArrayOf(-1, -2, -3, -4))
    private fun response(flags: Int = 5, rp: String = "bluefin.mov", cross: Any = false): JSONObject {
        val client = JSONObject().put("type", "webauthn.get").put("challenge", url(challenge))
            .put("origin", "android:apk-key-hash:" + url(sha(signer))).put("crossOrigin", cross)
        val auth = sha(rp.toByteArray()) + byteArrayOf(flags.toByte(), 0, 0, 0, 0)
        return JSONObject().put("type", "public-key").put("id", id).put("rawId", id)
            .put("response", JSONObject().put("signature", url(ByteArray(64) { 1 }))
                .put("clientDataJSON", url(client.toString().toByteArray())).put("authenticatorData", url(auth)))
            .put("clientExtensionResults", JSONObject().put("prf", JSONObject()
                .put("results", JSONObject().put("first", url(ByteArray(32) { it.toByte() })))))
    }

    @Test fun requestAndDerivedProofMatchWebVaultAndAppleVector() {
        val request = JSONObject(NativeRemotePasskey.request(challenge))
        assertEquals("bluefin.mov", request.getString("rpId"))
        assertEquals("required", request.getString("userVerification"))
        assertEquals(url(challenge), request.getString("challenge"))
        assertEquals(url("bluefin/library-return/1 https://bluefin.mov".toByteArray()),
            request.getJSONObject("extensions").getJSONObject("prf").getJSONObject("eval").getString("first"))
        val key = NativeRemotePasskey.derive(response().toString(), challenge, signer)
        assertEquals("5c55fff183a9fe29832c1722f5315ea4d9bb0fe221c5c5a4a4ff4d54955bf6b6",
            sha(key).joinToString("") { "%02x".format(it) })
    }

    @Test fun staleWrongOriginUnverifiedOrMissingPrfCannotAuthorize() {
        fun rejected(input: JSONObject, nonce: ByteArray = challenge, certificate: ByteArray = signer) {
            assertThrows(Exception::class.java) { NativeRemotePasskey.derive(input.toString(), nonce, certificate) }
        }
        rejected(response(), ByteArray(32))
        rejected(response(), certificate = byteArrayOf(3))
        rejected(response(flags = 1))
        rejected(response(flags = 4))
        rejected(response(rp = "example.org"))
        rejected(response(cross = true))
        rejected(response(cross = "false"))
        rejected(response().put("id", "AA"))
        rejected(response().put("type", "password"))
        rejected(response().put("clientExtensionResults", JSONObject()))
        rejected(response().apply { getJSONObject("clientExtensionResults").getJSONObject("prf")
            .getJSONObject("results").put("first", "AA") })
    }
}
