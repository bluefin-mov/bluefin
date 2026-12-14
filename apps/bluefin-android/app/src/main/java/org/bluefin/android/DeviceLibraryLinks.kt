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

internal fun normalizeLibraryShortCode(raw: String): String? {
    if (raw.length > 32 || raw.any { it.code > 127 }) return null
    val value = raw.filter { it != '-' && !it.isWhitespace() }.uppercase()
        .map { when (it) { 'O' -> '0'; 'I', 'L' -> '1'; else -> it } }.joinToString("")
    return value.takeIf { it.length == 8 && it.all { c -> c in "0123456789ABCDEFGHJKMNPQRSTVWXYZ" } }
}

internal data class DeviceLibraryPairing(val seed: String, val peers: List<DeviceLinkPeer>, val routes: List<DevicePeerRoute>,
    val invitation: DeviceLinkInvite? = null)
internal data class DeviceLibraryProgress(val message: String = "", val shortCode: String? = null, val retrying: Boolean = false)

/** Only protected owners supply keys or account authority to the shared protocol. */
internal interface DeviceLibraryPort {
    suspend fun pairing(): DeviceLibraryPairing?
    suspend fun seed(): String
    fun account(): Account?
    fun available(): Boolean
    suspend fun canBegin(): Boolean
    suspend fun call(operation: String, fields: JSONObject, owner: Account? = null): JSONObject
    suspend fun accept(session: JSONObject)
    fun directory(): JSONObject? = null
    suspend fun receivePeer(code: String, expected: DeviceLinkPeer): Boolean = error("Peer connection is unavailable.")
}

/** One installation worker; screen disposal never cancels a saved NAS operation. */
internal class DeviceLibraryLinks(
    private val store: MeshStore,
    private val port: DeviceLibraryPort,
    private val scope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
    private val wait: suspend (Long) -> Unit = { delay(it) },
    private val savedWork: () -> Unit = {},
    private val automaticRecovery: Boolean = true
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
                    state.value = state.value.copy(message = "Connection saved. Bluefin will retry automatically.", retrying = true)
                    retry = minOf(retry + 1, delays.lastIndex)
                }
                wait(delays[retry].coerceAtLeast(5_000))
            }
        }
    }

    suspend fun hasPending(): Boolean = mutex.withLock {
        withContext(Dispatchers.IO) {
            val saved = store.load().journal?.let(::JSONObject) ?: return@withContext false
            entries(saved, "receivers").any { !terminal(it) } || entries(saved, "approvals").any { !it.getBoolean("approved") } ||
                entries(saved, "manual").any { !it.getBoolean("approved") } ||
                entries(saved, "lookups").any { it.optString("state") !in setOf("connected", "not_found") }
        }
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
    private fun terminal(value: JSONObject) = value.optString("state") in setOf("connected", "expired", "denied")
    private fun sameAccount(owner: Account?) = port.available() && port.account() == owner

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
                        val request = newRequest(); val identity = port.seed()
                        check(sameAccount(owner)) { "The active connection changed." }
                        lookups.put(JSONObject().put("shortCode", code).put("requestId", request)
                            .put("deviceSeed", identity).put("serverAddress", directory)
                            .put("ownerScope", owner?.scope ?: JSONObject.NULL).put("state", "pending"))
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
            if (peer in (port.pairing()?.peers ?: emptyList()) || port.receivePeer(lookup.getString("code"), peer)) {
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
        val invitation = pairing.invitation ?: run { manualOffer.value = null; return }
        val directory = port.directory() ?: return
        if (owner == null || route == null || !sameServer(directory, route.getJSONObject("serverAddress"))) return
        val offers = journal.optJSONArray("offers") ?: JSONArray().also { journal.put("offers", it) }
        var index = entries(journal, "offers").indexOfFirst { it.getString("handle") == invitation.handle && it.getString("issuerScope") == owner.scope }
        if (index < 0) {
            val request = newRequest()
            if (!sameAccount(owner)) return
            while (offers.length() > 0) offers.remove(0)
            offers.put(JSONObject().put("handle", invitation.handle).put("code", invitation.code)
                .put("requestId", request).put("issuerScope", owner.scope))
            save(journal); index = offers.length() - 1
        }
        val offer = offers.getJSONObject(index)
        if (offer.isNull("shortCode")) {
            val result = port.call("meshConnectOfferPublish", JSONObject().put("requestId", offer.getString("requestId"))
                .put("invitation", offer.getString("code")), owner)
            check(result.getString("requestId") == offer.getString("requestId"))
            val code = checkNotNull(normalizeLibraryShortCode(result.getString("shortCode")))
            offer.put("shortCode", code.substring(0, 4) + "-" + code.substring(4))
                .put("offerId", result.getString("offerId"))
            replace(journal, "offers", index, offer)
        }
        if (sameAccount(owner) && port.pairing()?.invitation?.handle == invitation.handle)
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
            port.call("meshDeviceAccessApprove", JSONObject().put("requestId", approval.getString("requestId"))
                .put("registrationId", approval.getString("registrationId"))
                .put("recipientFingerprint", approval.getString("recipientFingerprint")), owner)
            approval.put("approved", true); replace(journal, "manual", index, approval)
            state.value = DeviceLibraryProgress("Library access approved. The other device will connect automatically.")
        }
    }

    /** A durable step is independently testable without a Compose presentation. */
    suspend fun advance(): Boolean = mutex.withLock {
        withContext(NonCancellable + Dispatchers.IO) {
            if (!port.available()) return@withContext false
            record = store.load()
            check(record.session == null) { "The paired-library journal contains unrelated credentials." }
            val journal = record.journal?.let(::JSONObject) ?: JSONObject().put("version", 1)
                .put("receivers", JSONArray()).put("approvals", JSONArray())
            check(journal.getInt("version") == 1)
            advanceLookups(journal)
            advanceManual(journal)
            val pairing = port.pairing() ?: return@withContext false
            check(journal.getJSONArray("receivers").length() <= 64 && journal.getJSONArray("approvals").length() <= 256)
            val seed = port.seed()
            val owner = port.account()
            val offered = JSONArray()
            if (owner?.meshSessionId != null) {
                offered.put(port.call("meshLibraryLinkRoute", JSONObject(), owner))
                if (!sameAccount(owner)) return@withContext true
            }
            publishOffer(journal, pairing, owner, offered.optJSONObject(0))
            port.call("meshLibraryLinkListen", JSONObject().put("pairingSeed", pairing.seed)
                .put("peers", JSONArray(pairing.peers.map { it.json() })).put("routes", offered))
            val status = port.call("meshLibraryLinkStatus", JSONObject().put("pairingSeed", pairing.seed))
            val notices = status.getJSONArray("notices")
            for (index in 0 until notices.length()) {
                val notice = notices.getJSONObject(index)
                val peer = DeviceLinkPeer.parse(notice.getJSONObject("peer"))
                val route = notice.getJSONObject("route")
                if (owner == null || peer !in pairing.peers || !sameAccount(owner) ||
                    (0 until offered.length()).none { offered.getJSONObject(it).getString("routeId") == route.getString("routeId") }) continue
                if (entries(journal, "approvals").none { it.getJSONObject("notice").getString("registrationId") == notice.getString("registrationId") }) {
                    val request = newRequest()
                    if (!sameAccount(owner)) return@withContext true
                    journal.getJSONArray("approvals").put(JSONObject().put("notice", notice)
                        .put("requestId", request).put("issuerScope", owner.scope).put("approved", false))
                    save(journal)
                }
            }
            for ((index, approval) in entries(journal, "approvals").withIndex()) {
                val notice = approval.getJSONObject("notice")
                val peer = DeviceLinkPeer.parse(notice.getJSONObject("peer"))
                if (owner == null || approval.getString("issuerScope") != owner.scope || !sameAccount(owner) ||
                    peer !in (port.pairing()?.peers ?: emptyList()) ||
                    (0 until offered.length()).none { offered.getJSONObject(it).getString("routeId") == notice.getJSONObject("route").getString("routeId") }) continue
                if (!approval.getBoolean("approved")) {
                    port.call("meshDeviceAccessApprove", JSONObject().put("requestId", approval.getString("requestId"))
                        .put("registrationId", notice.getString("registrationId"))
                        .put("recipientFingerprint", notice.getString("recipientFingerprint")), owner)
                    approval.put("approved", true)
                    replace(journal, "approvals", index, approval)
                }
                port.call("meshLibraryLinkAcknowledge", JSONObject().put("pairingSeed", pairing.seed)
                    .put("registrationIds", JSONArray(listOf(notice.getString("registrationId")))))
            }

            // Poll the NAS before contacting a phone that may now be asleep.
            for ((index, item) in entries(journal, "receivers").withIndex()) {
                val prepared = item.optJSONObject("session")
                if (prepared != null && port.account()?.meshSessionId == prepared.getString("sessionId")) {
                    item.put("state", "connected"); item.remove("session")
                    replace(journal, "receivers", index, item)
                    state.value = DeviceLibraryProgress("Connected to your library")
                    continue
                }
                if (terminal(item) || !sameAccount(null) || item.getString("deviceSeed") != seed) continue
                val route = item.getJSONObject("route")
                val request = item.getString("requestId")
                if (item.isNull("registrationId")) {
                    state.value = DeviceLibraryProgress("Preparing library connection…")
                    val registered = port.call("meshDeviceAccessRegister", JSONObject().put("deviceSeed", seed)
                        .put("deviceLabel", "Bluefin Android").put("requestId", request)
                        .put("serverAddress", route.getJSONObject("serverAddress")))
                    check(registered.getString("requestId") == request && deviceLinkHex(registered.getString("registrationId")))
                    item.put("registrationId", registered.getString("registrationId"))
                        .put("shortCode", registered.getString("shortCode")).put("state", "pending")
                    replace(journal, "receivers", index, item)
                }
                state.value = DeviceLibraryProgress("Waiting for library approval", item.optString("shortCode").takeIf { it.isNotEmpty() })
                val result = port.call("meshDeviceAccessResolve", JSONObject().put("deviceSeed", seed)
                    .put("serverAddress", route.getJSONObject("serverAddress")).put("requestId", request)
                    .put("registrationId", item.getString("registrationId")))
                check(result.getString("requestId") == request && result.getString("registrationId") == item.getString("registrationId"))
                when (result.getString("kind")) {
                    "pending" -> Unit
                    "expired", "denied" -> {
                        item.put("state", result.getString("kind")); replace(journal, "receivers", index, item)
                        state.value = DeviceLibraryProgress(if (result.getString("kind") == "expired") "Library connection expired" else "Library connection declined")
                    }
                    "approved" -> {
                        state.value = DeviceLibraryProgress("Connecting to your library…")
                        val session = port.call("meshDeviceAccessSessionPrepare", JSONObject().put("deviceSeed", seed)
                            .put("serverAddress", route.getJSONObject("serverAddress")).put("session", result.getJSONObject("session"))
                            .put("userId", route.getString("userId")).put("revokeRequestId", item.getString("revokeRequestId")))
                        check(session.getString("deviceSeed") == seed && session.getString("userId") == route.getString("userId"))
                        item.put("session", session).put("state", "connecting"); replace(journal, "receivers", index, item)
                        if (!sameAccount(null)) return@withContext true
                        port.accept(session)
                        item.put("state", "connected"); item.remove("session")
                    replace(journal, "receivers", index, item)
                        state.value = DeviceLibraryProgress("Connected to your library")
                    }
                    else -> error("The library returned an unknown connection state.")
                }
            }
            if (!sameAccount(owner)) return@withContext true

            for (peer in pairing.peers) {
                val current = port.pairing() ?: return@withContext false
                if (peer !in current.peers) continue
                val savedRoute = current.routes.firstOrNull { it.peer == peer }
                val peerAddress = JSONObject().put("endpoint_id", peer.json().getJSONArray("endpoint_id"))
                    .put("server_certificate_sha256", peer.json().getJSONArray("certificate_sha256"))
                    .put("service", "bluefin/library-link/1").put("relay_urls", JSONArray(savedRoute?.relayUrls.orEmpty()))
                    .put("direct_addresses", JSONArray(savedRoute?.directAddresses.orEmpty()))
                val registrations = entries(journal, "receivers").filter {
                    !terminal(it) && !it.isNull("registrationId") && DeviceLinkPeer.parse(it.getJSONObject("peer")) == peer
                }.map { JSONObject().put("routeId", it.getJSONObject("route").getString("routeId"))
                    .put("requestId", it.getString("requestId")).put("registrationId", it.getString("registrationId")) }
                val exchange = try {
                    port.call("meshLibraryLinkExchange", JSONObject().put("pairingSeed", pairing.seed).put("peer", peer.json())
                        .put("peerAddress", peerAddress).put("deviceSeed", seed).put("registrations", JSONArray(registrations)))
                } catch (cancelled: CancellationException) { throw cancelled }
                catch (_: Exception) { continue } // The NAS operation keeps its independent lifetime.
                if (!sameAccount(owner) || peer !in (port.pairing()?.peers ?: emptyList())) return@withContext true
                if (owner == null && port.canBegin()) {
                    val routes = exchange.getJSONArray("routes")
                    for (index in 0 until routes.length()) {
                        val route = routes.getJSONObject(index)
                        if (entries(journal, "receivers").any { it.getJSONObject("route").getString("routeId") == route.getString("routeId") }) continue
                        val request = newRequest(); val revoke = newRequest()
                        if (!sameAccount(null)) return@withContext true
                        journal.getJSONArray("receivers").put(JSONObject().put("peer", peer.json()).put("route", route)
                            .put("requestId", request).put("revokeRequestId", revoke).put("deviceSeed", seed).put("state", "registering"))
                        save(journal)
                        state.value = DeviceLibraryProgress("Preparing library connection…")
                    }
                }
            }
            true
        }
    }
}
