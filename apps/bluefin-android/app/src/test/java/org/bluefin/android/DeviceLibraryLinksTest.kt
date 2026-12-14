package org.bluefin.android

import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class DeviceLibraryLinksTest {
    private val seed = "01".repeat(32)
    private val peer = DeviceLinkPeer("02".repeat(32), "03".repeat(32))
    private val request = "04".repeat(32)
    private val registration = "05".repeat(32)
    private val route get() = JSONObject().put("routeId", "06".repeat(32)).put("serverAddress", JSONObject().put("service", "bluefin/connect/1"))
        .put("userId", "account").put("label", "Library")
    private val owner = Account("https://library.example", "account", "", "issuer", "issuer-session")
    private class Store : MeshStore {
        var record = MeshRecord()
        var reject = false
        override fun load() = record
        override fun compareAndSet(expectedRevision: Long, journal: String?, session: String?): MeshRecord {
            check(!reject && expectedRevision == record.revision) { "Synthetic durability failure" }
            record = MeshRecord(expectedRevision + 1, journal, session)
            return record
        }
        fun journal() = JSONObject(checkNotNull(record.journal))
    }
    private inner class Port : DeviceLibraryPort {
        var current: Account? = null
        var configuredDirectory: JSONObject? = null
        override fun directory() = configuredDirectory
        var accepted = false
        val operations = mutableListOf<String>()
        var exchange: suspend (String, JSONObject, Account?) -> JSONObject = { operation, _, _ -> error("Unexpected $operation") }
        override suspend fun pairing() = DeviceLibraryPairing(seed, listOf(peer), emptyList())
        override suspend fun seed() = seed
        override fun account() = current
        override fun available() = true
        override suspend fun canBegin() = true
        override suspend fun call(operation: String, fields: JSONObject, owner: Account?): JSONObject {
            operations += operation
            return when (operation) {
                "meshLibraryLinkListen" -> JSONObject().put("listening", true)
                "meshLibraryLinkStatus" -> exchange(operation, fields, owner)
                else -> exchange(operation, fields, owner)
            }
        }
        override suspend fun accept(session: JSONObject) { accepted = true }
    }
    private fun journal(receiver: Boolean = true, registered: Boolean = true): JSONObject {
        val receivers = JSONArray()
        if (receiver) receivers.put(JSONObject().put("peer", peer.json()).put("route", route).put("requestId", request)
            .put("revokeRequestId", "07".repeat(32)).put("deviceSeed", seed)
            .put("state", if (registered) "pending" else "registering").apply {
                if (registered) put("registrationId", registration).put("shortCode", "ABCD-EFGH")
            })
        return JSONObject().put("version", 1).put("receivers", receivers).put("approvals", JSONArray())
    }

    @Test fun savedRequestCompletesAtNASBeforeContactingSleepingPhone() = runBlocking {
        val store = Store().apply { record = MeshRecord(1, this@DeviceLibraryLinksTest.journal().toString(), null) }
        val port = Port()
        port.exchange = { operation, fields, _ ->
            when (operation) {
                "meshLibraryLinkStatus" -> JSONObject().put("notices", JSONArray())
                "meshDeviceAccessResolve" -> JSONObject().put("kind", "approved").put("requestId", request)
                    .put("registrationId", registration).put("session", JSONObject().put("kind", "session"))
                "meshDeviceAccessSessionPrepare" -> JSONObject().put("deviceSeed", seed).put("userId", "account").put("sessionId", "session")
                "meshLibraryLinkExchange" -> {
                    assertTrue("NAS approval cannot require the phone to remain awake", port.accepted)
                    assertEquals("connected", store.journal().getJSONArray("receivers").getJSONObject(0).getString("state"))
                    error("Phone asleep")
                }
                else -> error("Unexpected $operation $fields")
            }
        }
        DeviceLibraryLinks(store, port).advance()
        assertTrue(port.accepted)
        assertTrue(port.operations.indexOf("meshDeviceAccessResolve") < port.operations.indexOf("meshLibraryLinkExchange"))
        assertEquals("connected", store.journal().getJSONArray("receivers").getJSONObject(0).getString("state"))
    }

    @Test fun lostRegistrationReplyReplaysExactSavedRequestAfterProcessRestart() = runBlocking {
        val store = Store().apply { record = MeshRecord(1, journal(registered = false).toString(), null) }
        val port = Port()
        val sent = mutableListOf<String>()
        port.exchange = { operation, fields, _ ->
            when (operation) {
                "meshLibraryLinkStatus" -> JSONObject().put("notices", JSONArray())
                "meshDeviceAccessRegister" -> {
                    val saved = store.journal().getJSONArray("receivers").getJSONObject(0)
                    assertEquals(saved.getString("requestId"), fields.getString("requestId"))
                    assertEquals(saved.getString("deviceSeed"), fields.getString("deviceSeed"))
                    sent += fields.toString()
                    error("Reply lost")
                }
                else -> error("Unexpected $operation")
            }
        }
        repeat(2) { assertTrue(runCatching { DeviceLibraryLinks(store, port).advance() }.isFailure) }
        assertEquals(2, sent.size)
        assertEquals(sent[0], sent[1])
        assertEquals(request, store.journal().getJSONArray("receivers").getJSONObject(0).getString("requestId"))
    }

    @Test fun changedIssuerCannotApprovePreviouslyOfferedLibrary() = runBlocking {
        val store = Store().apply { record = MeshRecord(1, journal(receiver = false).toString(), null) }
        val port = Port().apply { current = owner }
        val notice = JSONObject().put("peer", peer.json()).put("route", route).put("requestId", request)
            .put("registrationId", registration).put("recipientFingerprint", "08".repeat(32))
        port.exchange = { operation, _, _ ->
            when (operation) {
                "meshLibraryLinkRoute" -> route
                "meshLibraryLinkStatus" -> JSONObject().put("notices", JSONArray().put(notice))
                "meshRequestIdCreate" -> {
                    port.current = owner.copy(userId = "different-account")
                    JSONObject().put("requestId", "09".repeat(32))
                }
                else -> error("Unexpected $operation")
            }
        }
        DeviceLibraryLinks(store, port).advance()
        assertFalse(port.operations.contains("meshDeviceAccessApprove"))
        assertEquals(0, store.journal().getJSONArray("approvals").length())
    }

    @Test fun failedProtectedApprovalWriteCannotReachNAS() = runBlocking {
        val store = Store().apply { record = MeshRecord(1, journal(receiver = false).toString(), null); reject = true }
        val port = Port().apply { current = owner }
        val notice = JSONObject().put("peer", peer.json()).put("route", route).put("requestId", request)
            .put("registrationId", registration).put("recipientFingerprint", "08".repeat(32))
        port.exchange = { operation, _, _ ->
            when (operation) {
                "meshLibraryLinkRoute" -> route
                "meshLibraryLinkStatus" -> JSONObject().put("notices", JSONArray().put(notice))
                "meshRequestIdCreate" -> JSONObject().put("requestId", "09".repeat(32))
                else -> error("Unexpected $operation")
            }
        }
        assertTrue(runCatching { DeviceLibraryLinks(store, port).advance() }.isFailure)
        assertFalse(port.operations.contains("meshDeviceAccessApprove"))
        assertFalse(port.operations.contains("meshLibraryLinkAcknowledge"))
    }
    @Test fun shortCodeQueuesBeforeLookupAndReplaysSameApprovedRecipient() = runBlocking {
        val store = Store()
        val port = Port().apply { current = owner }
        var attempts = 0
        val sent = mutableListOf<String>()
        port.exchange = { operation, fields, captured ->
            when (operation) {
                "meshRequestIdCreate" -> JSONObject().put("requestId", "09".repeat(32))
                "meshDeviceAccessPreview" -> {
                    assertEquals(owner, captured)
                    assertEquals("ABCD0EF1", fields.getString("shortCode"))
                    assertEquals("ABCD0EF1", store.journal().getJSONArray("manual").getJSONObject(0).getString("shortCode"))
                    JSONObject().put("registrationId", registration).put("recipientFingerprint", "08".repeat(32))
                }
                "meshDeviceAccessApprove" -> {
                    assertEquals(registration, store.journal().getJSONArray("manual").getJSONObject(0).getString("registrationId"))
                    sent += fields.toString()
                    attempts++
                    if (attempts == 1) error("Approval reply lost")
                    JSONObject().put("approved", true)
                }
                "meshLibraryLinkRoute" -> route
                "meshLibraryLinkStatus" -> JSONObject().put("notices", JSONArray())
                "meshLibraryLinkExchange" -> JSONObject().put("routes", JSONArray()).put("acknowledged", JSONArray())
                else -> error("Unexpected $operation")
            }
        }
        val first = DeviceLibraryLinks(store, port, automaticRecovery = false)
        first.approveShortCode("abcd-oefl")
        assertFalse(port.operations.contains("meshDeviceAccessPreview"))
        assertTrue(runCatching { first.advance() }.isFailure)
        val restarted = DeviceLibraryLinks(store, port, automaticRecovery = false)
        restarted.advance()
        assertEquals(2, sent.size)
        assertEquals(sent[0], sent[1])
        assertEquals(1, port.operations.count { it == "meshDeviceAccessPreview" })
        assertTrue(store.journal().getJSONArray("manual").getJSONObject(0).getBoolean("approved"))
    }

    @Test fun shortCodesAcceptTranscriptionAliasesAndRejectCapsulesOrWrongLength() {
        assertEquals("ABCD0EF1", normalizeLibraryShortCode(" abcd-oefl "))
        assertNull(normalizeLibraryShortCode("MC1-LONG-CONNECTION-PAYLOAD"))
        assertNull(normalizeLibraryShortCode("ABC1234"))
        assertNull(normalizeLibraryShortCode("ABCDEFGU"))
    }

    @Test fun directoryTransportFailureRetainsLookupWithoutApprovingAnything() = runBlocking {
        val store = Store()
        val port = Port().apply { current = owner; configuredDirectory = route.getJSONObject("serverAddress") }
        val requests = mutableListOf<String>()
        port.exchange = { operation, fields, _ ->
            when (operation) {
                "meshRequestIdCreate" -> JSONObject().put("requestId", "09".repeat(32))
                "meshConnectOfferResolve" -> {
                    requests += fields.toString()
                    assertEquals(fields.getString("requestId"), store.journal().getJSONArray("lookups").getJSONObject(0).getString("requestId"))
                    error("Directory unavailable")
                }
                else -> error("Unexpected $operation")
            }
        }
        val first = DeviceLibraryLinks(store, port, automaticRecovery = false)
        first.approveShortCode("ABCD-EFGH")
        repeat(2) { assertTrue(runCatching { DeviceLibraryLinks(store, port, automaticRecovery = false).advance() }.isFailure) }
        assertEquals(2, requests.size); assertEquals(requests[0], requests[1])
        assertFalse(port.operations.contains("meshDeviceAccessPreview"))
        assertFalse(port.operations.contains("meshDeviceAccessApprove"))
        assertEquals("pending", store.journal().getJSONArray("lookups").getJSONObject(0).getString("state"))
    }

    @Test fun completedPairingReceiptFinishesRecoveredLookupWithoutClaimingAgain() = runBlocking {
        val saved = journal(receiver = false).put("lookups", JSONArray().put(JSONObject()
            .put("shortCode", "ABCDEFGH").put("requestId", request).put("deviceSeed", seed)
            .put("serverAddress", route.getJSONObject("serverAddress")).put("ownerScope", JSONObject.NULL)
            .put("state", "resolved").put("code", "MC1-EXACT-SAVED-CAPSULE").put("peer", peer.json())))
        val store = Store().apply { record = MeshRecord(1, saved.toString(), null) }
        val port = Port()
        port.exchange = { operation, _, _ ->
            when (operation) {
                "meshLibraryLinkStatus" -> JSONObject().put("notices", JSONArray())
                "meshLibraryLinkExchange" -> JSONObject().put("routes", JSONArray()).put("acknowledged", JSONArray())
                else -> error("A completed receipt must not resolve or claim again: $operation")
            }
        }
        DeviceLibraryLinks(store, port, automaticRecovery = false).advance()
        assertEquals("connected", store.journal().getJSONArray("lookups").getJSONObject(0).getString("state"))
    }

}
