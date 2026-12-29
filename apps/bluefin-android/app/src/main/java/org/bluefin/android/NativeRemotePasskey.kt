package org.bluefin.android

import android.app.Activity
import android.content.pm.PackageManager
import android.os.Build
import androidx.credentials.CredentialManager
import androidx.credentials.GetCredentialRequest
import androidx.credentials.GetPublicKeyCredentialOption
import androidx.credentials.PublicKeyCredential
import org.json.JSONObject
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

/** A fresh local assertion for the web vault's personal Remote scope.
 * Credential Manager owns RP association and user verification. The linked
 * host independently verifies possession of the same credential-derived key. */
internal object NativeRemotePasskey {
    const val RP = "bluefin.mov"
    private const val ORIGIN = "https://bluefin.mov"
    private fun encode(bytes: ByteArray) = Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)
    private fun decode(value: String, max: Int): ByteArray {
        require(value.length in 1..(max * 4 + 2) / 3)
        return Base64.getUrlDecoder().decode(value).also {
            require(it.size in 1..max && encode(it) == value)
        }
    }

    internal fun request(challenge: ByteArray): String {
        require(challenge.size == 32)
        val salt = encode("bluefin/library-return/1 $ORIGIN".toByteArray())
        return JSONObject().put("rpId", RP).put("userVerification", "required")
            .put("challenge", encode(challenge)).put("extensions", JSONObject()
                .put("prf", JSONObject().put("eval", JSONObject().put("first", salt)))).toString()
    }

    private fun digest(bytes: ByteArray) = MessageDigest.getInstance("SHA-256").digest(bytes)

    internal fun derive(response: String, challenge: ByteArray, signer: ByteArray): ByteArray {
        require(challenge.size == 32 && signer.isNotEmpty() && response.length in 1..65536)
        val assertion = JSONObject(response)
        require(assertion.get("type") == "public-key" && assertion.get("id") == assertion.get("rawId"))
        val id = decode(assertion.getString("rawId"), 1023)
        val data = assertion.getJSONObject("response")
        val client = JSONObject(decode(data.getString("clientDataJSON"), 8192).toString(Charsets.UTF_8))
        require(client.get("type") == "webauthn.get" && client.get("challenge") == encode(challenge))
        require(client.get("origin") == "android:apk-key-hash:" + encode(digest(signer)))
        require(!client.has("crossOrigin") || client.get("crossOrigin") == false)
        val auth = decode(data.getString("authenticatorData"), 8192)
        require(auth.size >= 37 && auth[32].toInt() and 5 == 5 &&
            auth.copyOfRange(0, 32).contentEquals(digest(RP.toByteArray())))
        decode(data.getString("signature"), 4096)
        val results = assertion.getJSONObject("clientExtensionResults").getJSONObject("prf").getJSONObject("results")
        val material = decode(results.getString("first"), 32)
        try {
            require(material.size == 32 && material.any { it != 0.toByte() })
            // RFC 5869, one SHA-256 block. The web vault uses ordinary padded
            // base64 and unescaped slashes, unlike Android JSONObject.toString().
            val credential = Base64.getEncoder().encodeToString(id)
            val salt = """["$ORIGIN","$credential","bluefin/remote/1"]""".toByteArray()
            val mac = Mac.getInstance("HmacSHA256")
            mac.init(SecretKeySpec(salt, "HmacSHA256"))
            val extracted = mac.doFinal(material)
            try {
                mac.init(SecretKeySpec(extracted, "HmacSHA256"))
                return mac.doFinal("Bluefin Remote session proof v1\u0001".toByteArray())
            } finally { extracted.fill(0) }
        } finally { material.fill(0) }
    }

    @Suppress("DEPRECATION")
    suspend fun unlock(activity: Activity): ByteArray {
        check(Build.VERSION.SDK_INT >= 28 && activity.getString(R.string.bluefin_passkey_relying_party_id) == RP)
        val signer = checkNotNull(activity.packageManager.getPackageInfo(activity.packageName,
            PackageManager.GET_SIGNING_CERTIFICATES).signingInfo).apkContentsSigners.single().toByteArray()
        val challenge = ByteArray(32).also(SecureRandom()::nextBytes)
        val credential = CredentialManager.create(activity).getCredential(activity,
            GetCredentialRequest(listOf(GetPublicKeyCredentialOption(request(challenge))))).credential
        check(credential is PublicKeyCredential)
        return derive(credential.authenticationResponseJson, challenge, signer)
    }
}
