package org.bluefin.android

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import java.util.ArrayDeque

class DeviceLinkCoordinatorTest {
    @Test fun sixCharacterLocatorIsSeparateFromApprovalAndPrivateCodes() {
        var entry = ""
        for (key in "ab!c--123") entry = deviceCodeEntry(entry + key, entry)
        assertEquals("ABC-123", entry)
        assertEquals("ABC1-234", deviceCodeEntry(entry + "4", entry))
        assertEquals(entry, deviceCodeEntry("abc123", ""))
        assertEquals("ABC123", normalizeDeviceLocator(entry))
        assertNull(normalizeLibraryShortCode(entry))
        assertNull(normalizeDeviceLinkManualCode(entry))
        assertNull(normalizeDeviceLocator("ABCD-1234"))
        assertTrue(deviceLinkUsesRelays("meshDeviceLinkMatchStart"))
    }

    @Test fun threeDigitsStayTextAndNeverBecomeLibraryOrPrivateCodes() {
        for (n in 0..999) {
            val locator = n.toString().padStart(3, '0')
            val typed = locator.fold("") { previous, key -> deviceCodeEntry(previous + key, previous) }
            assertEquals(locator, typed)
            assertEquals(locator, deviceCodeEntry(" $locator ", ""))
            assertEquals(locator, normalizeDeviceLocator(typed))
            assertEquals(locator, displayDeviceLocator(locator))
            assertNull(normalizeLibraryShortCode(locator))
            assertNull(normalizeDeviceLinkManualCode(locator))
        }
        assertEquals("007-123", deviceCodeEntry("007123", ""))
        assertEquals("007123", normalizeDeviceLocator("007-123"))
        assertEquals("ABCD-1234", deviceCodeEntry("abcd1234", ""))
        assertEquals("ABCD1234", normalizeLibraryShortCode("ABCD-1234"))
        assertEquals("ABCD1234", normalizeDeviceLocator("ABCD-1234", legacyPeer = true))
        assertNull(normalizeDeviceLocator("007", legacyPeer = true))
    }

    @Test fun replacingAnInvitationNeverExtractsALocatorFromMalformedInput() {
        for (raw in listOf("0-07", "0 07", "007!", "００７", "00７", "007x", "0070", "007-",
            "O07", "0I7", "0L7", "007".padStart(33), "007" + "!".repeat(meshTextLimit))) {
            assertNull(normalizeDeviceLocator(raw))
            for (previous in listOf("", invite.link)) {
                assertNull(normalizeDeviceLocator(deviceCodeEntry(raw, previous)))
            }
        }
        for (input in listOf(invite.code, invite.link, invite.browserLink(1)!!,
            "mesh-connect://invite/" + invite.code, manual)) {
            assertEquals(input, deviceCodeEntry(input, "x".repeat(input.length + 1)))
            assertNull(normalizeDeviceLocator(input))
        }
        assertEquals("007", deviceCodeEntry("007", invite.link))
        val typed = manual.replace("-", "").fold("") { previous, key -> deviceCodeEntry(previous + key, previous) }
        assertEquals(normalizeDeviceLinkManualCode(manual), normalizeDeviceLinkManualCode(typed))
    }

    private val seed = "01".repeat(32)
    private val peer = DeviceLinkPeer("02".repeat(32), "03".repeat(32))
    private val other = DeviceLinkPeer("04".repeat(32), "05".repeat(32))
    private val invite = DeviceLinkInvite("MC1-LOCAL-SHAPE-FIXTURE", "bluefin://connect/MC1-LOCAL-SHAPE-FIXTURE",
        "06".repeat(32), 181_000)
    private val manual = "01234-56789-ABCDE-FGHJK-MNPQRS"
    private class Store : MeshStore {
        var value = MeshRecord()
        var writes = 0
        var rejectAt: Int? = null
        override fun load() = value
        override fun compareAndSet(expectedRevision: Long, journal: String?, session: String?): MeshRecord {
            writes++
            check(writes != rejectAt && value.revision == expectedRevision) { "Synthetic durability failure" }
            return MeshRecord(expectedRevision + 1, journal, session).also { value = it }
        }
        fun profile() = value.journal?.let { DeviceLinkProfile.parse(JSONObject(it)) }
    }
    private inner class Port : DeviceLinkPort {
        var identityCalls = 0
        var manualLookups = 0
        var onMatch: (String, JSONObject) -> JSONObject = { _, _ -> error("Unexpected locator lookup") }
        override fun match(operation: String, fields: JSONObject): JSONObject =
            onMatch(operation, deviceLinkRequestFields(operation, fields))
        var onResolve: () -> Unit = {}
        var issueCalls = 0
        val issuedLifetimes = mutableListOf<DeviceLinkCodeLifetime>()
        var loseIssue = false
        var inspectionService = "bluefin/device-link/2"
        var statusReply = DeviceLinkReply("issued", invitation = invite)
        var failNextStatus = false
        val statusRequests = mutableListOf<String>()
        val persistedSnapshots = mutableListOf<String>()
        val restoredSnapshots = mutableListOf<String?>()
        var beforePersisted: ((String) -> Unit)? = null
        val retireReplies = ArrayDeque<DeviceLinkReply>()
        val retired = mutableListOf<DeviceLinkPeer?>()
        val claims = mutableListOf<Pair<String, DeviceLinkIncoming>>()
        val claimReplies = mutableMapOf<String, DeviceLinkReply>()
        var loseAck = false
        var beforeClaim: ((String, DeviceLinkIncoming) -> Unit)? = null
        var beforeRetire: ((DeviceLinkPeer?) -> Unit)? = null
        val appearances = mutableListOf<Boolean>()
        override fun identity(): String { identityCalls++; return seed }
        override fun inspect(code: String) = DeviceLinkInspection(invite.code, inspectionService, invite.expiresAtUnixMs)
        override fun resolveManual(seed: String, code: String): DeviceLinkInspection {
            assertEquals(this@DeviceLinkCoordinatorTest.seed, seed)
            assertEquals(manual.replace("-", ""), code)
            manualLookups++
            onResolve()
            return inspect(invite.code)
        }
        override fun issue(seed: String, requestId: String, lifetime: DeviceLinkCodeLifetime): DeviceLinkReply {
            assertEquals(this@DeviceLinkCoordinatorTest.seed, seed); assertTrue(deviceLinkRequestId(requestId))
            issueCalls++
            issuedLifetimes += lifetime
            if (loseIssue) error("Synthetic lost Issue reply")
            return statusReply
        }
        override fun status(seed: String, requestId: String): DeviceLinkReply {
            statusRequests += requestId
            if (failNextStatus) { failNextStatus = false; error("Synthetic network interruption") }
            return statusReply
        }
        override fun savedStatus(seed: String, requestId: String, issuerState: String?): DeviceLinkReply {
            restoredSnapshots += issuerState
            return status(seed, requestId)
        }
        override fun persisted(seed: String, requestId: String, issuerState: String): DeviceLinkReply {
            beforePersisted?.invoke(issuerState)
            persistedSnapshots += issuerState
            return statusReply
        }
        override fun retire(seed: String, requestId: String, savedPeer: DeviceLinkPeer?): DeviceLinkReply {
            retired += savedPeer; beforeRetire?.invoke(savedPeer)
            return if (retireReplies.isEmpty()) DeviceLinkReply("retired", replaceable = true) else retireReplies.removeFirst()
        }
        override fun claim(seed: String, pending: DeviceLinkIncoming, operation: String): DeviceLinkReply {
            claims += operation to pending
            beforeClaim?.invoke(operation, pending)
            if (operation == "meshDeviceLinkClaimAcknowledge" && loseAck) error("Synthetic lost acknowledgement")
            return claimReplies[operation] ?: when (operation) {
                "meshDeviceLinkClaimPrepare" -> DeviceLinkReply("prepared", peer)
                else -> DeviceLinkReply("confirmed", peer)
            }
        }
        override fun qr(code: String, dark: Boolean): ByteArray {
            assertEquals(invite.code, code); appearances += dark
            return byteArrayOf(1, 2, 3)
        }
    }
    private fun coordinator(store: Store, port: Port): DeviceLinkCoordinator {
        var counter = 1
        return DeviceLinkCoordinator(DeviceLinkLedger(store), port, clock = { 1_000 },
            requestId = { ("%032x").format(counter++) }, automaticObservation = false)
    }

    @Test fun remoteRequiresCurrentSavedPinAndUsableApprovedRoute() = runBlocking {
        val store = Store()
        val links = coordinator(store, Port())
        val route = DevicePeerRoute(peer, directAddresses = listOf("192.0.2.1:443"))
        val saved = DeviceLinkProfile(seed).remember(peer, route)
        fun replace(profile: DeviceLinkProfile) {
            store.compareAndSet(store.value.revision, profile.json().toString(), null)
        }
        replace(saved)
        val selected = links.remoteTargets().single()
        replace(saved.copy(meshEnabled = false))
        assertTrue(links.remoteTargets().isEmpty())
        replace(saved)
        var started = false
        assertTrue(runCatching {
            links.withRemoteLink(selected, {}) { started = true; true }
        }.isFailure)
        assertFalse(started)
        replace(saved.copy(peerRoutes = listOf(DevicePeerRoute(peer))))
        assertTrue(links.remoteTargets().isEmpty())
        replace(saved.copy(peerRoutes = listOf(route.copy(relayUrls = listOf("https://relay.example.org/")))))
        assertTrue(links.remoteTargets().isEmpty())
        replace(DeviceLinkProfile(seed, incoming = DeviceLinkIncoming("09".repeat(16),
            "MC1-SYNTHETIC", "confirming", peer, libraryPeerAddress = route)))
        assertTrue(links.remoteTargets().isEmpty())
    }

    @Test fun forgettingPeerRevokesLiveViewerBeforeRemoval() = runBlocking {
        val store = Store()
        val route = DevicePeerRoute(peer, directAddresses = listOf("192.0.2.1:443"))
        store.compareAndSet(0, DeviceLinkProfile(seed).remember(peer, route).json().toString(), null)
        val links = coordinator(store, Port())
        val selected = links.remoteTargets().single()
        var revoked = false
        links.withRemoteLink(selected, {
            assertTrue(peer in checkNotNull(store.profile()).peers)
            revoked = true
        }) {
            runBlocking { links.forget(peer) }
            revoked
        }
        assertTrue(revoked)
        assertTrue(links.remoteTargets().isEmpty())
    }

    @Test fun connectionKeepsObservingBeyondTheOldThreeMinuteScreenWindow() = runBlocking {
        val store = Store(); val port = Port()
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        val ticks = Channel<Unit>(Channel.UNLIMITED)
        val waiting = Channel<Long>(Channel.UNLIMITED)
        try {
            val state = DeviceLinkCoordinator(DeviceLinkLedger(store), port, clock = { 1_000 },
                requestId = { "09".repeat(16) }, observerScope = scope,
                waitForObservation = { waiting.send(it); ticks.receive() })
            state.showCode(DeviceLinkCodeLifetime.TwoHours)
            withTimeout(5_000) {
                repeat(205) {
                    waiting.receive()
                    ticks.send(Unit)
                }
                waiting.receive()
            }
            assertEquals(205, port.statusRequests.size)
            assertEquals(1, port.statusRequests.distinct().size)
            assertEquals(1, port.issueCalls)
            assertNotNull(store.profile()!!.outgoing)
        } finally { scope.cancel() }
    }

    @Test fun transientNetworkFailureRetriesTheSavedConnectionWithoutAVisibleScreen() = runBlocking {
        val store = Store(); val port = Port()
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        val ticks = Channel<Unit>(Channel.UNLIMITED)
        val waiting = Channel<Long>(Channel.UNLIMITED)
        try {
            val state = DeviceLinkCoordinator(DeviceLinkLedger(store), port, clock = { 1_000 },
                requestId = { "09".repeat(16) }, observerScope = scope,
                waitForObservation = { waiting.send(it); ticks.receive() })
            state.showCode()
            val request = store.profile()!!.outgoing!!.requestId
            withTimeout(5_000) {
                waiting.receive()
                port.failNextStatus = true
                ticks.send(Unit)
                waiting.receive()
                ticks.send(Unit)
                waiting.receive()
            }
            assertEquals(listOf(request, request), port.statusRequests)
            assertEquals(request, store.profile()!!.outgoing!!.requestId)
            assertEquals(1, port.issueCalls)
        } finally { scope.cancel() }
    }

    private fun saveStep(attempt: Int, consume: Boolean = false) = JSONObject().put("state", "waiting")
        .put("saveMatch", JSONObject().put("attempt", attempt).put("consume", consume))

    @Test fun interruptedOffersShareOneDurableBudgetAndPreserveTheInvitation() = runBlocking {
        val store = Store()
        val port = Port()
        coordinator(store, port).showCode()
        var starts = 0
        port.onMatch = { operation, fields ->
            when (operation) {
                "meshDeviceLinkMatchStart" -> {
                    assertEquals(starts, fields.getInt("numericAttempts"))
                    saveStep(++starts).put("locator", "007")
                }
                "meshDeviceLinkMatchPoll" -> {
                    assertEquals(starts, fields.getJSONObject("savedMatch").getInt("attempt"))
                    assertEquals(starts, store.profile()!!.outgoing!!.numericAttempts)
                    error("Synthetic lost reply")
                }
                else -> JSONObject()
            }
        }
        repeat(6) {
            assertTrue(runCatching { coordinator(store, port).offerLocator(invite.handle, {}, { false }) }.isFailure)
        }
        assertEquals(5, starts)
        assertEquals(invite, store.profile()!!.outgoing!!.invite)
        val saved = store.profile()!!.outgoing!!.json()
        saved.remove("numericAttempts")
        assertNull(DeviceLinkOutgoing.parse(saved).numericAttempts)
        saved.put("numericAttempts", "0")
        assertNull(DeviceLinkOutgoing.parse(saved).numericAttempts)
    }

    @Test fun rejectedAttemptSaveNeverAcknowledgesTheMatcher() = runBlocking {
        val store = Store()
        val port = Port()
        val state = coordinator(store, port)
        state.showCode()
        store.rejectAt = store.writes + 1
        var polls = 0
        port.onMatch = { operation, _ ->
            when (operation) {
                "meshDeviceLinkMatchStart" -> saveStep(1).put("locator", "007")
                "meshDeviceLinkMatchPoll" -> { polls++; error("unexpected receipt") }
                else -> JSONObject()
            }
        }
        assertTrue(runCatching { state.offerLocator(invite.handle, {}, { false }) }.isFailure)
        assertEquals(0, polls)
        assertEquals(0, store.profile()!!.outgoing!!.numericAttempts)
    }

    @Test fun locatorOfferAndLookupPreserveFullComparisonAndClaimOnlyThePrivateInvitation() = runBlocking {
        for (locator in listOf("000", "007", "ABC123", "ABCD1234")) {
            for (offering in listOf(true, false)) {
                val store = Store()
                val port = Port()
                val state = coordinator(store, port)
                val events = mutableListOf<String>()
                var request = ""
                port.onMatch = { operation, fields ->
                    assertEquals(seed, fields.getString("deviceSeed"))
                    when (operation) {
                        "meshDeviceLinkMatchStart" -> {
                            events += "start"
                            request = fields.getString("requestId")
                            if (offering) {
                                assertEquals(invite.handle, fields.getString("handle"))
                                assertFalse(fields.has("code"))
                            } else {
                                assertEquals(locator, fields.get("code"))
                                assertFalse(fields.has("handle"))
                            }
                            if (offering) {
                                assertEquals(0, fields.getInt("numericAttempts"))
                                assertEquals(store.profile()!!.outgoing!!.requestId, fields.getString("issuerRequestId"))
                                saveStep(1).put("locator", locator)
                            } else JSONObject().put("state", "waiting").put("comparison", "0ABC 1234")
                        }
                        "meshDeviceLinkMatchPoll" -> {
                            assertEquals(request, fields.getString("requestId"))
                            assertTrue(port.claims.isEmpty())
                            if (fields.has("savedMatch")) {
                                val change = fields.getJSONObject("savedMatch")
                                assertEquals(1, change.getInt("attempt"))
                                if (change.getBoolean("consume")) {
                                    assertNull(store.profile()!!.outgoing!!.numericAttempts)
                                    JSONObject().put("state", "matched")
                                } else {
                                    assertEquals(1, store.profile()!!.outgoing!!.numericAttempts)
                                    JSONObject().put("state", "waiting").put("comparison", "0ABC 1234")
                                }
                            } else {
                                events += "poll"
                                assertEquals("0ABC 1234", fields.getString("comparison"))
                                assertTrue(fields.getBoolean("confirmed"))
                                if (offering) saveStep(1, true)
                                else JSONObject().put("state", "matched").put("code", invite.code)
                            }
                        }
                        "meshDeviceLinkMatchStop" -> {
                            events += "stop"
                            assertEquals(request, fields.getString("requestId"))
                            JSONObject()
                        }
                        else -> error("Unexpected operation")
                    }
                }
                val review: suspend (String) -> Boolean = {
                    assertEquals("0ABC 1234", it)
                    events += "review"
                    true
                }
                if (offering) {
                    state.showCode()
                    var published = ""
                    state.offerLocator(invite.handle, { published = it }, review)
                    assertEquals(locator, published)
                    assertTrue(port.claims.isEmpty())
                    assertEquals(invite, store.profile()!!.outgoing!!.invite)
                    assertTrue(runCatching { coordinator(store, port).offerLocator(invite.handle, {}, review) }.isFailure)
                } else {
                    val view = state.receiveManualCode(displayDeviceLocator(locator), review, legacyPeer = locator.length == 8)
                    assertEquals(listOf(peer), view.peers)
                    assertEquals(3, port.claims.size)
                    assertTrue(port.claims.all { it.second.code == invite.code })
                }
                assertEquals(listOf("start", "review", "poll", "stop"), events)
                assertEquals(0, port.manualLookups)
            }
        }
    }

    @Test fun matchedReplyCannotReplaceConsentOrOutliveTheSelectedDraft() = runBlocking {
        for (case in listOf("decline", "missing comparison", "changed draft", "account invitation")) {
            val store = Store()
            val port = Port()
            if (case == "account invitation") port.inspectionService = "bluefin/connect/1"
            var stopped = false
            port.onMatch = { operation, fields ->
                when (operation) {
                    "meshDeviceLinkMatchStart" -> if (case == "missing comparison") {
                        JSONObject().put("state", "matched").put("code", invite.code)
                    } else JSONObject().put("state", "waiting").put("comparison", "0ABC 1234")
                    "meshDeviceLinkMatchPoll" -> {
                        assertEquals(case != "decline", fields.getBoolean("confirmed"))
                        JSONObject().put("state", "matched").put("code", invite.code)
                    }
                    "meshDeviceLinkMatchStop" -> { stopped = true; JSONObject() }
                    else -> error("Unexpected operation")
                }
            }
            val state = coordinator(store, port)
            assertTrue(runCatching {
                state.receiveManualCode("007", { case != "decline" }) { case != "changed draft" }
            }.isFailure)
            assertTrue(stopped)
            assertTrue(port.claims.isEmpty())
            assertNull(store.profile()!!.incoming)
        }
    }

    @Test fun manualCodeSurvivesRefreshAndUpgradesOldJournalWithoutChangingQr() = runBlocking {
        val store = Store(); val port = Port()
        val first = coordinator(store, port)
        first.showCode()
        val request = store.profile()!!.outgoing!!.requestId
        val issued = invite.copy(manualCode = manual)
        port.statusReply = DeviceLinkReply.parse(JSONObject().put("state", "issued")
            .put("invitation", issued.json()), true)
        val resumed = coordinator(store, port)
        assertEquals(issued, resumed.refresh().invitation)
        assertEquals(issued, store.profile()!!.outgoing!!.invite)
        assertEquals(request, store.profile()!!.outgoing!!.requestId)
        resumed.qr(issued, false); resumed.qr(issued, true)
        assertEquals(listOf(false, true), port.appearances)
        assertEquals(1, port.issueCalls)
        port.statusReply = DeviceLinkReply("issued", invitation = issued.copy(manualCode = "1".repeat(26)))
        assertTrue(runCatching { resumed.refresh() }.isFailure)
        assertEquals(issued, store.profile()!!.outgoing!!.invite)
    }

    @Test fun manualCodeResolvesOnceAndResumesTheFullClaimWithOriginalConsent() = runBlocking {
        val store = Store(); val port = Port()
        val scopes = listOf("original-library", "also-approved")
        val consent = mutableListOf<List<String>>()
        val state = DeviceLinkCoordinator(DeviceLinkLedger(store), port, clock = { 1_000 },
            requestId = { "09".repeat(16) }, automaticObservation = false,
            libraryConsentScopes = { scopes }, pairingStartedScopes = { _, values -> consent += values })
        port.beforeClaim = { _, pending ->
            assertEquals(invite.code, pending.code)
            assertEquals(invite.code, store.profile()!!.incoming!!.code)
            assertEquals(listOf(scopes), consent)
        }
        port.loseAck = true
        assertTrue(runCatching { state.receiveManualCode("  ol234 56789-abcde-fghjk-mnpqrs ") }.isFailure)
        assertEquals("acknowledging", store.profile()!!.incoming!!.phase)
        port.loseAck = false
        assertEquals(listOf(peer), coordinator(store, port).resume().peers)
        assertEquals(1, port.manualLookups)
        assertEquals(listOf("meshDeviceLinkClaimPrepare", "meshDeviceLinkClaimConfirm",
            "meshDeviceLinkClaimAcknowledge", "meshDeviceLinkClaimAcknowledge"), port.claims.map { it.first })
        assertNull(store.profile()!!.incoming)
    }

    @Test fun manualLookupCannotFollowChangedConsentOrStartAnAccountClaim() = runBlocking {
        val store = Store(); val port = Port()
        var scope = "first"
        val state = DeviceLinkCoordinator(DeviceLinkLedger(store), port, clock = { 1_000 },
            automaticObservation = false, libraryConsentScope = { scope },
            pairingStarted = { _, _ -> fail("Invalid input cannot start a pairing") })
        port.onResolve = { scope = "other" }
        assertTrue(runCatching { state.receiveManualCode(manual) }.isFailure)
        assertTrue(runCatching { state.receiveManualCode(manual) { false } }.isFailure)
        port.inspectionService = "bluefin/connect/1"
        assertTrue(runCatching { state.receiveManualCode(manual) }.isFailure)
        assertTrue(port.claims.isEmpty())
        assertNull(store.profile()!!.incoming)
    }

    @Test fun statusRefreshDoesNotDismissAManualLookupFailure() = runBlocking {
        val store = Store()
        val port = Port().apply { onResolve = { error("Could not reach the other device.") } }
        val ui = DeviceLinkUi(coordinator(store, port))
        ui.receiveManualCode(manual) { true }
        ui.refresh()
        assertEquals("Could not reach the other device.", ui.problem)
        assertNull(store.profile()!!.incoming)
        assertTrue(port.claims.isEmpty())
        port.onResolve = {}
        ui.receiveManualCode(manual) { true }
        assertNull(ui.problem)
        assertEquals(listOf(peer), ui.view!!.peers)
    }

    @Test fun manualBridgeAcceptsOnlyDeviceIdentityAndCode() {
        val operation = "meshDeviceLinkResolveManual"
        val port = NativeDeviceLinkPort { op, fields ->
            assertEquals(operation, op)
            assertTrue(deviceLinkUsesRelays(op))
            val input = deviceLinkRequestFields(op, fields)
            assertEquals(setOf("deviceSeed", "code"), input.keys().asSequence().toSet())
            assertEquals(seed, input.getString("deviceSeed"))
            assertEquals(manual, input.getString("code"))
            for (field in listOf("token", "mesh", "requestId", "relayAllowlist", "serverAddress")) {
                assertTrue(runCatching { deviceLinkRequestFields(op, JSONObject(fields.toString()).put(field, "private")) }.isFailure)
            }
            invite.json().put("service", "bluefin/device-link/2").put("accountLinked", false)
        }
        assertEquals(invite.code, port.resolveManual(seed, manual).code)
        assertNull(normalizeLibraryShortCode(manual))
        assertNull(normalizeDeviceLinkManualCode("ABCD-EFGH"))
        assertNull(normalizeDeviceLinkManualCode(invite.link))
        assertNull(normalizeDeviceLinkManualCode("U".repeat(26)))
    }

    @Test fun selectingALifetimeDoesNotReplaceAnExistingCode() = runBlocking {
        val store = Store()
        val port = Port()
        val state = coordinator(store, port)

        val issued = state.showCode(DeviceLinkCodeLifetime.TwoHours)
        val same = state.showCode(DeviceLinkCodeLifetime.FifteenMinutes)

        assertEquals(listOf(DeviceLinkCodeLifetime.TwoHours), port.issuedLifetimes)
        assertEquals(invite, issued.invitation)
        assertEquals(issued.invitation, same.invitation)
    }

    @Test fun lostIssueReplyRecoversTheSamePendingRequestWithoutAnotherIssue() = runBlocking {
        val store = Store(); val port = Port(); val one = coordinator(store, port)
        port.loseIssue = true
        assertTrue(runCatching { one.showCode() }.isFailure)
        val request = store.profile()!!.outgoing!!.requestId
        val two = coordinator(store, port)
        val recovered = two.resume()
        assertEquals(invite, recovered.invitation)
        assertEquals(request, store.profile()!!.outgoing!!.requestId)
        assertEquals(1, port.issueCalls)
        two.qr(invite, false); two.qr(invite, true); two.refresh()
        assertEquals(listOf(false, true), port.appearances)
        assertEquals(1, port.issueCalls)
        assertEquals(1, port.identityCalls)
    }

    @Test fun failedPendingWriteCannotIssueOrChangeIdentity() = runBlocking {
        val store = Store().apply { rejectAt = 2 }; val port = Port()
        assertTrue(runCatching { coordinator(store, port).showCode() }.isFailure)
        assertEquals(seed, store.profile()!!.seed)
        assertNull(store.profile()!!.outgoing)
        assertEquals(0, port.issueCalls)
    }

    @Test fun aClaimWinningDuringCloseIsPersistedBeforeListenerRetirement() = runBlocking {
        val store = Store(); val port = Port(); val state = coordinator(store, port)
        state.showCode()
        port.retireReplies.add(DeviceLinkReply("used", peer))
        port.retireReplies.add(DeviceLinkReply("used", peer))
        port.beforeRetire = { saved -> if (saved != null) {
            assertTrue(store.profile()!!.peers.contains(saved))
            assertEquals(saved, store.profile()!!.outgoing!!.peer)
        } }
        val closed = state.closeCode()
        assertNull(closed.invitation); assertTrue(closed.pending); assertEquals(listOf(peer), closed.peers)
        assertEquals(listOf(null, peer), port.retired)
        port.statusReply = DeviceLinkReply("used", peer)
        port.retireReplies.add(DeviceLinkReply("used", peer, replaceable = true))
        port.retireReplies.add(DeviceLinkReply("used", peer, replaceable = true))
        val settled = state.refresh()
        assertFalse(settled.pending); assertEquals(listOf(peer), settled.peers)
        assertEquals(1, port.issueCalls)
    }

    @Test fun failedPeerSaveNeverAcknowledgesRetirementAndRecoveryKeepsTheWinningPeer() = runBlocking {
        val store = Store(); val port = Port(); val state = coordinator(store, port)
        state.showCode()
        store.rejectAt = store.writes + 2 // closing marker succeeds; saving sealed peer fails.
        port.retireReplies.add(DeviceLinkReply("used", peer))
        assertTrue(runCatching { state.closeCode() }.isFailure)
        assertEquals(listOf<DeviceLinkPeer?>(null), port.retired)
        assertTrue(store.profile()!!.outgoing!!.closing)
        assertTrue(store.profile()!!.peers.isEmpty())
        store.rejectAt = null
        port.statusReply = DeviceLinkReply("used", peer)
        port.retireReplies.add(DeviceLinkReply("used", peer))
        port.retireReplies.add(DeviceLinkReply("used", peer, replaceable = true))
        val recovered = coordinator(store, port).resume()
        assertEquals(listOf(peer), recovered.peers); assertFalse(recovered.pending)
    }

    @Test fun claimPhasesCommitExactIdentityBeforeConfirmAndBeforeAcknowledge() = runBlocking {
        val store = Store(); val port = Port()
        port.beforeClaim = { op, pending ->
            assertEquals(pending, store.profile()!!.incoming)
            assertEquals(seed, store.profile()!!.seed)
            when (op) {
                "meshDeviceLinkClaimPrepare" -> assertEquals("preparing", pending.phase)
                "meshDeviceLinkClaimConfirm" -> {
                    assertEquals("confirming", pending.phase)
                    assertEquals(peer, pending.peer)
                    assertTrue(store.profile()!!.peers.isEmpty())
                }
                "meshDeviceLinkClaimAcknowledge" -> {
                    assertEquals("acknowledging", pending.phase)
                    assertEquals(listOf(peer), store.profile()!!.peers)
                }
            }
        }
        val result = coordinator(store, port).receive(invite.code)
        assertEquals(listOf(peer), result.peers); assertFalse(result.pending)
        assertEquals(listOf("meshDeviceLinkClaimPrepare", "meshDeviceLinkClaimConfirm", "meshDeviceLinkClaimAcknowledge"),
            port.claims.map { it.first })
        assertEquals(1, port.claims.map { it.second.requestId }.distinct().size)
        assertTrue(port.claims.all { it.second.code == invite.code })
    }

    @Test fun failedProvisionalPeerWriteCannotConfirm() = runBlocking {
        val store = Store().apply { rejectAt = 3 }; val port = Port()
        assertTrue(runCatching { coordinator(store, port).receive(invite.code) }.isFailure)
        assertEquals(listOf("meshDeviceLinkClaimPrepare"), port.claims.map { it.first })
        assertEquals("preparing", store.profile()!!.incoming!!.phase)
        assertTrue(store.profile()!!.peers.isEmpty())
        val request = store.profile()!!.incoming!!.requestId
        store.rejectAt = null
        val resumed = coordinator(store, port).resume()
        assertFalse(resumed.pending); assertEquals(listOf(peer), resumed.peers)
        assertTrue(port.claims.all { it.second.requestId == request })
    }

    @Test fun failedPromotionCannotAcknowledgeAndRetryUsesTheConfirmedPeer() = runBlocking {
        val store = Store().apply { rejectAt = 4 }; val port = Port()
        assertTrue(runCatching { coordinator(store, port).receive(invite.code) }.isFailure)
        assertFalse(port.claims.any { it.first == "meshDeviceLinkClaimAcknowledge" })
        assertEquals("confirming", store.profile()!!.incoming!!.phase)
        assertTrue(store.profile()!!.peers.isEmpty())
        store.rejectAt = null
        val resumed = coordinator(store, port).resume()
        assertFalse(resumed.pending); assertEquals(listOf(peer), resumed.peers)
        assertEquals(1, port.claims.count { it.first == "meshDeviceLinkClaimPrepare" })
    }

    @Test fun lostFinalAckRetainsPromotedPeerAndExpiredAckCanFinishWithoutNewClaim() = runBlocking {
        val store = Store(); val port = Port().apply { loseAck = true }
        assertTrue(runCatching { coordinator(store, port).receive(invite.code) }.isFailure)
        assertEquals(listOf(peer), store.profile()!!.peers)
        assertEquals("acknowledging", store.profile()!!.incoming!!.phase)
        port.loseAck = false
        port.claimReplies["meshDeviceLinkClaimAcknowledge"] = DeviceLinkReply("expired")
        val result = coordinator(store, port).resume()
        assertEquals(listOf(peer), result.peers); assertFalse(result.pending)
        assertEquals(1, port.claims.count { it.first == "meshDeviceLinkClaimPrepare" })
        assertEquals(1, port.claims.count { it.first == "meshDeviceLinkClaimConfirm" })
    }

    @Test fun conflictingConfirmationCannotReplaceTheProtectedProvisionalPeer() = runBlocking {
        val store = Store(); val port = Port()
        port.claimReplies["meshDeviceLinkClaimConfirm"] = DeviceLinkReply("confirmed", other)
        assertTrue(runCatching { coordinator(store, port).receive(invite.code) }.isFailure)
        assertEquals(peer, store.profile()!!.incoming!!.peer)
        assertEquals("confirming", store.profile()!!.incoming!!.phase)
        assertTrue(store.profile()!!.peers.isEmpty())
        assertFalse(port.claims.any { it.first == "meshDeviceLinkClaimAcknowledge" })
    }

    @Test fun expiryRequiresExplicitClearAndPreservesIdentityWithoutInventingSuccess() = runBlocking {
        val store = Store(); val port = Port()
        port.claimReplies["meshDeviceLinkClaimPrepare"] = DeviceLinkReply("expired")
        val state = coordinator(store, port)
        val expired = state.receive(invite.code)
        assertTrue(expired.pending && expired.expiredClaim); assertTrue(expired.peers.isEmpty())
        val before = port.claims.size
        state.resume(); assertEquals(before, port.claims.size)
        val cleared = state.clearExpiredClaim()
        assertFalse(cleared.pending); assertEquals(seed, store.profile()!!.seed)
        assertTrue(cleared.peers.isEmpty())
    }

    @Test fun passiveRefreshAndTypedMissingHostNeverCreateAnInvitation() = runBlocking {
        val store = Store(); val port = Port(); val state = coordinator(store, port)
        assertFalse(state.refresh().pending); assertEquals(0, port.identityCalls); assertEquals(0, port.issueCalls)
        state.showCode(); port.statusReply = DeviceLinkReply("unavailable")
        val afterRestart = coordinator(store, port).refresh()
        assertFalse(afterRestart.pending); assertNull(afterRestart.invitation)
        assertEquals(1, port.issueCalls); assertEquals(seed, store.profile()!!.seed)
    }

    @Test fun accountInvitesAndPrivateFieldsNeverEnterTheStandalonePort() = runBlocking {
        val store = Store(); val port = Port().apply { inspectionService = "bluefin/connect/1" }
        assertTrue(runCatching { coordinator(store, port).receive(invite.code) }.isFailure)
        assertTrue(port.claims.isEmpty()); assertNull(store.profile()!!.incoming)
        val valid = JSONObject().put("deviceSeed", seed).put("requestId", "09".repeat(16))
        for (field in listOf("token", "server", "userId", "cacheRoot", "mesh", "relayAllowlist", "clientPlatform"))
            assertTrue(runCatching { deviceLinkRequestFields("meshDeviceLinkRetire", JSONObject(valid.toString()).put(field, "private")) }.isFailure)
        assertTrue(runCatching { deviceLinkRequestFields("meshDeviceLinkClaim", valid) }.isFailure)
        assertFalse(deviceLinkRequestId("0".repeat(32))); assertFalse(deviceLinkRequestId("09".repeat(32)))
    }

    @Test fun replyDecoderRejectsClaimsWithoutPeerAndIssuedResponsesWithoutInvitation() {
        for (state in listOf("prepared", "pending", "confirmed"))
            assertTrue(runCatching { DeviceLinkReply.parse(JSONObject().put("state", state), false) }.isFailure)
        assertTrue(runCatching { DeviceLinkReply.parse(JSONObject().put("state", "issued"), true) }.isFailure)
        assertTrue(runCatching { DeviceLinkReply.parse(JSONObject().put("state", "unavailable").put("peer", peer.json()), true) }.isFailure)
        assertTrue(runCatching { DeviceLinkReply.parse(JSONObject().put("state", "used").put("peer", peer.json()).put("replaceable", "true"), true) }.isFailure)
    }

    @Test fun exactConfirmedRoutesAreSavedWithThePeerBeforeAcknowledgement() = runBlocking {
        val store = Store(); val port = Port()
        val route = DevicePeerRoute(peer, directAddresses = listOf("192.168.1.5:43210"))
        port.claimReplies["meshDeviceLinkClaimConfirm"] = DeviceLinkReply("confirmed", peer, peerAddress = route)
        port.beforeClaim = { operation, _ ->
            if (operation == "meshDeviceLinkClaimAcknowledge") assertEquals(listOf(route), store.profile()!!.peerRoutes)
        }
        coordinator(store, port).receive(invite.code)
        assertEquals(listOf(route), store.profile()!!.peerRoutes)
        assertEquals(listOf(peer), store.profile()!!.peers)
    }
    @Test fun issuerSnapshotIsDurableBeforeWireReceiptsAndRestoresWithoutChangingCode() = runBlocking {
        val store = Store(); val port = Port()
        val snapshot = JSONObject().put("revision", 1).put("fixture", "exact-issued-capsule").toString()
        port.statusReply = DeviceLinkReply("issued", invitation = invite, issuerState = snapshot)
        port.beforePersisted = { value ->
            assertEquals(value, store.profile()!!.outgoing!!.issuerState)
            assertEquals(seed, store.profile()!!.seed)
        }
        coordinator(store, port).showCode()
        assertEquals(listOf(snapshot), port.persistedSnapshots)
        val request = store.profile()!!.outgoing!!.requestId
        val restored = coordinator(store, port).refresh()
        assertEquals(invite, restored.invitation)
        assertEquals(snapshot, port.restoredSnapshots.last())
        assertEquals(request, store.profile()!!.outgoing!!.requestId)
        assertEquals(1, port.issueCalls)
    }

    @Test fun failedIssuerSnapshotSaveCannotReleaseAnyWireReceipt() = runBlocking {
        val store = Store().apply { rejectAt = 3 }
        val port = Port()
        val snapshot = JSONObject().put("revision", 1).toString()
        port.statusReply = DeviceLinkReply("issued", invitation = invite, issuerState = snapshot)
        assertTrue(runCatching { coordinator(store, port).showCode() }.isFailure)
        assertTrue(port.persistedSnapshots.isEmpty())
        assertNull(store.profile()!!.outgoing!!.invite)
        store.rejectAt = null
        coordinator(store, port).refresh()
        assertEquals(listOf(snapshot), port.persistedSnapshots)
        assertEquals(invite, store.profile()!!.outgoing!!.invite)
    }


    @Test fun issuerWithholdsFinalReceiptUntilNASApprovalIsDurable() = runBlocking {
        val store = Store(); val port = Port()
        var pendingLibrary = true
        val consent = mutableListOf<Pair<String, String?>>()
        val savedPeers = mutableListOf<Pair<String, DeviceLinkPeer>>()
        val state = DeviceLinkCoordinator(DeviceLinkLedger(store), port, clock = { 1_000 },
            requestId = { "21".repeat(16) }, automaticObservation = false,
            libraryConsentScope = { "original-account-scope" },
            pairingStarted = { id, scope -> consent += id to scope },
            pairingPeerSaved = { id, peer -> savedPeers += id to peer },
            libraryHandoffPending = { pendingLibrary })
        state.showCode()
        assertEquals(listOf("21".repeat(16) to "original-account-scope"), consent)
        port.retireReplies.add(DeviceLinkReply("used", peer))
        val awaiting = state.closeCode()
        assertTrue(awaiting.pending)
        assertEquals(listOf(peer), awaiting.peers)
        assertEquals(listOf<DeviceLinkPeer?>(null), port.retired)
        assertEquals("21".repeat(16) to peer, savedPeers.single())
        port.beforeRetire = { saved -> if (saved != null) assertFalse(pendingLibrary) }
        pendingLibrary = false
        port.statusReply = DeviceLinkReply("used", peer)
        port.retireReplies.add(DeviceLinkReply("used", peer))
        port.retireReplies.add(DeviceLinkReply("used", peer, replaceable = true))
        val completed = state.resume()
        assertFalse(completed.pending)
        assertEquals(peer, port.retired.last())
    }

    @Test fun claimantWithholdsAcknowledgementUntilItsLibraryGrantIsDurable() = runBlocking {
        val store = Store(); val port = Port()
        var pendingLibrary = true
        var saved = false
        val state = DeviceLinkCoordinator(DeviceLinkLedger(store), port, clock = { 1_000 },
            requestId = { "22".repeat(16) }, automaticObservation = false,
            pairingPeerSaved = { _, recipient ->
                assertEquals(peer, recipient); assertTrue(store.profile()!!.peers.contains(recipient)); saved = true
            },
            libraryHandoffPending = { pendingLibrary })
        val awaiting = state.receive(invite.code)
        assertTrue(saved)
        assertTrue(awaiting.pending)
        assertFalse(port.claims.any { it.first == "meshDeviceLinkClaimAcknowledge" })
        pendingLibrary = false
        assertFalse(state.resume().pending)
        assertEquals("meshDeviceLinkClaimAcknowledge", port.claims.last().first)
    }

    @Test fun pendingConfirmEnablesOnlyTheSavedLibrarySideChannelAfterRestart() = runBlocking {
        val store = Store(); val port = Port()
        val route = DevicePeerRoute(peer, directAddresses = listOf("127.0.0.1:4242"))
        port.claimReplies["meshDeviceLinkClaimConfirm"] = DeviceLinkReply("pending", peer, libraryPeerAddress = route)
        val pending = coordinator(store, port).receive(invite.code)
        assertTrue(pending.pending)
        assertTrue("A provisional library path cannot promote generic peer privileges", pending.peers.isEmpty())
        assertTrue(store.profile()!!.peers.isEmpty())
        val restored = coordinator(store, port).libraryLinkSnapshot()!!
        assertTrue(restored.peers.isEmpty())
        assertEquals(listOf(peer), restored.libraryPeers)
        assertEquals(route, restored.routes.single())
        assertFalse(port.claims.any { it.first == "meshDeviceLinkClaimAcknowledge" })
    }

    @Test fun preparedOnlyPeerNeverEntersTheLibrarySideChannel() = runBlocking {
        val store = Store(); val port = Port()
        port.claimReplies["meshDeviceLinkClaimConfirm"] = DeviceLinkReply("pending", peer)
        coordinator(store, port).receive(invite.code)
        val restored = coordinator(store, port).libraryLinkSnapshot()!!
        assertTrue(restored.peers.isEmpty())
        assertTrue(restored.libraryPeers.isEmpty())
    }

    @Test fun librarySnapshotRestoresIssuerBeforeASiblingListenerCanStart() = runBlocking {
        val store = Store(); val firstPort = Port()
        val first = coordinator(store, firstPort)
        first.showCode()
        val snapshot = """{"version":1,"test":"saved-original-bind"}"""
        val profile = store.profile()!!
        store.value = MeshRecord(store.value.revision + 1,
            profile.copy(outgoing = profile.outgoing!!.copy(issuerState = snapshot)).json().toString(), null)
        val secondPort = Port()
        val restored = coordinator(store, secondPort).libraryLinkSnapshot()
        assertNotNull(restored)
        assertEquals(listOf(store.profile()!!.outgoing!!.issuerState), secondPort.restoredSnapshots)
        assertEquals(0, secondPort.issueCalls)
    }
    @Test fun confirmedReservationResumesAfterDisplayedCodeExpiresWithoutAnotherPrepare() = runBlocking {
        val store = Store(); val port = Port()
        val route = DevicePeerRoute(peer, directAddresses = listOf("127.0.0.1:4242"))
        port.claimReplies["meshDeviceLinkClaimConfirm"] = DeviceLinkReply("pending", peer, libraryPeerAddress = route)
        coordinator(store, port).receive(invite.code)
        val original = store.profile()!!.incoming!!
        val restored = DeviceLinkCoordinator(DeviceLinkLedger(store), port,
            clock = { invite.expiresAtUnixMs + 86_400_000 }, automaticObservation = false)
        val waiting = restored.resume()
        assertTrue(waiting.pending)
        assertFalse(waiting.expiredClaim)
        assertTrue(waiting.peers.isEmpty())
        assertEquals(listOf(route), restored.libraryLinkSnapshot()!!.routes)
        port.claimReplies["meshDeviceLinkClaimConfirm"] = DeviceLinkReply("confirmed", peer, peerAddress = route)
        assertFalse(restored.resume().pending)
        assertEquals(listOf(peer), store.profile()!!.peers)
        assertEquals(1, port.claims.count { it.first == "meshDeviceLinkClaimPrepare" })
        assertTrue(port.claims.all { it.second.requestId == original.requestId && it.second.code == original.code })
    }

    @Test fun displayedCodeExpiryStillRejectsANewClaimBeforeAnyConsentOrNetworkEffect() = runBlocking {
        val store = Store(); val port = Port()
        var consentCaptured = false
        val state = DeviceLinkCoordinator(DeviceLinkLedger(store), port,
            clock = { invite.expiresAtUnixMs + 1 }, automaticObservation = false,
            pairingStartedScopes = { _, _ -> consentCaptured = true })
        assertTrue(runCatching { state.receive(invite.code) }.isFailure)
        assertFalse(consentCaptured)
        assertTrue(port.claims.isEmpty())
        assertNull(store.profile()!!.incoming)
    }

}
