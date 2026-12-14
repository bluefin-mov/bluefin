package org.bluefin.android

import android.content.ContextWrapper
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.util.UUID

/** Verifies the packaged trusted bootstrap with fresh identities and the actual pinned directory. */
@RunWith(AndroidJUnit4::class)
class NativeConnectDirectoryTest {
    @Test fun freshInstallPublishesAndResolvesShortCodeWithoutALibrarySession() = runBlocking {
        val args = InstrumentationRegistry.getArguments()
        assumeTrue("Disposable test installation required", args.getString("bluefinDisposableDevice") == "true")
        assumeTrue("Explicit public directory fixture required", args.getString("bluefinDirectoryFixture") == "true")
        assertFalse(CoreRequestEnvironment.loopbackFixture)
        assertTrue(NativeCore.available)
        val app = InstrumentationRegistry.getInstrumentation().targetContext
        val core = BluefinRuntime.core(app)
        assertNull("A fresh publisher must not borrow account authorization", core.account)
        assertFalse(core.cleanupPending)
        val source = args.getString("bluefinSourceCommit", "")
        val nativeHash = args.getString("bluefinNativeCoreSha256", "")
        assertTrue(source.matches(Regex("[0-9a-f]{40}")))
        assertTrue(nativeHash.matches(Regex("[0-9a-f]{64}")))
        fun raw(operation: String, fields: JSONObject): JSONObject {
            val input = JSONObject(fields.toString()).put("operation", operation).put("clientPlatform", "android")
                .put("relayAllowlist", JSONArray(listOf("https://use1-1.relay.n0.iroh.link./", "https://usw1-1.relay.n0.iroh.link./")))
            return decodeNativeReply(operation, JSONObject(NativeCore.invoke(input.toString())))
        }
        val directory = raw("meshConnectDirectoryDefault", JSONObject())
        assertEquals(setOf("version", "serverAddress"), directory.keys().asSequence().toSet())
        assertEquals(1, directory.getInt("version"))
        val address = directory.getJSONObject("serverAddress")
        assertEquals("bluefin/connect/1", address.getString("service"))
        assertEquals("Release bootstrap must not contain a private LAN route", 0, (address.optJSONArray("direct_addresses")?.length() ?: 0))
        val root = File(app.noBackupFilesDir, "directory-fixture-" + UUID.randomUUID()).apply { mkdirs() }
        val context = object : ContextWrapper(app) { override fun getNoBackupFilesDir() = root }
        val ledger = DeviceLinkLedger(MeshVault.deviceLinks(context))
        val host = DeviceLinkCoordinator(ledger, NativeDeviceLinkPort(::raw), automaticObservation = false)
        var failure: Throwable? = null
        try {
            val invitation = checkNotNull(host.showCode().invitation)
            val publisher = ledger.load().profile!!.seed
            val request = raw("meshRequestIdCreate", JSONObject()).getString("requestId")
            val publication = JSONObject().put("directory", directory).put("deviceSeed", publisher)
                .put("requestId", request).put("invitation", invitation.code)
            val offer = raw("meshConnectOfferPublish", publication)
            val code = offer.getString("shortCode")
            assertTrue(code.matches(Regex("[0-9A-HJKMNP-TV-Z]{4}-[0-9A-HJKMNP-TV-Z]{4}")))
            assertEquals(request, offer.getString("requestId"))
            val replay = raw("meshConnectOfferPublish", publication)
            assertEquals(code, replay.getString("shortCode")); assertEquals(offer.getString("offerId"), replay.getString("offerId"))
            val recipient = raw("meshIdentityCreate", JSONObject()).getString("deviceSeed")
            val lookup = JSONObject().put("serverAddress", address).put("deviceSeed", recipient)
                .put("requestId", raw("meshRequestIdCreate", JSONObject()).getString("requestId"))
                .put("shortCode", code.lowercase())
            val resolved = raw("meshConnectOfferResolve", lookup)
            assertEquals("resolved", resolved.getString("kind"))
            assertTrue("Lookup must return the exact private invitation", resolved.getString("code") == invitation.code)
            assertTrue("Exact retry must return the same invitation", raw("meshConnectOfferResolve", lookup).getString("code") == invitation.code)
            val wrongKey = JSONObject(lookup.toString()).put("deviceSeed", raw("meshIdentityCreate", JSONObject()).getString("deviceSeed"))
            val refused = runCatching { raw("meshConnectOfferResolve", wrongKey) }
            assertTrue("A different key must not take the reserved lookup", refused.isFailure || refused.getOrNull()?.optString("kind") == "not_found")
            assertNull(core.account)
            File(app.filesDir, "native-connect-directory-acceptance.json").writeText(JSONObject()
                .put("passed", true).put("sourceCommit", source).put("nativeCoreSha256", nativeHash)
                .put("freshPublisher", true).put("shortCodeSymbols", 8).put("exactReplay", true)
                .put("wrongRecipientRefused", true).put("accountSessionCopied", false).toString())
        } catch (error: Throwable) { failure = error; throw error }
        finally {
            try { check(!host.closeCode().pending); root.deleteRecursively() }
            catch (cleanup: Throwable) { if (failure == null) throw cleanup else failure.addSuppressed(cleanup) }
        }
    }
}
