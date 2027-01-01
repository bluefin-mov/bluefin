package org.bluefin.android

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

internal fun normalizeLibraryShortCode(raw: String): String? = normalizeConnectCode(raw, 8, 32)

internal fun normalizeDeviceLocator(raw: String, legacyPeer: Boolean = false): String? {
    // Eight symbols also identify a library request. Only an explicit device action
    // may send them to the legacy peer listener.
    if (legacyPeer) return normalizeConnectCode(raw, 8, 32)
    if (raw.length > 32 || raw.any { it.code > 127 }) return null
    val value = raw.trim()
    if (value.length == 3 && value.all { it in '0'..'9' }) return value
    return normalizeConnectCode(raw, 6, 32)
}

internal fun displayDeviceLocator(locator: String): String =
    locator.chunked(if (locator.length == 8) 4 else 3).joinToString("-")

internal fun deviceCodeEntry(raw: String, previous: String): String {
    if (!meshTextFits(raw)) return ""
    val value = raw.trim()
    // Keep a whole invitation intact even when pasting over a longer draft.
    if (value.startsWith("MC1-", ignoreCase = true) || value.startsWith("bluefin://connect/") ||
        value.startsWith("mesh-connect://invite/") || value.startsWith("https://bluefin.mov/#bluefin-connect=") ||
        normalizeDeviceLinkManualCode(value) != null) return value
    val pasted = raw.length > previous.length + 1
    val symbols = value.filter { it.code < 128 && it.isLetterOrDigit() }.uppercase()
    if (symbols.length == 3 && symbols.all { it in '0'..'9' }) {
        // Never strip punctuation or non-ASCII input to create a public locator.
        return normalizeDeviceLocator(raw).orEmpty()
    }
    if (symbols.length > 26 || (pasted && symbols.length > 6 && normalizeLibraryShortCode(raw) == null)) return ""
    if (pasted && value.any { it.code >= 128 || (!it.isLetterOrDigit() && it != '-' && !it.isWhitespace()) }) return ""
    val width = when (symbols.length) {
        in 0..6 -> 3
        in 7..8 -> 4
        else -> 5
    }
    return symbols.chunked(width).joinToString("-")
}

internal fun normalizeDeviceLinkManualCode(raw: String): String? = normalizeConnectCode(raw, 26, 64)

private fun normalizeConnectCode(raw: String, symbols: Int, limit: Int): String? {
    if (raw.length > limit || raw.any { it.code > 127 }) return null
    val value = raw.filter { it != '-' && !it.isWhitespace() }.uppercase()
        .map { when (it) { 'O' -> '0'; 'I', 'L' -> '1'; else -> it } }.joinToString("")
    return value.takeIf { it.length == symbols && it.all { c -> c in "0123456789ABCDEFGHJKMNPQRSTVWXYZ" } }
}

internal data class DeviceLibraryPairing(val seed: String, val peers: List<DeviceLinkPeer>, val routes: List<DevicePeerRoute>,
    val invitation: DeviceLinkInvite? = null, val provisionalLibraryPeer: DeviceLinkPeer? = null) {
    val libraryPeers: List<DeviceLinkPeer> get() = (peers + listOfNotNull(provisionalLibraryPeer)).distinct()
}
internal data class DeviceLibraryProgress(val message: String = "", val shortCode: String? = null, val retrying: Boolean = false)

/** Only protected owners supply keys or account authority to the shared protocol. */
internal interface DeviceLibraryPort {
    suspend fun pairing(): DeviceLibraryPairing?
    suspend fun seed(): String
    fun account(): Account?
    fun available(): Boolean
    suspend fun canBegin(): Boolean
    suspend fun call(operation: String, fields: JSONObject, owner: Account? = null): JSONObject
    suspend fun accept(session: JSONObject, route: JSONObject, expectedOwnerScope: String?)
    suspend fun accounts(): List<Account> = listOfNotNull(account())
    suspend fun originalAccount(scope: String): Account? = accounts().firstOrNull { it.scope == scope }
    fun directory(): JSONObject? = null
    suspend fun receivePeer(code: String, expected: DeviceLinkPeer, ownerScope: String?, scopes: List<String>? = null): Boolean = error("Peer connection is unavailable.")
}

/** One installation worker; screen disposal never cancels a saved NAS operation. */
internal class DeviceLibraryLinks(
    private val store: MeshStore,
    private val port: DeviceLibraryPort,
    private val scope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
    private val wait: suspend (Long) -> Unit = { delay(it) },
    private val savedWork: () -> Unit = {},
    private val automaticRecovery: Boolean = true,
    private val handoffs: DeviceLibraryHandoffs? = null
) {
    private val mutex = Mutex()
    private var job: Job? = null
    private var record = MeshRecord()
    private val state = MutableStateFlow(DeviceLibraryProgress())
    val progress: StateFlow<DeviceLibraryProgress> get() = state
    private val manualOffer = MutableStateFlow<Pair<String, String>?>(null)
    val offerCode: StateFlow<Pair<String, String>?> get() = manualOffer

    @Synchronized fun resume() {
        if (!automaticRecovery) return
        if (job?.isActive == true) return
        job = scope.launch {
            val delays = longArrayOf(1_000, 2_000, 4_000, 8_000, 15_000, 30_000)
            var retry = 0
            while (true) {
                try {
                    if (!advance()) return@launch
                    retry = 0
                } catch (cancelled: CancellationException) { throw cancelled }
                catch (_: Exception) {
                    // The listener can be offline before anyone has ever asked to pair.
                    if (hasPending()) {
                        state.value = state.value.copy(message = "Reconnecting to Bluefin…", retrying = true)
                    } else if (state.value.retrying) {
                        state.value = DeviceLibraryProgress()
                    }
                    retry = minOf(retry + 1, delays.lastIndex)
                }
                wait(delays[retry].coerceAtLeast(1_000))
            }
        }
    }

    suspend fun hasPending(): Boolean = withContext(Dispatchers.IO) {
        try {
            val saved = store.load().journal?.let(::JSONObject)
            (saved != null && (entries(saved, "receivers").any { !terminal(it) } ||
                entries(saved, "approvals").any { !it.getBoolean("approved") && !it.optBoolean("superseded") } ||
                entries(saved, "manual").any { !it.getBoolean("approved") } ||
                entries(saved, "lookups").any { it.optString("state") !in setOf("connected", "not_found") } ||
                entries(saved, "offers").any { it.isNull("shortCode") } ||
                entries(saved, "available").any { !it.optBoolean("sent") })) || handoffs?.pending() == true || handoffs?.withdrawalScopes()?.isNotEmpty() == true
        } catch (cancelled: CancellationException) { throw cancelled }
        catch (_: Exception) { true } // Locked/corrupt protected storage is retryable, never "no work".
    }

    private fun save(journal: JSONObject) {
        record = store.compareAndSet(record.revision, journal.toString(), null)
        savedWork()
    }
    private fun entries(journal: JSONObject, key: String): List<JSONObject> =
        (journal.optJSONArray(key) ?: JSONArray()).let { values -> (0 until values.length()).map(values::getJSONObject) }
    private fun replace(journal: JSONObject, key: String, index: Int, value: JSONObject) {
        journal.getJSONArray(key).put(index, value); save(journal)
    }
    private suspend fun newRequest(): String = port.call("meshRequestIdCreate", JSONObject())
        .getString("requestId").also { require(deviceLinkHex(it) && it.any { c -> c != '0' }) }
    private fun terminal(value: JSONObject) = value.optString("state") in setOf("connected", "denied")
    private fun sameAccount(owner: Account?) = port.available() && port.account() == owner
    private fun receiverOwner(item: JSONObject): String? = item.optString("ownerScope").takeIf { it.isNotEmpty() && it != "null" }
    private fun ownsReceiver(item: JSONObject) = port.available() && port.account()?.scope == receiverOwner(item)

    suspend fun approveShortCode(raw: String) {
        mutex.withLock {
            withContext(NonCancellable + Dispatchers.IO) {
                val code = requireNotNull(normalizeLibraryShortCode(raw)) { "Enter the eight-character library connection code." }
                val directory = port.directory()
                if (directory != null) {
                    check(port.available())
                    val owner = port.account()
                    record = store.load()
                    val journal = record.journal?.let(::JSONObject) ?: JSONObject().put("version", 1)
                        .put("receivers", JSONArray()).put("approvals", JSONArray())
                    val lookups = journal.optJSONArray("lookups") ?: JSONArray().also { journal.put("lookups", it) }
                    if (entries(journal, "lookups").none { it.getString("shortCode") == code && it.optString("state") != "not_found" }) {
                        val scopes = port.accounts().map { it.scope }.distinct()
                        val request = newRequest(); val identity = port.seed()
                        check(sameAccount(owner)) { "The active connection changed." }
                        lookups.put(JSONObject().put("shortCode", code).put("requestId", request)
                            .put("deviceSeed", identity).put("serverAddress", directory)
                            .put("ownerScope", owner?.scope ?: JSONObject.NULL).put("issuerScopes", JSONArray(scopes)).put("state", "pending"))
                        save(journal)
                    }
                    state.value = DeviceLibraryProgress("Finding your device…")
                    return@withContext
                }
                val owner = checkNotNull(port.account()?.takeIf { it.meshSessionId != null }) {
                    "Scan the QR code or open the invitation link to connect this device."
                }
                check(port.available())
                record = store.load()
                val journal = record.journal?.let(::JSONObject) ?: JSONObject().put("version", 1)
                    .put("receivers", JSONArray()).put("approvals", JSONArray())
                val manual = journal.optJSONArray("manual") ?: JSONArray().also { journal.put("manual", it) }
                if (entries(journal, "manual").none { it.getString("shortCode") == code && it.getString("issuerScope") == owner.scope }) {
                    check(manual.length() < 64) { "Too many saved connection requests." }
                    val request = newRequest()
                    check(sameAccount(owner)) { "The library account changed." }
                    manual.put(JSONObject().put("shortCode", code).put("requestId", request)
                        .put("issuerScope", owner.scope).put("approved", false))
                    save(journal)
                }
                state.value = DeviceLibraryProgress("Approving library access…")
            }
        }
        resume()
    }

    private suspend fun advanceLookups(journal: JSONObject) {
        for ((index, lookup) in entries(journal, "lookups").withIndex()) {
            if (lookup.optString("state") in setOf("connected", "not_found")) continue
            val expectedScope = lookup.optString("ownerScope").takeIf { it.isNotEmpty() && it != "null" }
            if (!port.available() || port.account()?.scope != expectedScope) continue
            if (lookup.isNull("code")) {
                val result = port.call("meshConnectOfferResolve", JSONObject()
                    .put("deviceSeed", lookup.getString("deviceSeed")).put("serverAddress", lookup.getJSONObject("serverAddress"))
                    .put("requestId", lookup.getString("requestId")).put("shortCode", lookup.getString("shortCode")))
                when (result.getString("kind")) {
                    "resolved" -> {
                        DeviceLinkPeer.parse(result.getJSONObject("peer"))
                        lookup.put("code", result.getString("code")).put("peer", result.getJSONObject("peer")).put("state", "resolved")
                        replace(journal, "lookups", index, lookup)
                    }
                    "not_found" -> {
                        lookup.put("state", "not_found")
                        val owner = port.account()
                        if (owner != null && owner.scope == expectedScope) {
                            val manual = journal.optJSONArray("manual") ?: JSONArray().also { journal.put("manual", it) }
                            manual.put(JSONObject().put("shortCode", lookup.getString("shortCode")).put("requestId", lookup.getString("requestId"))
                                .put("issuerScope", owner.scope).put("approved", false))
                        } else state.value = DeviceLibraryProgress("This connection code is unavailable. Ask for a new code or scan its QR.")
                        replace(journal, "lookups", index, lookup)
                        continue
                    }
                    else -> error("The code directory returned an unknown result.")
                }
            }
            if (!port.available() || port.account()?.scope != expectedScope) continue
            state.value = DeviceLibraryProgress("Connecting your devices…")
            val peer = DeviceLinkPeer.parse(lookup.getJSONObject("peer"))
            if (peer in (port.pairing()?.peers ?: emptyList()) || port.receivePeer(lookup.getString("code"), peer, expectedScope,
                    lookup.optJSONArray("issuerScopes")?.let { a -> (0 until a.length()).map(a::getString) } ?: listOfNotNull(expectedScope))) {
                lookup.put("state", "connected"); replace(journal, "lookups", index, lookup)
                state.value = DeviceLibraryProgress("Devices linked. Connecting shared libraries…")
            }
        }
    }

    private fun sameServer(left: JSONObject, right: JSONObject) =
        left.optString("service") == right.optString("service") &&
        left.optJSONArray("endpoint_id")?.toString() == right.optJSONArray("endpoint_id")?.toString() &&
        left.optJSONArray("server_certificate_sha256")?.toString() == right.optJSONArray("server_certificate_sha256")?.toString()

    private suspend fun publishOffer(journal: JSONObject, pairing: DeviceLibraryPairing, owner: Account?, route: JSONObject?) {
        val invitation = pairing.invitation?.takeIf { it.manualCode == null } ?: run { manualOffer.value = null; return }
        val directory = port.directory() ?: return
        val offers = journal.optJSONArray("offers") ?: JSONArray().also { journal.put("offers", it) }
        var index = entries(journal, "offers").indexOfFirst { it.getString("handle") == invitation.handle && it.getString("code") == invitation.code }
        if (index < 0) {
            val request = newRequest()
            if (!port.available()) return
            while (offers.length() > 0) offers.remove(0)
            offers.put(JSONObject().put("handle", invitation.handle).put("code", invitation.code)
                .put("requestId", request).put("issuerScope", JSONObject.NULL)
                .put("publisherSeed", pairing.seed).put("serverAddress", JSONObject(directory.toString())))
            save(journal); index = offers.length() - 1
        }
        val offer = offers.getJSONObject(index)
        if (offer.isNull("shortCode")) {
            val result = if (!offer.isNull("publisherSeed")) {
                check(offer.getString("publisherSeed") == pairing.seed) { "The saved code belongs to another device identity." }
                port.call("meshConnectOfferPublish", JSONObject().put("deviceSeed", offer.getString("publisherSeed"))
                    .put("directory", JSONObject().put("version", 1).put("serverAddress", offer.getJSONObject("serverAddress")))
                    .put("requestId", offer.getString("requestId")).put("invitation", offer.getString("code")))
            } else {
                // Keep an older publication's original account authority on exact replay.
                if (owner == null || route == null || owner.scope != offer.optString("issuerScope") ||
                    !sameServer(directory, route.getJSONObject("serverAddress"))) return
                port.call("meshConnectOfferPublish", JSONObject().put("requestId", offer.getString("requestId"))
                    .put("invitation", offer.getString("code")), owner)
            }
            check(result.getString("requestId") == offer.getString("requestId"))
            val code = checkNotNull(normalizeLibraryShortCode(result.getString("shortCode")))
            offer.put("shortCode", code.substring(0, 4) + "-" + code.substring(4))
                .put("offerId", result.getString("offerId"))
            replace(journal, "offers", index, offer)
        }
        if (port.available() && port.pairing()?.invitation?.handle == invitation.handle)
            manualOffer.value = invitation.handle to offer.getString("shortCode")
    }

    private suspend fun advanceManual(journal: JSONObject) {
        for ((index, approval) in entries(journal, "manual").withIndex()) {
            if (approval.getBoolean("approved")) continue
            val owner = port.account() ?: continue
            if (owner.scope != approval.getString("issuerScope") || !sameAccount(owner)) continue
            if (approval.isNull("registrationId")) {
                val preview = port.call("meshDeviceAccessPreview", JSONObject().put("shortCode", approval.getString("shortCode")), owner)
                check(sameAccount(owner)) { "The library account changed." }
                val registration = preview.getString("registrationId")
                val fingerprint = preview.getString("recipientFingerprint")
                check(deviceLinkHex(registration) && deviceLinkHex(fingerprint))
                approval.put("registrationId", registration).put("recipientFingerprint", fingerprint)
                replace(journal, "manual", index, approval)
            }
            if (!sameAccount(owner)) return
            val receipt = port.call("meshDeviceAccessApprove", JSONObject().put("requestId", approval.getString("requestId"))
                .put("registrationId", approval.getString("registrationId"))
                .put("recipientFingerprint", approval.getString("recipientFingerprint")), owner)
            requireReceipt(receipt, "approved", approval.getString("registrationId"), approval.getString("recipientFingerprint"))
            approval.put("approved", true); replace(journal, "manual", index, approval)
            state.value = DeviceLibraryProgress("Library access approved. The other device will connect automatically.")
        }
    }

    /** First selection of this journal's own prepared session transfers remaining unowned work.
     * Explicit switches to another account still fail the ordinary owner fence. */
    private suspend fun resumeFirstLibrarySelection(journal: JSONObject) {
        val selected = port.account() ?: return
        val sessionId = selected.meshSessionId ?: return
        val peers = port.pairing()?.libraryPeers.orEmpty()
        val adopted = entries(journal, "receivers").firstOrNull { item ->
            val prepared = item.optJSONObject("session")
            receiverOwner(item) == null && item.optString("state") == "connecting" && prepared != null &&
                DeviceLinkPeer.parse(item.getJSONObject("peer")) in peers &&
                prepared.optString("sessionId") == sessionId && prepared.optString("userId") == selected.userId &&
                prepared.optString("deviceId") == selected.deviceId && prepared.optString("apiOrigin") == selected.server &&
                prepared.optString("deviceSeed") == item.getString("deviceSeed")
        } ?: return
        val identity = adopted.getString("deviceSeed")
        for (item in entries(journal, "receivers")) if (receiverOwner(item) == null &&
            item.getString("deviceSeed") == identity && !terminal(item)) item.put("ownerScope", selected.scope)
        for (lookup in entries(journal, "lookups")) if (lookup.optString("ownerScope").let { it.isEmpty() || it == "null" } &&
            lookup.getString("deviceSeed") == identity && !lookup.isNull("code") && !lookup.isNull("peer")) {
            lookup.put("ownerScope", selected.scope)
            if (lookup.isNull("issuerScopes")) lookup.put("issuerScopes", JSONArray())
        }
        save(journal)
    }

    private fun requireReceipt(receipt: JSONObject, state: String, registration: String, fingerprint: String) {
        check(receipt.optString("state") == state && receipt.optString("registrationId") == registration &&
            receipt.optString("recipientFingerprint") == fingerprint) {
            "The library reply does not match this saved access request. Bluefin will retry."
        }
    }

    private suspend fun renewPending(journal: JSONObject, index: Int, item: JSONObject, seed: String): Boolean {
        val peer = DeviceLinkPeer.parse(item.getJSONObject("peer"))
        if (!item.isNull("session") || item.getString("deviceSeed") != seed ||
            !ownsReceiver(item) || peer !in (port.pairing()?.libraryPeers ?: emptyList()) || !port.canBegin()) return false
        val request = newRequest()
        val revoke = newRequest()
        if (!ownsReceiver(item) || peer !in (port.pairing()?.libraryPeers ?: emptyList())) return false
        check(request != item.getString("requestId") && revoke != item.getString("revokeRequestId") && request != revoke)
        item.put("requestId", request).put("revokeRequestId", revoke).put("state", "registering")
        for (field in listOf("registrationId", "shortCode", "expiresAtUnixMs", "session")) item.remove(field)
        replace(journal, "receivers", index, item) // Fresh IDs are durable before registration can restart.
        state.value = DeviceLibraryProgress("Connection saved. Renewing library access…")
        return true
    }

    suspend fun finishAccountWithdrawals(scope: String) = mutex.withLock {
        withContext(NonCancellable + Dispatchers.IO) {
            handoffs?.cancelPending(scope)
            record = store.load()
            val journal = record.journal?.let(::JSONObject) ?: JSONObject().put("version", 1)
                .put("receivers", JSONArray()).put("approvals", JSONArray())
            withdrawCancelled(journal, scope)
        }
    }
    private suspend fun withdrawCancelled(journal: JSONObject, only: String? = null) {
        for (original in handoffs?.withdrawalScopes().orEmpty().filter { only == null || it == only }) {
            for ((index, approval) in entries(journal, "approvals").withIndex()) {
                val notice = approval.getJSONObject("notice")
                if (approval.getString("issuerScope") != original || approval.optBoolean("withdrawn") ||
                    handoffs?.shouldWithdraw(notice, original) != true) continue
                val owner = checkNotNull(port.originalAccount(original)) { "The original library cleanup connection must be restored." }
                check(owner.scope == original)
                state.value = DeviceLibraryProgress("Removing cancelled library access…")
                val receipt = port.call("meshDeviceAccessWithdraw", JSONObject().put("requestId", approval.getString("requestId"))
                    .put("registrationId", notice.getString("registrationId"))
                    .put("recipientFingerprint", notice.getString("recipientFingerprint")), owner)
                requireReceipt(receipt, "removed", notice.getString("registrationId"), notice.getString("recipientFingerprint"))
                approval.put("withdrawn", true).put("superseded", true)
                replace(journal, "approvals", index, approval)
            }
            handoffs?.settledWithdrawal(original)
            state.value = DeviceLibraryProgress("Cancelled library access removed.")
        }
    }

    /** A durable step is independently testable without a Compose presentation. */
    suspend fun advance(): Boolean = mutex.withLock {
        withContext(NonCancellable + Dispatchers.IO) {
            record = store.load()
            check(record.session == null) { "The paired-library journal contains unrelated credentials." }
            val journal = record.journal?.let(::JSONObject) ?: JSONObject().put("version", 1)
                .put("receivers", JSONArray()).put("approvals", JSONArray())
            check(journal.getInt("version") == 1)
            withdrawCancelled(journal)
            if (!port.available()) return@withContext handoffs?.withdrawalScopes()?.isNotEmpty() == true
            resumeFirstLibrarySelection(journal)
            advanceLookups(journal)
            advanceManual(journal)
            val pairing = port.pairing() ?: return@withContext handoffs?.pending() == true
            check(journal.getJSONArray("receivers").length() <= 64 && journal.getJSONArray("approvals").length() <= 256)
            val seed = port.seed()
            val owner = port.account()
            val accounts = port.accounts()
            val knownLibraries = accounts.filter { it.meshSessionId != null }.map { account ->
                val knownRoute = port.call("meshLibraryLinkRoute", JSONObject(), account)
                check(knownRoute.getString("userId") == account.userId)
                account to knownRoute
            }
            if (!sameAccount(owner)) return@withContext true
            var route: JSONObject? = null
            val groupedOffers = linkedMapOf<DeviceLinkPeer, MutableList<JSONObject>>()
            for ((source, knownRoute) in knownLibraries) {
                val consent = handoffs?.offers(pairing.peers, source.scope, knownRoute) ?: JSONArray()
                for (index in 0 until consent.length()) {
                    val peer = DeviceLinkPeer.parse(consent.getJSONObject(index).getJSONObject("peer"))
                    groupedOffers.getOrPut(peer) { mutableListOf() }.add(knownRoute)
                }
            }
            val offers = JSONArray(groupedOffers.map { (peer, routes) -> JSONObject().put("peer", peer.json()).put("routes", JSONArray(routes)) })
            route = knownLibraries.firstOrNull { it.first == owner }?.second
            publishOffer(journal, pairing, owner, route)
            port.call("meshLibraryLinkListen", JSONObject().put("pairingSeed", pairing.seed)
                .put("confirmedPeers", JSONArray(pairing.peers.map { it.json() }))
                // Local forwarding destinations only. They are never advertised as offers.
                .put("routingLibraries", JSONArray(knownLibraries.map { it.second }
                    .distinctBy { it.getString("routeId") }.take(16)))
                .put("peers", JSONArray(pairing.libraryPeers.map { it.json() })).put("offers", offers))
            val status = port.call("meshLibraryLinkStatus", JSONObject().put("pairingSeed", pairing.seed))
            val availableNotices = status.optJSONArray("available") ?: JSONArray()
            for (index in 0 until availableNotices.length()) {
                val notice = availableNotices.getJSONObject(index)
                val peer = DeviceLinkPeer.parse(notice.getJSONObject("peer"))
                val issuer = knownLibraries.firstOrNull { sameLibraryRoute(it.second, notice.getJSONObject("route")) }?.first ?: continue
                if (peer !in pairing.peers || !sameAccount(owner) || handoffs?.available(notice, issuer.scope) != true) continue
                // Commit the original intent's completion before acknowledging runtime delivery.
                port.call("meshLibraryLinkAcknowledgeAvailability", JSONObject().put("pairingSeed", pairing.seed)
                    .put("notices", JSONArray().put(notice)))
            }
            val notices = status.getJSONArray("notices")
            for (index in 0 until notices.length()) {
                val notice = notices.getJSONObject(index)
                val peer = DeviceLinkPeer.parse(notice.getJSONObject("peer"))
                val issuer = knownLibraries.firstOrNull { sameLibraryRoute(it.second, notice.getJSONObject("route")) }?.first ?: continue
                if (peer !in pairing.peers || !sameAccount(owner) || handoffs?.authorize(notice, issuer.scope) != true) continue
                if (entries(journal, "approvals").none { it.getJSONObject("notice").getString("registrationId") == notice.getString("registrationId") }) {
                    val request = newRequest()
                    if (!sameAccount(owner)) return@withContext true
                    for (old in entries(journal, "approvals")) {
                        val previous = old.getJSONObject("notice")
                        if (!old.getBoolean("approved") && old.getString("issuerScope") == issuer.scope &&
                            DeviceLinkPeer.parse(previous.getJSONObject("peer")) == peer &&
                            sameLibraryRoute(previous.getJSONObject("route"), notice.getJSONObject("route")) &&
                            previous.getString("recipientFingerprint") == notice.getString("recipientFingerprint"))
                            old.put("superseded", true)
                    }
                    journal.getJSONArray("approvals").put(JSONObject().put("notice", notice)
                        .put("requestId", request).put("issuerScope", issuer.scope).put("approved", false))
                    save(journal)
                }
            }
            for ((index, approval) in entries(journal, "approvals").withIndex()) {
                if (approval.optBoolean("superseded")) continue
                val notice = approval.getJSONObject("notice")
                val peer = DeviceLinkPeer.parse(notice.getJSONObject("peer"))
                val original = knownLibraries.firstOrNull { it.first.scope == approval.getString("issuerScope") } ?: continue
                val issuer = original.first
                if (!sameAccount(owner) || approval.optBoolean("withdrawn")) continue
                if (peer !in (port.pairing()?.peers ?: emptyList()) ||
                    !sameLibraryRoute(original.second, notice.getJSONObject("route")) || handoffs?.authorize(notice, issuer.scope) != true) {
                    approval.put("superseded", true); replace(journal, "approvals", index, approval)
                    continue
                }
                if (!approval.getBoolean("approved")) {
                    val receipt = port.call("meshDeviceAccessApprove", JSONObject().put("requestId", approval.getString("requestId"))
                        .put("registrationId", notice.getString("registrationId"))
                        .put("recipientFingerprint", notice.getString("recipientFingerprint")), issuer)
                    requireReceipt(receipt, "approved", notice.getString("registrationId"), notice.getString("recipientFingerprint"))
                    approval.put("approved", true)
                    replace(journal, "approvals", index, approval)
                }
                handoffs?.approved(notice, issuer.scope)
                port.call("meshLibraryLinkAcknowledge", JSONObject().put("pairingSeed", pairing.seed)
                    .put("registrationIds", JSONArray(listOf(notice.getString("registrationId")))))
            }

            // Poll the NAS before contacting a phone that may now be asleep.
            for ((index, item) in entries(journal, "receivers").withIndex()) {
                val prepared = item.optJSONObject("session")
                if (prepared != null && accounts.any { it.meshSessionId == prepared.getString("sessionId") &&
                    it.userId == prepared.getString("userId") }) {
                    item.put("state", "connected"); item.remove("session")
                    replace(journal, "receivers", index, item)
                    state.value = DeviceLibraryProgress("Library ready")
                    continue
                }
                if (terminal(item) || item.getString("deviceSeed") != seed) continue
                if (!ownsReceiver(item)) {
                    state.value = DeviceLibraryProgress("Connection saved. Select its original library to continue.")
                    continue
                }
                val peer = DeviceLinkPeer.parse(item.getJSONObject("peer"))
                if (peer !in (port.pairing()?.libraryPeers ?: emptyList())) {
                    item.put("state", "denied"); replace(journal, "receivers", index, item)
                    state.value = DeviceLibraryProgress("Library connection cancelled. The linked device was removed.")
                    continue
                }
                val receiverRoute = item.getJSONObject("route")
                val request = item.getString("requestId")
                if (item.isNull("registrationId")) {
                    state.value = DeviceLibraryProgress("Preparing library connection…")
                    val registered = port.call("meshDeviceAccessRegister", JSONObject().put("deviceSeed", seed)
                        .put("deviceLabel", "Bluefin Android").put("requestId", request)
                        .put("serverAddress", receiverRoute.getJSONObject("serverAddress")))
                    check(registered.getString("requestId") == request && deviceLinkHex(registered.getString("registrationId")))
                    item.put("registrationId", registered.getString("registrationId"))
                        .put("shortCode", registered.getString("shortCode")).put("state", "pending")
                    if (registered.has("expiresAtUnixMs")) item.put("expiresAtUnixMs", registered.get("expiresAtUnixMs"))
                    replace(journal, "receivers", index, item)
                }
                state.value = DeviceLibraryProgress("Waiting for library approval", item.optString("shortCode").takeIf { it.isNotEmpty() })
                val result = port.call("meshDeviceAccessResolve", JSONObject().put("deviceSeed", seed)
                    .put("serverAddress", receiverRoute.getJSONObject("serverAddress")).put("requestId", request)
                    .put("registrationId", item.getString("registrationId")))
                check(result.getString("requestId") == request && result.getString("registrationId") == item.getString("registrationId"))
                when (result.getString("kind")) {
                    "pending" -> Unit
                    "expired" -> {
                        // The server reserves Expired for pending registration; expired grants are Denied.
                        item.put("state", "expired"); replace(journal, "receivers", index, item)
                        renewPending(journal, index, item, seed)
                    }
                    "denied" -> {
                        item.put("state", "denied"); replace(journal, "receivers", index, item)
                        state.value = DeviceLibraryProgress("Library access was removed.")
                    }
                    "approved" -> {
                        state.value = DeviceLibraryProgress("Connecting to your library…")
                        val session = port.call("meshDeviceAccessSessionPrepare", JSONObject().put("deviceSeed", seed)
                            .put("serverAddress", receiverRoute.getJSONObject("serverAddress")).put("session", result.getJSONObject("session"))
                            .put("userId", receiverRoute.getString("userId")).put("revokeRequestId", item.getString("revokeRequestId")))
                        check(session.getString("deviceSeed") == seed && session.getString("userId") == receiverRoute.getString("userId"))
                        item.put("session", session).put("state", "connecting"); replace(journal, "receivers", index, item)
                        if (!ownsReceiver(item) || peer !in (port.pairing()?.libraryPeers ?: emptyList())) return@withContext true
                        port.accept(session, receiverRoute, receiverOwner(item))
                        resumeFirstLibrarySelection(journal)
                        item.put("state", "connected"); item.remove("session")
                        replace(journal, "receivers", index, item)
                        state.value = DeviceLibraryProgress("Library ready")
                    }
                    else -> error("The library returned an unknown connection state.")
                }
            }
            if (!sameAccount(owner)) return@withContext true

            for (peer in pairing.libraryPeers) {
                val current = port.pairing() ?: return@withContext false
                if (peer !in current.libraryPeers) continue
                val savedRoute = current.routes.firstOrNull { it.peer == peer }
                val peerAddress = JSONObject().put("endpoint_id", peer.json().getJSONArray("endpoint_id"))
                    .put("server_certificate_sha256", peer.json().getJSONArray("certificate_sha256"))
                    .put("service", "bluefin/library-link/1").put("relay_urls", JSONArray(savedRoute?.relayUrls.orEmpty()))
                    .put("direct_addresses", JSONArray(savedRoute?.directAddresses.orEmpty()))
                val registrations = entries(journal, "receivers").filter {
                    !terminal(it) && !it.isNull("registrationId") && DeviceLinkPeer.parse(it.getJSONObject("peer")) == peer
                }.map { JSONObject().put("routeId", it.getJSONObject("route").getString("routeId"))
                    .put("requestId", it.getString("requestId")).put("registrationId", it.getString("registrationId")) }
                val available = entries(journal, "available").filter {
                    it.getString("deviceSeed") == seed && DeviceLinkPeer.parse(it.getJSONObject("peer")) == peer &&
                        knownLibraries.any { known -> it.getString("ownerScope") == known.first.scope && sameLibraryRoute(it.getJSONObject("route"), known.second) }
                }
                val exchange = try {
                    val discovery = port.call("meshLibraryLinkExchange", JSONObject().put("pairingSeed", pairing.seed).put("peer", peer.json())
                        .put("peerAddress", peerAddress).put("deviceSeed", seed).put("registrations", JSONArray()).put("availableRoutes", JSONArray()))
                    if (!sameAccount(owner) || peer !in (port.pairing()?.libraryPeers ?: emptyList())) return@withContext true
                    val currentRoutes = discovery.getJSONArray("routes")
                    val active = (0 until currentRoutes.length()).map { currentRoutes.getJSONObject(it).getString("routeId") }.toSet()
                    val currentRegistrations = registrations.filter { it.getString("routeId") in active }
                    val currentAvailable = available.map { it.getJSONObject("route").getString("routeId") }.filter { it in active }
                    if (currentRegistrations.isEmpty() && currentAvailable.isEmpty()) discovery
                    else port.call("meshLibraryLinkExchange", JSONObject().put("pairingSeed", pairing.seed).put("peer", peer.json())
                        .put("peerAddress", peerAddress).put("deviceSeed", seed).put("registrations", JSONArray(currentRegistrations))
                        .put("availableRoutes", JSONArray(currentAvailable)))
                } catch (cancelled: CancellationException) { throw cancelled }
                catch (_: Exception) { continue } // The NAS operation keeps its independent lifetime.
                if (!sameAccount(owner) || peer !in (port.pairing()?.libraryPeers ?: emptyList())) return@withContext true
                if (available.any { !it.optBoolean("sent") }) {
                    available.forEach { it.put("sent", true) }; save(journal)
                }
                run {
                    val remoteRoutes = exchange.getJSONArray("routes")
                    for (index in 0 until remoteRoutes.length()) {
                        val remote = remoteRoutes.getJSONObject(index)
                        val existing = knownLibraries.firstOrNull { sameLibraryRoute(it.second, remote) }?.first ?: continue
                        if (entries(journal, "available").any {
                            it.getString("ownerScope") == existing.scope && DeviceLinkPeer.parse(it.getJSONObject("peer")) == peer &&
                                sameLibraryRoute(it.getJSONObject("route"), remote)
                        }) continue
                        port.call("libraries", JSONObject(), existing)
                        if (!sameAccount(owner) || peer !in (port.pairing()?.libraryPeers ?: emptyList())) return@withContext true
                        val receipts = journal.optJSONArray("available") ?: JSONArray().also { journal.put("available", it) }
                        check(receipts.length() < 256) { "Too many saved library receipts." }
                        receipts.put(JSONObject().put("peer", peer.json()).put("route", remote)
                            .put("ownerScope", existing.scope).put("deviceSeed", seed).put("sent", false))
                        save(journal)
                        state.value = DeviceLibraryProgress("Library verified. Finishing the device connection…")
                    }
                }
                if (port.canBegin()) {
                    val routes = exchange.getJSONArray("routes")
                    for (index in 0 until routes.length()) {
                        val receivedRoute = routes.getJSONObject(index)
                        if (entries(journal, "receivers").any { sameLibraryRoute(it.getJSONObject("route"), receivedRoute) } ||
                            knownLibraries.any { sameLibraryRoute(it.second, receivedRoute) }) continue
                        val request = newRequest(); val revoke = newRequest()
                        if (!sameAccount(owner)) return@withContext true
                        journal.getJSONArray("receivers").put(JSONObject().put("peer", peer.json()).put("route", receivedRoute)
                            .put("requestId", request).put("revokeRequestId", revoke).put("deviceSeed", seed)
                            .put("ownerScope", owner?.scope ?: JSONObject.NULL).put("state", "registering"))
                        save(journal)
                        state.value = DeviceLibraryProgress("Preparing library connection…")
                    }
                }
            }
            true
        }
    }
}
