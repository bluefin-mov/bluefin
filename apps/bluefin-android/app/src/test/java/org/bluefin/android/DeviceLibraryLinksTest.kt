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
        var originals: List<Account> = emptyList()
        override suspend fun originalAccount(scope: String) = (originals + listOfNotNull(current)).firstOrNull { it.scope == scope }
        var configuredDirectory: JSONObject? = null
        override fun directory() = configuredDirectory
        var accepted = false
        var onAccept: (JSONObject, JSONObject, String?) -> Unit = { _, _, _ -> }
        val operations = mutableListOf<String>()
        lateinit var listener: JSONObject
        var exchange: suspend (String, JSONObject, Account?) -> JSONObject = { operation, _, _ -> error("Unexpected $operation") }
        var pairingValue = DeviceLibraryPairing(seed, listOf(peer), emptyList())
        override suspend fun pairing() = pairingValue
        override suspend fun seed() = seed
        override fun account() = current
        override fun available() = true
        override suspend fun canBegin() = true
        override suspend fun call(operation: String, fields: JSONObject, owner: Account?): JSONObject {
            operations += operation
            return when (operation) {
                "meshLibraryLinkListen" -> JSONObject().put("listening", true).also { listener = fields }
                "meshLibraryLinkStatus" -> exchange(operation, fields, owner)
                else -> exchange(operation, fields, owner)
            }
        }
        override suspend fun accept(session: JSONObject, route: JSONObject, expectedOwnerScope: String?) {
            accepted = true; onAccept(session, route, expectedOwnerScope)
        }
    }
    private fun handoffConsent(): DeviceLibraryHandoffs = DeviceLibraryHandoffs(Store()).also {
        it.begin("20".repeat(16), owner.scope); it.peerSaved("20".repeat(16), peer)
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
        DeviceLibraryLinks(store, port, handoffs = handoffConsent()).advance()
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
        assertTrue(runCatching { DeviceLibraryLinks(store, port, handoffs = handoffConsent()).advance() }.isFailure)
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
                    JSONObject().put("state", "approved").put("registrationId", fields.getString("registrationId")).put("recipientFingerprint", fields.getString("recipientFingerprint"))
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


    @Test fun expiredPendingRegistrationRenewsWithoutPairingAgain() = runBlocking {
        val store = Store().apply { record = MeshRecord(1, this@DeviceLibraryLinksTest.journal().toString(), null) }
        val port = Port()
        val requests = ArrayDeque(listOf("10".repeat(32), "11".repeat(32)))
        port.exchange = { operation, _, _ ->
            when (operation) {
                "meshLibraryLinkStatus" -> JSONObject().put("notices", JSONArray())
                "meshDeviceAccessResolve" -> JSONObject().put("kind", "expired").put("requestId", request)
                    .put("registrationId", registration)
                "meshRequestIdCreate" -> JSONObject().put("requestId", requests.removeFirst())
                "meshLibraryLinkExchange" -> JSONObject().put("routes", JSONArray()).put("acknowledged", JSONArray())
                else -> error("Unexpected $operation")
            }
        }
        DeviceLibraryLinks(store, port, automaticRecovery = false).advance()
        val renewed = store.journal().getJSONArray("receivers").getJSONObject(0)
        assertEquals("registering", renewed.getString("state"))
        assertEquals("10".repeat(32), renewed.getString("requestId"))
        assertEquals("11".repeat(32), renewed.getString("revokeRequestId"))
        assertTrue(renewed.isNull("registrationId"))
        assertEquals(peer, DeviceLinkPeer.parse(renewed.getJSONObject("peer")))
    }

    @Test fun anExistingPeerCannotBorrowWhicheverAccountIsCurrent() = runBlocking {
        val store = Store().apply { record = MeshRecord(1, journal(receiver = false).toString(), null) }
        val port = Port().apply { current = owner }
        val notice = JSONObject().put("peer", peer.json()).put("route", route).put("requestId", request)
            .put("registrationId", registration).put("recipientFingerprint", "08".repeat(32))
        port.exchange = { operation, _, _ ->
            when (operation) {
                "meshLibraryLinkRoute" -> route
                "meshLibraryLinkStatus" -> JSONObject().put("notices", JSONArray().put(notice))
                "meshRequestIdCreate" -> JSONObject().put("requestId", "09".repeat(32))
                "meshDeviceAccessApprove", "meshLibraryLinkAcknowledge" -> JSONObject().put("approved", true)
                "meshLibraryLinkExchange" -> JSONObject().put("routes", JSONArray()).put("acknowledged", JSONArray())
                else -> error("Unexpected $operation")
            }
        }
        DeviceLibraryLinks(store, port, automaticRecovery = false).advance()
        assertEquals(route.getString("routeId"),
            port.listener.getJSONArray("routingLibraries").getJSONObject(0).getString("routeId"))
        assertEquals(0, port.listener.getJSONArray("offers").length())
        assertFalse("Automatic sharing requires the pairing's durable account consent", port.operations.contains("meshDeviceAccessApprove"))
    }

    @Test fun peerCodeNeedsNoDirectoryEvenWhenOneIsConfigured() = runBlocking {
        val store = Store()
        val port = Port()
        val invitation = DeviceLinkInvite("MC1-SYNTHETIC", "bluefin://connect/MC1-SYNTHETIC",
            "23".repeat(32), 9_999_999, "01234-56789-ABCDE-FGHJK-MNPQRS")
        port.pairingValue = DeviceLibraryPairing(seed, emptyList(), emptyList(), invitation)
        port.configuredDirectory = JSONObject().put("service", "bluefin/connect/1")
        port.exchange = { operation, _, _ ->
            assertEquals("meshLibraryLinkStatus", operation)
            JSONObject().put("notices", JSONArray())
        }
        val links = DeviceLibraryLinks(store, port, automaticRecovery = false)
        links.advance()
        assertEquals(listOf("meshLibraryLinkListen", "meshLibraryLinkStatus"), port.operations)
        assertEquals(0, port.listener.getJSONArray("routingLibraries").length())
        assertNull(links.offerCode.value)
    }

    @Test fun freshPublisherPersistsAndReplaysItsOwnIdentityWithoutAnAccount() = runBlocking {
        val store = Store()
        val port = Port()
        val invitation = DeviceLinkInvite("MC1-SYNTHETIC-PUBLISH", "bluefin://connect/MC1-SYNTHETIC-PUBLISH",
            "23".repeat(32), 9_999_999)
        port.pairingValue = DeviceLibraryPairing(seed, emptyList(), emptyList(), invitation)
        port.configuredDirectory = JSONObject().put("service", "bluefin/connect/1")
            .put("endpoint_id", JSONArray(List(32) { 24 })).put("server_certificate_sha256", JSONArray(List(32) { 25 }))
        val publications = mutableListOf<String>()
        port.exchange = { operation, fields, owner ->
            when (operation) {
                "meshRequestIdCreate" -> JSONObject().put("requestId", "26".repeat(32))
                "meshConnectOfferPublish" -> {
                    assertNull(owner)
                    val saved = store.journal().getJSONArray("offers").getJSONObject(0)
                    assertEquals(saved.getString("publisherSeed"), fields.getString("deviceSeed"))
                    assertEquals(saved.getString("requestId"), fields.getString("requestId"))
                    assertEquals(invitation.code, fields.getString("invitation"))
                    publications += fields.toString()
                    if (publications.size == 1) error("Publication reply lost")
                    JSONObject().put("requestId", fields.getString("requestId"))
                        .put("shortCode", "ABCD-EFGH").put("offerId", "27".repeat(32))
                }
                "meshLibraryLinkStatus" -> JSONObject().put("notices", JSONArray())
                else -> error("Fresh publication cannot borrow an account: $operation")
            }
        }
        assertTrue(runCatching { DeviceLibraryLinks(store, port, automaticRecovery = false).advance() }.isFailure)
        val recovered = DeviceLibraryLinks(store, port, automaticRecovery = false)
        recovered.advance()
        assertEquals(2, publications.size)
        assertEquals(publications[0], publications[1])
        assertEquals(invitation.handle to "ABCD-EFGH", recovered.offerCode.value)
        assertFalse(port.operations.contains("meshDeviceAccessApprove"))
    }
    @Test fun alreadyAvailableLibraryIsVerifiedAndDurableBeforePeerReceipt() = runBlocking {
        val store = Store(); val port = Port().apply { current = owner }
        var verifies = 0; var sent = 0
        port.exchange = { operation, fields, captured ->
            when (operation) {
                "meshLibraryLinkRoute" -> route
                "meshLibraryLinkStatus" -> JSONObject().put("notices", JSONArray())
                "libraries" -> { assertEquals(owner, captured); verifies++; JSONObject().put("Items", JSONArray()) }
                "meshLibraryLinkExchange" -> {
                    if (fields.getJSONArray("availableRoutes").length() > 0) {
                        val durable = store.journal().getJSONArray("available").getJSONObject(0)
                        assertEquals(owner.scope, durable.getString("ownerScope"))
                        assertEquals(1, verifies)
                        sent++
                        if (sent == 1) error("Lost availability reply")
                    }
                    JSONObject().put("routes", JSONArray().put(route))
                }
                else -> error("Unexpected $operation")
            }
        }
        DeviceLibraryLinks(store, port).advance()
        assertFalse(store.journal().getJSONArray("available").getJSONObject(0).getBoolean("sent"))
        DeviceLibraryLinks(store, port).advance()
        DeviceLibraryLinks(store, port).advance()
        assertEquals(2, sent)
        assertEquals(1, verifies)
        assertTrue(store.journal().getJSONArray("available").getJSONObject(0).getBoolean("sent"))
        assertFalse(port.operations.contains("meshDeviceAccessRegister"))
    }

    @Test fun failedOrChangedAccountVerificationCannotPublishAvailability() = runBlocking {
        for (changeAccount in listOf(false, true)) {
            val store = Store(); val port = Port().apply { current = owner }
            port.exchange = { operation, fields, _ ->
                when (operation) {
                    "meshLibraryLinkRoute" -> route
                    "meshLibraryLinkStatus" -> JSONObject().put("notices", JSONArray())
                    "meshLibraryLinkExchange" -> {
                        assertEquals(0, fields.getJSONArray("availableRoutes").length())
                        JSONObject().put("routes", JSONArray().put(route))
                    }
                    "libraries" -> {
                        if (!changeAccount) error("Authorization removed")
                        port.current = owner.copy(userId = "other")
                        JSONObject().put("Items", JSONArray())
                    }
                    else -> error("Unexpected $operation")
                }
            }
            runCatching { DeviceLibraryLinks(store, port).advance() }
            assertNull(store.record.journal?.let(::JSONObject)?.optJSONArray("available"))
            assertFalse(port.operations.contains("meshDeviceAccessRegister"))
        }
    }

    @Test fun availableReceiptCompletesOriginalIntentBeforeAcknowledgement() = runBlocking {
        val store = Store(); val port = Port().apply { current = owner }; val consent = handoffConsent()
        val notice = JSONObject().put("peer", peer.json()).put("route", route).put("recipientFingerprint", "08".repeat(32))
        port.exchange = { operation, _, _ ->
            when (operation) {
                "meshLibraryLinkRoute" -> route
                "meshLibraryLinkStatus" -> JSONObject().put("notices", JSONArray()).put("available", JSONArray().put(notice))
                "meshLibraryLinkAcknowledgeAvailability" -> {
                    assertFalse(consent.pending())
                    assertFalse(consent.authorize(JSONObject(notice.toString()).put("registrationId", registration), owner.scope))
                    JSONObject()
                }
                "meshLibraryLinkExchange" -> JSONObject().put("routes", JSONArray())
                else -> error("Unexpected $operation")
            }
        }
        DeviceLibraryLinks(store, port, handoffs = consent).advance()
        assertFalse(consent.pending())
        assertTrue(port.operations.contains("meshLibraryLinkAcknowledgeAvailability"))
        assertFalse(port.operations.contains("meshDeviceAccessApprove"))
    }

    @Test fun differentLibraryKeepsOriginalSelectedAccountAndBindsReceiverScope() = runBlocking {
        val primary = owner.copy(userId = "primary")
        val primaryRoute = JSONObject(route.toString()).put("userId", "primary").put("routeId", "22".repeat(32))
        val saved = journal(); saved.getJSONArray("receivers").getJSONObject(0).put("ownerScope", primary.scope)
        val store = Store().apply { record = MeshRecord(1, saved.toString(), null) }
        val port = Port().apply { current = primary }
        port.exchange = { operation, _, _ ->
            when (operation) {
                "meshLibraryLinkRoute" -> primaryRoute
                "meshLibraryLinkStatus" -> JSONObject().put("notices", JSONArray())
                "meshDeviceAccessResolve" -> JSONObject().put("kind", "approved").put("requestId", request)
                    .put("registrationId", registration).put("session", JSONObject())
                "meshDeviceAccessSessionPrepare" -> JSONObject().put("deviceSeed", seed).put("userId", "account").put("sessionId", "secondary")
                "meshLibraryLinkExchange" -> JSONObject().put("routes", JSONArray())
                else -> error("Unexpected $operation")
            }
        }
        DeviceLibraryLinks(store, port).advance()
        assertTrue(port.accepted); assertEquals(primary, port.current)
        assertEquals("connected", store.journal().getJSONArray("receivers").getJSONObject(0).getString("state"))
        val changed = Port().apply { current = owner }
        val pending = Store().apply { record = MeshRecord(1, saved.toString(), null) }
        changed.exchange = { operation, _, _ -> when (operation) {
            "meshLibraryLinkRoute" -> route
            "meshLibraryLinkStatus" -> JSONObject().put("notices", JSONArray())
            "meshLibraryLinkExchange" -> JSONObject().put("routes", JSONArray())
            else -> error("Must not adopt under a changed owner")
        } }
        DeviceLibraryLinks(pending, changed).advance()
        assertFalse(changed.accepted); assertFalse(changed.operations.contains("meshDeviceAccessResolve"))
    }

    @Test fun cancelledInFlightApprovalUsesOriginalCredentialAndExactWithdrawalAfterRestart() = runBlocking {
        val store = Store(); val consent = handoffConsent()
        consent.offers(listOf(peer), owner.scope, route)
        val notice = JSONObject().put("peer", peer.json()).put("route", route).put("requestId", request)
            .put("registrationId", registration).put("recipientFingerprint", "08".repeat(32))
        assertTrue(consent.authorize(notice, owner.scope))
        val journal = journal(receiver = false)
        journal.getJSONArray("approvals").put(JSONObject().put("notice", notice).put("requestId", "09".repeat(32))
            .put("issuerScope", owner.scope).put("approved", false))
        store.record = MeshRecord(1, journal.toString(), null)
        consent.cancelPeer(peer)
        val other = owner.copy(userId = "different", meshSessionId = "other")
        val port = Port().apply { current = other; originals = listOf(owner) }
        val sent = mutableListOf<String>(); var attempts = 0
        port.exchange = { operation, fields, captured ->
            when (operation) {
                "meshDeviceAccessWithdraw" -> {
                    assertEquals(owner, captured); sent += fields.toString(); attempts++
                    assertFalse(consent.withdrawalScopes().isEmpty())
                    if (attempts == 1) error("Reply lost")
                    if (attempts == 2) store.reject = true
                    JSONObject().put("state", "removed").put("registrationId", fields.getString("registrationId"))
                        .put("recipientFingerprint", if (attempts == 3) "ff".repeat(32) else fields.getString("recipientFingerprint"))
                }
                "meshLibraryLinkRoute" -> JSONObject(route.toString()).put("userId", "different")
                "meshLibraryLinkStatus" -> JSONObject().put("notices", JSONArray())
                "meshLibraryLinkExchange" -> JSONObject().put("routes", JSONArray())
                else -> error("Unexpected $operation")
            }
        }
        repeat(2) {
            val worker = DeviceLibraryLinks(store, port, handoffs = consent)
            assertTrue(worker.hasPending())
            assertTrue(runCatching { worker.advance() }.isFailure)
        }
        store.reject = false
        val invalid = DeviceLibraryLinks(store, port, handoffs = consent)
        assertTrue(runCatching { invalid.advance() }.isFailure)
        assertFalse(store.journal().getJSONArray("approvals").getJSONObject(0).optBoolean("withdrawn"))
        assertFalse(consent.withdrawalScopes().isEmpty())
        val resumed = DeviceLibraryLinks(store, port, handoffs = consent)
        resumed.advance()
        assertEquals(4, sent.size); assertEquals(1, sent.distinct().size)
        assertTrue(store.journal().getJSONArray("approvals").getJSONObject(0).getBoolean("withdrawn"))
        assertTrue(consent.withdrawalScopes().isEmpty()); assertFalse(resumed.hasPending())
        assertFalse(port.operations.contains("meshDeviceAccessApprove"))
    }

    @Test fun everyOriginalLibraryMustFinishAndLaterAccountsCannotJoinConsent() {
        val handoffs = DeviceLibraryHandoffs(Store())
        val second = owner.copy(userId = "second", meshSessionId = "second-session")
        val unrelated = owner.copy(userId = "late", meshSessionId = "late-session")
        val pairing = "20".repeat(16)
        handoffs.beginScopes(pairing, listOf(owner.scope, second.scope)); handoffs.peerSaved(pairing, peer)
        handoffs.beginScopes(pairing, listOf(unrelated.scope))
        assertEquals(0, handoffs.offers(listOf(peer), unrelated.scope, route).length())
        handoffs.offers(listOf(peer), owner.scope, route)
        val first = JSONObject().put("peer", peer.json()).put("route", route).put("registrationId", registration)
            .put("recipientFingerprint", "08".repeat(32))
        assertTrue(handoffs.authorize(first, owner.scope)); handoffs.approved(first, owner.scope)
        assertTrue(handoffs.pending(pairing))
        val secondRoute = JSONObject(route.toString()).put("userId", "second").put("routeId", "22".repeat(32))
        handoffs.offers(listOf(peer), second.scope, secondRoute)
        assertTrue(handoffs.available(JSONObject().put("peer", peer.json()).put("route", secondRoute)
            .put("recipientFingerprint", "08".repeat(32)), second.scope))
        assertFalse(handoffs.pending(pairing))
    }

    @Test fun onlyExactApprovedReceiptCanCompleteOriginalConsent() = runBlocking {
        val store = Store().apply { record = MeshRecord(1, journal(receiver = false).toString(), null) }
        val port = Port().apply { current = owner }; val consent = handoffConsent()
        val notice = JSONObject().put("peer", peer.json()).put("route", route).put("requestId", request)
            .put("registrationId", registration).put("recipientFingerprint", "08".repeat(32))
        var response = JSONObject()
        port.exchange = { operation, _, _ -> when (operation) {
            "meshLibraryLinkRoute" -> route
            "meshLibraryLinkStatus" -> JSONObject().put("notices", JSONArray().put(notice))
            "meshRequestIdCreate" -> JSONObject().put("requestId", "09".repeat(32))
            "meshDeviceAccessApprove" -> response
            "meshLibraryLinkAcknowledge" -> JSONObject()
            else -> error("Unexpected $operation")
        } }
        val exact = JSONObject().put("state", "approved").put("registrationId", registration)
            .put("recipientFingerprint", "08".repeat(32))
        for (wrong in listOf(JSONObject(), JSONObject(exact.toString()).put("state", "pending"),
            JSONObject(exact.toString()).put("registrationId", "aa".repeat(32)),
            JSONObject(exact.toString()).put("recipientFingerprint", "bb".repeat(32)))) {
            response = wrong
            assertTrue(runCatching { DeviceLibraryLinks(store, port, handoffs = consent).advance() }.isFailure)
            assertFalse(store.journal().getJSONArray("approvals").getJSONObject(0).getBoolean("approved"))
            assertTrue(consent.pending("20".repeat(16)))
            assertFalse(port.operations.contains("meshLibraryLinkAcknowledge"))
        }
        response = exact
        DeviceLibraryLinks(store, port, handoffs = consent).advance()
        assertTrue(store.journal().getJSONArray("approvals").getJSONObject(0).getBoolean("approved"))
        assertFalse(consent.pending("20".repeat(16)))
    }

    @Test fun firstOwnLibrarySelectionContinuesOtherRoutesAndSurvivesFailedJournalCommit() = runBlocking {
        for (crashAfterAdoption in listOf(false, true)) {
            val store = Store(); val port = Port()
            val saved = journal()
            val second = JSONObject(saved.getJSONArray("receivers").getJSONObject(0).toString())
                .put("route", JSONObject(route.toString()).put("routeId", "12".repeat(32)).put("userId", "second"))
                .put("requestId", "13".repeat(32)).put("registrationId", "14".repeat(32))
            saved.getJSONArray("receivers").put(second)
            store.record = MeshRecord(1, saved.toString(), null)
            val adopted = mutableListOf<String>(); val resolved = mutableListOf<String>()
            val primary = Account("https://library.example", "account", "", "recipient", "first-created-session")
            port.onAccept = { session, _, expected ->
                assertEquals(port.current?.scope, expected)
                adopted += session.getString("sessionId")
                if (port.current == null) {
                    port.current = primary
                    if (crashAfterAdoption) store.reject = true
                }
            }
            port.exchange = { operation, fields, _ -> when (operation) {
                "meshLibraryLinkRoute" -> route
                "meshLibraryLinkStatus" -> JSONObject().put("notices", JSONArray())
                "meshLibraryLinkExchange" -> JSONObject().put("routes", JSONArray())
                "meshDeviceAccessResolve" -> {
                    resolved += fields.getString("requestId")
                    JSONObject().put("kind", "approved").put("requestId", fields.getString("requestId"))
                        .put("registrationId", fields.getString("registrationId")).put("session", JSONObject())
                }
                "meshDeviceAccessSessionPrepare" -> JSONObject().put("deviceSeed", seed).put("deviceId", "recipient")
                    .put("userId", fields.getString("userId")).put("apiOrigin", "https://library.example")
                    .put("sessionId", if (fields.getString("userId") == "account") "first-created-session" else "second-created-session")
                else -> error("Unexpected $operation")
            } }
            val first = DeviceLibraryLinks(store, port)
            if (crashAfterAdoption) {
                assertTrue(runCatching { first.advance() }.isFailure)
                assertEquals("connecting", store.journal().getJSONArray("receivers").getJSONObject(0).getString("state"))
                assertTrue(store.journal().getJSONArray("receivers").getJSONObject(1).isNull("ownerScope"))
                store.reject = false
                val interrupted = store.journal().put("lookups", JSONArray().put(JSONObject().put("state", "resolved")
                    .put("code", "MC1-FIXTURE").put("peer", peer.json()).put("deviceSeed", seed)
                    .put("ownerScope", JSONObject.NULL).put("issuerScopes", JSONArray())))
                store.record = MeshRecord(store.record.revision + 1, interrupted.toString(), null)
                DeviceLibraryLinks(store, port).advance()
                assertEquals("connected", store.journal().getJSONArray("lookups").getJSONObject(0).getString("state"))
                assertEquals(0, store.journal().getJSONArray("lookups").getJSONObject(0).getJSONArray("issuerScopes").length())
            } else first.advance()
            assertEquals(primary, port.current)
            assertEquals(listOf("first-created-session", "second-created-session"), adopted)
            assertEquals(listOf(request, "13".repeat(32)), resolved)
            for (i in 0..1) {
                val item = store.journal().getJSONArray("receivers").getJSONObject(i)
                assertEquals("connected", item.getString("state")); assertEquals(primary.scope, item.getString("ownerScope"))
            }
        }
    }

}
