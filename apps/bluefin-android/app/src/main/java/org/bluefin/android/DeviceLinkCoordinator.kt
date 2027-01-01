package org.bluefin.android

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.util.Base64
import java.util.UUID

internal data class DeviceLinkReply(val state: String, val peer: DeviceLinkPeer? = null,
    val invitation: DeviceLinkInvite? = null, val replaceable: Boolean = false,
    val peerAddress: DevicePeerRoute? = null, val issuerState: String? = null,
    val libraryPeerAddress: DevicePeerRoute? = null) {
    companion object {
        fun parse(value: JSONObject, host: Boolean): DeviceLinkReply {
            val state = value.getString("state")
            require(state in if (host) setOf("issued", "used", "expired", "retired", "unavailable", "busy")
                else setOf("prepared", "pending", "confirmed", "expired", "unavailable"))
            val peer = if (value.isNull("peer")) null else DeviceLinkPeer.parse(value.getJSONObject("peer"))
            val invite = if (value.isNull("invitation")) null else DeviceLinkInvite.parse(value.getJSONObject("invitation"))
            val replaceable = if (value.isNull("replaceable")) false else {
                require(value.get("replaceable") is Boolean); value.getBoolean("replaceable")
            }
            require((state in setOf("used", "prepared", "pending", "confirmed")) == (peer != null))
            require((state == "issued") == (invite != null))
            if (state in setOf("issued", "unavailable", "busy")) require(!replaceable)
            val address = if (value.isNull("peerAddress")) null else DevicePeerRoute.confirmedAddress(value.getJSONObject("peerAddress"))
            require(address == null || (state in setOf("used", "confirmed") && address.peer == peer))
            val libraryAddress = value.optJSONObject("libraryPeerAddress")?.let(DevicePeerRoute::confirmedAddress)
            require(libraryAddress == null || (!host && state == "pending" && libraryAddress.peer == peer))
            return DeviceLinkReply(state, peer, invite, replaceable, address, value.optJSONObject("issuerState")?.toString(), libraryAddress)
        }
    }
}

internal fun deviceLinkUsesRelays(operation: String) = operation in setOf("meshDeviceLinkIssue",
    "meshDeviceLinkResolveManual", "meshDeviceLinkMatchStart",
    "meshDeviceLinkClaimPrepare", "meshDeviceLinkClaimConfirm", "meshDeviceLinkClaimAcknowledge",
    "meshDeviceLinkStatus", "meshDeviceLinkRetire", "meshDeviceLinkPersisted")

internal fun deviceLinkRequestFields(operation: String, fields: JSONObject): JSONObject {
    val required = when (operation) {
        "meshIdentityCreate" -> emptySet()
        "meshInviteDecode" -> setOf("code")
        "meshInviteQr" -> setOf("code", "appearance")
        "meshDeviceLinkResolveManual" -> setOf("deviceSeed", "code")
        "meshDeviceLinkMatchStart", "meshDeviceLinkMatchPoll", "meshDeviceLinkMatchStop" -> setOf("deviceSeed", "requestId")
        "meshDeviceLinkIssue", "meshDeviceLinkStatus", "meshDeviceLinkRetire" -> setOf("deviceSeed", "requestId")
        "meshDeviceLinkPersisted" -> setOf("deviceSeed", "requestId", "issuerState")
        "meshDeviceLinkClaimPrepare", "meshDeviceLinkClaimConfirm", "meshDeviceLinkClaimAcknowledge" ->
            setOf("deviceSeed", "requestId", "code")
        else -> error("Unsupported device link operation.")
    }
    val optional = when (operation) {
        "meshDeviceLinkMatchStart" -> setOf("code", "handle", "numericAttempts", "issuerRequestId")
        "meshDeviceLinkMatchPoll" -> setOf("comparison", "confirmed", "savedMatch")
        "meshDeviceLinkIssue" -> setOf("lifetimeSeconds")
        "meshDeviceLinkStatus" -> setOf("issuerState")
        "meshDeviceLinkRetire" -> setOf("savedPeer", "issuerState")
        else -> emptySet()
    }
    val keys = fields.keys().asSequence().toSet()
    require(keys.containsAll(required) && keys.all { it in required || it in optional }) {
        "Device links cannot carry a library account or caller transport settings."
    }
    if ("deviceSeed" in required) require(deviceLinkHex(fields.getString("deviceSeed")))
    if ("requestId" in required) require(deviceLinkRequestId(fields.getString("requestId")))
    if ("code" in required) require(fields.getString("code").let { it.isNotBlank() && meshTextFits(it) && it.none(Char::isISOControl) })
    if ("appearance" in required) require(fields.getString("appearance") in setOf("light", "dark"))
    if ("savedPeer" in keys && !fields.isNull("savedPeer")) DeviceLinkPeer.parse(fields.getJSONObject("savedPeer"))
    return JSONObject(fields.toString())
}

internal enum class DeviceLinkCodeLifetime(val seconds: Int, val label: String) {
    FifteenMinutes(900, "15 minutes"),
    ThirtyMinutes(1_800, "30 minutes"),
    OneHour(3_600, "1 hour"),
    TwoHours(7_200, "2 hours"),
}

/** Only this small adapter depends on the shared v2 operation spelling. */
internal interface DeviceLinkPort {
    fun match(operation: String, fields: JSONObject): JSONObject = error("Device matching is unavailable.")
    fun identity(): String
    fun inspect(code: String): DeviceLinkInspection
    fun resolveManual(seed: String, code: String): DeviceLinkInspection = error("Device code lookup is unavailable.")
    fun issue(seed: String, requestId: String, lifetime: DeviceLinkCodeLifetime): DeviceLinkReply
    fun status(seed: String, requestId: String): DeviceLinkReply
    fun retire(seed: String, requestId: String, savedPeer: DeviceLinkPeer?): DeviceLinkReply
    fun claim(seed: String, pending: DeviceLinkIncoming, operation: String): DeviceLinkReply
    fun qr(code: String, dark: Boolean): ByteArray
    fun savedStatus(seed: String, requestId: String, issuerState: String?) = status(seed, requestId)
    fun savedRetire(seed: String, requestId: String, peer: DeviceLinkPeer?, issuerState: String?) = retire(seed, requestId, peer)
    fun persisted(seed: String, requestId: String, issuerState: String): DeviceLinkReply = status(seed, requestId)
}

internal class NativeDeviceLinkPort(private val call: (String, JSONObject) -> JSONObject) : DeviceLinkPort {
    override fun match(operation: String, fields: JSONObject) = call(operation, fields)
    override fun identity() = call("meshIdentityCreate", JSONObject()).getString("deviceSeed").also { require(deviceLinkHex(it)) }
    override fun inspect(code: String) = DeviceLinkInspection.parse(call("meshInviteDecode", JSONObject().put("code", code)))
    override fun resolveManual(seed: String, code: String) = DeviceLinkInspection.parse(
        call("meshDeviceLinkResolveManual", JSONObject().put("deviceSeed", seed).put("code", code)))
    private fun fields(seed: String, requestId: String) = JSONObject().put("deviceSeed", seed).put("requestId", requestId)
    override fun issue(seed: String, requestId: String, lifetime: DeviceLinkCodeLifetime) =
        DeviceLinkReply.parse(call("meshDeviceLinkIssue", fields(seed, requestId)
            .put("lifetimeSeconds", lifetime.seconds)), true)
    override fun status(seed: String, requestId: String) =
        DeviceLinkReply.parse(call("meshDeviceLinkStatus", fields(seed, requestId)), true)
    override fun retire(seed: String, requestId: String, savedPeer: DeviceLinkPeer?) =
        DeviceLinkReply.parse(call("meshDeviceLinkRetire", fields(seed, requestId)
            .put("savedPeer", savedPeer?.json() ?: JSONObject.NULL)), true)
    override fun claim(seed: String, pending: DeviceLinkIncoming, operation: String): DeviceLinkReply {
        require(operation in setOf("meshDeviceLinkClaimPrepare", "meshDeviceLinkClaimConfirm", "meshDeviceLinkClaimAcknowledge"))
        return DeviceLinkReply.parse(call(operation, fields(seed, pending.requestId).put("code", pending.code)), false)
    }
    override fun savedStatus(seed: String, requestId: String, issuerState: String?) =
        DeviceLinkReply.parse(call("meshDeviceLinkStatus", fields(seed, requestId)
            .put("issuerState", issuerState?.let(::JSONObject) ?: JSONObject.NULL)), true)
    override fun savedRetire(seed: String, requestId: String, peer: DeviceLinkPeer?, issuerState: String?) =
        DeviceLinkReply.parse(call("meshDeviceLinkRetire", fields(seed, requestId)
            .put("savedPeer", peer?.json() ?: JSONObject.NULL)
            .put("issuerState", issuerState?.let(::JSONObject) ?: JSONObject.NULL)), true)
    override fun persisted(seed: String, requestId: String, issuerState: String) =
        DeviceLinkReply.parse(call("meshDeviceLinkPersisted", fields(seed, requestId).put("issuerState", JSONObject(issuerState))), true)
    override fun qr(code: String, dark: Boolean): ByteArray {
        val text = call("meshInviteQr", JSONObject().put("code", code)
            .put("appearance", if (dark) "dark" else "light")).getString("pngBase64")
        require(text.length in 1..1_398_104)
        return Base64.getDecoder().decode(text).also { require(it.size in 1..1024 * 1024) }
    }
}

/** Public presentation only. A provisional peer stays inside the encrypted journal. */
internal data class DeviceLinkView(val revision: Long, val invitation: DeviceLinkInvite?,
    val peers: List<DeviceLinkPeer>, val pending: Boolean, val expiredClaim: Boolean = false,
    val notice: String? = null, val music: DevicePeerMusicView = DevicePeerMusicView(),
    val mesh: DeviceMeshView = DeviceMeshView())

/**
 * The mutex covers native effects and their durable journal transitions. Cancellation
 * can prevent admission, but cannot abandon an acquired effect before its receipt is saved.
 * The v2 transport never grants media access; this is an independent device identity.
 */
internal class DeviceLinkCoordinator(private val ledger: DeviceLinkLedger, private val port: DeviceLinkPort,
    private val clock: () -> Long = System::currentTimeMillis,
    private val requestId: () -> String = { UUID.randomUUID().toString().replace("-", "").lowercase() },
    private val automaticObservation: Boolean = true,
    private val music: DevicePeerMusicResources? = null,
    private val protocols: DeviceMeshProtocols? = null,
    private val observerScope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
    private val waitForObservation: suspend (Long) -> Unit = { delay(it) },
    private val savedWork: () -> Unit = {},
    private val libraryConsentScope: () -> String? = { null },
    private val pairingStarted: (String, String?) -> Unit = { _, _ -> },
    private val pairingPeerSaved: (String, DeviceLinkPeer) -> Unit = { _, _ -> },
    private val libraryHandoffPending: (String) -> Boolean = { false },
    private val cancelLibraryHandoff: (String) -> Unit = {},
    private val removeLibraryHandoffs: (DeviceLinkPeer) -> Unit = {},
    private val libraryConsentScopes: (() -> List<String>)? = null,
    private val pairingStartedScopes: ((String, List<String>) -> Unit)? = null) {
    private val mutex = Mutex()
    private var observation: Job? = null
    private var observationKey: String? = null
    private var record = DeviceLinkSnapshot(0, null)
    private var notice: String? = null
    private var restoredIssuer: Pair<String, String>? = null
    private val nearbyRevision = MutableStateFlow(0L)
    val nearbyChanges: StateFlow<Long> get() = nearbyRevision

    private var remote: NativeRemoteLink? = null

    suspend fun remoteTargets(): List<NativeRemoteTarget> = withContext(Dispatchers.IO) {
        mutex.withLock {
            val snapshot = ledger.load()
            val profile = snapshot.profile ?: return@withLock emptyList()
            profile.peers.filter { profile.remoteRoute(it) != null }.map { NativeRemoteTarget(it, snapshot.revision) }
        }
    }

    // Re-read the exact journal after the system prompt. Never hold the
    // coordinator mutex during network or decoder work, even while connecting.
    suspend fun withRemoteLink(target: NativeRemoteTarget, stop: () -> Unit,
        view: (NativeRemoteLink) -> Boolean): Boolean = withContext(Dispatchers.IO) {
        val link = mutex.withLock {
            check(remote == null)
            NativeRemoteLink.acquire(ledger.load(), target, stop).also { remote = it }
        }
        try {
            currentCoroutineContext().ensureActive()
            view(link)
        } finally {
            withContext(NonCancellable) { mutex.withLock { if (remote === link) remote = null } }
        }
    }

    private fun profile() = checkNotNull(record.profile) { "No device identity is saved." }
    private fun save(next: DeviceLinkProfile) {
        remote?.takeUnless { it.current(next) }?.let { remote = null; it.stop() }
        record = ledger.save(record, next)
        nearbyRevision.value = record.revision
        if (next.incoming != null || next.outgoing != null) savedWork()
    }
    private fun view(): DeviceLinkView {
        val current = record.profile
        val outgoing = current?.outgoing
        val visible = outgoing?.invite?.takeIf { !outgoing.closing && it.expiresAtUnixMs > clock() }
        return DeviceLinkView(record.revision, visible, current?.peers.orEmpty(),
            outgoing != null || current?.incoming != null, current?.incoming?.expired == true,
            notice ?: if (current?.incoming?.expired == true) "The saved request expired. Clear it before scanning a fresh code." else null,
            music?.view() ?: DevicePeerMusicView(), protocols?.view(current) ?: DeviceMeshView())
    }
    private suspend fun <T> owned(restore: Boolean = true, work: () -> T): T = mutex.withLock {
        currentCoroutineContext().ensureActive()
        withContext(NonCancellable + Dispatchers.IO) {
            record = ledger.load()
            notice = null
            try { if (restore) restoreIssuerBeforeServices(); work() } finally { observeIfNeeded() }
        }
    }
    private fun identity(): DeviceLinkProfile {
        if (record.profile == null) save(DeviceLinkProfile(port.identity()))
        return profile()
    }
    private fun nextRequest(): String = requestId().also { require(deviceLinkRequestId(it)) }

    private fun restoreIssuerBeforeServices() {
        val current = record.profile ?: return
        val outgoing = current.outgoing ?: return
        if (restoredIssuer == (current.seed to outgoing.requestId)) return
        updateIssue(port.savedStatus(current.seed, outgoing.requestId, outgoing.issuerState))
        check(record.profile?.outgoing == null || restoredIssuer == (current.seed to outgoing.requestId)) {
            "The saved connection listener is still being restored."
        }
    }

    suspend fun inspect(code: String): DeviceLinkInspection = withContext(Dispatchers.IO) {
        require(meshTextFits(code) && code.isNotBlank())
        port.inspect(code)
    }

    suspend fun libraryLinkSnapshot(): DeviceLibraryPairing? = owned {
        record.profile?.takeIf { it.meshEnabled }?.let {
            val provisional = it.incoming?.takeIf { value -> value.phase == "confirming" && !value.expired }?.libraryPeerAddress
            DeviceLibraryPairing(it.seed, it.peers, it.peerRoutes + listOfNotNull(provisional),
                it.outgoing?.takeIf { value -> !value.closing }?.invite?.takeIf { value -> value.expiresAtUnixMs > clock() },
                provisional?.peer)
        }
    }

    suspend fun refresh(): DeviceLinkView = owned(restore = false) {
        record.profile?.outgoing?.let { updateIssue(port.savedStatus(profile().seed, it.requestId, it.issuerState)) }
        record.profile?.incoming?.takeIf { !it.expired }?.let { advanceClaim() }
        view()
    }
    suspend fun resume(): DeviceLinkView = refresh()

    suspend fun showCode(lifetime: DeviceLinkCodeLifetime = DeviceLinkCodeLifetime.ThirtyMinutes,
        consentScope: String? = libraryConsentScope(),
        consentScopes: List<String>? = libraryConsentScopes?.invoke()): DeviceLinkView = owned(restore = false) {
        var current = identity()
        check(current.incoming == null) { "Finish the saved incoming connection before showing a new code." }
        current.outgoing?.let { outgoing ->
            updateIssue(port.savedStatus(current.seed, outgoing.requestId, outgoing.issuerState))
            current = profile()
        }
        if (current.outgoing == null) {
            check(current.peers.size < deviceLinkMaximumPeers) { "Remove an old linked device before adding another." }
            val outgoing = DeviceLinkOutgoing(nextRequest())
            pairingStartedScopes?.invoke(outgoing.requestId, consentScopes ?: listOfNotNull(consentScope))
                ?: pairingStarted(outgoing.requestId, consentScope)
            save(current.copy(outgoing = outgoing)) // Before Issue, even if its reply is lost.
            updateIssue(port.issue(current.seed, outgoing.requestId, lifetime), fresh = true)
        }
        view()
    }

    suspend fun closeCode(): DeviceLinkView = owned(restore = false) {
        profile().outgoing?.let { outgoing ->
            save(profile().copy(outgoing = outgoing.copy(closing = true)))
            settleIssue()
        }
        view()
    }

    private fun durableIssuer(reply: DeviceLinkReply): DeviceLinkReply {
        var result = reply
        repeat(8) {
            val snapshot = result.issuerState ?: return issuerRestored(result)
            val outgoing = profile().outgoing ?: return result
            if (outgoing.issuerState != snapshot) save(profile().copy(outgoing = outgoing.copy(issuerState = snapshot)))
            result = port.persisted(profile().seed, outgoing.requestId, snapshot)
            if (result.issuerState == snapshot) return issuerRestored(result)
        }
        error("The connection is progressing. Its saved state will resume automatically.")
    }

    private fun issuerRestored(reply: DeviceLinkReply): DeviceLinkReply {
        if (reply.state in setOf("issued", "used", "expired", "retired")) {
            profile().outgoing?.let { restoredIssuer = profile().seed to it.requestId }
        }
        return reply
    }

    private fun updateIssue(response: DeviceLinkReply, fresh: Boolean = false) {
        val reply = durableIssuer(response)
        val outgoing = profile().outgoing ?: return
        when (reply.state) {
            "issued" -> {
                val invite = checkNotNull(reply.invitation)
                // A pre-upgrade journal can gain a manual code, never a different invitation.
                val saved = outgoing.invite
                check(saved == null || saved == invite || (saved.manualCode == null && saved == invite.copy(manualCode = null))) {
                    "The saved invitation changed. Keep the pending connection and retry."
                }
                if (saved != invite) save(profile().copy(outgoing = outgoing.copy(invite = invite,
                    numericAttempts = if (fresh && saved == null) 0 else outgoing.numericAttempts)))
                if (profile().outgoing!!.closing || invite.expiresAtUnixMs <= clock()) settleIssue()
            }
            "used", "expired", "retired" -> {
                if (!outgoing.closing) save(profile().copy(outgoing = outgoing.copy(closing = true)))
                settleIssue()
            }
            "unavailable" -> {
                // This is the protocol's typed missing-host result, not a generic exception.
                save(profile().copy(outgoing = null))
                notice = "The previous code is no longer active. Tap the logo for a fresh code."
            }
            "busy" -> notice = "Another connection is still active. Resume after it finishes."
            else -> error("The device link returned an invalid state.")
        }
    }

    private fun settleIssue() {
        val current = profile()
        val outgoing = current.outgoing ?: return
        // Atomic sealing catches a confirmation that wins after our last status check.
        val sealed = durableIssuer(port.savedRetire(current.seed, outgoing.requestId, null, outgoing.issuerState))
        when (sealed.state) {
            "used" -> {
                val peer = checkNotNull(sealed.peer)
                check(outgoing.peer == null || outgoing.peer == peer) { "The linked device changed. Keep the saved identity." }
                val saved = profile().remember(peer, sealed.peerAddress)
                save(saved.copy(outgoing = checkNotNull(profile().outgoing).copy(closing = true, peer = peer)))
                pairingPeerSaved(outgoing.requestId, peer)
                if (libraryHandoffPending(outgoing.requestId)) {
                    notice = "Devices saved. Finishing shared library access…"
                    return
                }
                // Only the durable exact peer authorizes final listener retirement.
                val acknowledged = durableIssuer(port.savedRetire(current.seed, outgoing.requestId, peer, profile().outgoing?.issuerState))
                check(acknowledged.state == "used" && acknowledged.peer == peer) { "The device link receipt changed. Resume to recover it." }
                if (acknowledged.peerAddress != null) save(profile().remember(peer, acknowledged.peerAddress))
                if (acknowledged.replaceable) {
                    save(profile().copy(outgoing = null))
                    notice = "Device linked."
                } else notice = "Device saved. Waiting for the other device to save its receipt."
            }
            "expired", "retired" -> {
                check(sealed.replaceable && sealed.peer == null)
                cancelLibraryHandoff(outgoing.requestId)
                save(profile().copy(outgoing = null))
                notice = if (sealed.state == "expired") "The code expired. Tap the logo for a fresh code." else "Code closed."
            }
            "unavailable" -> {
                save(profile().copy(outgoing = null))
                notice = "The code is no longer active. Saved device links are preserved."
            }
            else -> error("The device link could not be safely retired. Resume to try again.")
        }
    }

    private fun currentOffer(seed: String, handle: String): DeviceLinkOutgoing {
        val outgoing = checkNotNull(profile().outgoing)
        val issued = checkNotNull(outgoing.invite)
        check(profile().seed == seed && !outgoing.closing && outgoing.peer == null &&
            issued.handle == handle && issued.expiresAtUnixMs > clock())
        return outgoing
    }

    // MatchStart locates a public listener. Only a comparison accepted on
    // both devices can produce an invitation for the normal claim journal.
    private suspend fun matchDevice(seed: String, handle: String?, locator: String?,
        publish: (String) -> Unit, review: suspend (String) -> Boolean): String? {
        val request = nextRequest()
        fun fields() = JSONObject().put("deviceSeed", seed).put("requestId", request)
        val start = fields().put("handle", handle).put("code", locator)
        val offer = handle?.let { owned { currentOffer(seed, it) } }
        if (offer != null) {
            val attempts = checkNotNull(offer.numericAttempts)
            check(attempts in 0 until 5)
            start.put("issuerRequestId", offer.requestId).put("numericAttempts", attempts)
        }
        var delivered = false
        try {
            var reply = withContext(Dispatchers.IO) { port.match("meshDeviceLinkMatchStart", start) }
            if (handle != null) {
                val code = reply.get("locator") as String
                publish(requireNotNull(normalizeDeviceLocator(code) ?: normalizeDeviceLocator(code, legacyPeer = true)))
            }
            var approved = false
            while (reply.getString("state") == "waiting") {
                val poll = fields()
                if (!reply.isNull("saveMatch")) {
                    check(handle != null && offer != null && reply.isNull("comparison"))
                    val change = reply.getJSONObject("saveMatch")
                    val attempt = change.get("attempt") as Int
                    val consume = change.get("consume") as Boolean
                    owned {
                        val latest = currentOffer(seed, handle)
                        check(latest.requestId == offer.requestId)
                        val previous = checkNotNull(latest.numericAttempts)
                        check(attempt in 1..5 && if (consume) approved && attempt == previous else attempt == previous + 1)
                        save(profile().copy(outgoing = latest.copy(numericAttempts = if (consume) null else attempt)))
                    }
                    delivered = consume
                    if (!consume) approved = false
                    poll.put("savedMatch", change)
                } else if (!reply.isNull("comparison")) {
                    val digits = reply.getString("comparison")
                    approved = review(digits)
                    poll.put("comparison", digits).put("confirmed", approved)
                } else delay(300)
                reply = withContext(Dispatchers.IO) { port.match("meshDeviceLinkMatchPoll", poll) }
            }
            check(approved && (handle == null || delivered) && reply.getString("state") == "matched")
            return if (handle == null) reply.getString("code") else null
        } finally {
            withContext(NonCancellable + Dispatchers.IO) {
                runCatching { port.match("meshDeviceLinkMatchStop", fields()) }
            }
        }
    }

    suspend fun offerLocator(handle: String, publish: (String) -> Unit, review: suspend (String) -> Boolean) {
        val seed = owned {
            check(profile().outgoing?.invite?.handle == handle)
            profile().seed
        }
        matchDevice(seed, handle, null, publish, review)
    }

    suspend fun receiveManualCode(raw: String, review: suspend (String) -> Boolean = { false },
        legacyPeer: Boolean = false, stillCurrent: () -> Boolean = { true }): DeviceLinkView {
        val locator = normalizeDeviceLocator(raw, legacyPeer)
        val manual = if (legacyPeer) null else normalizeDeviceLinkManualCode(raw)
        val code = requireNotNull(locator ?: manual) {
            "Check the connection code and try again."
        }
        val consent = libraryConsentScope()
        val scopes = libraryConsentScopes?.invoke()
        val seed = owned(restore = false) {
            val current = identity()
            check(current.outgoing == null) { "Close this device's current code before using another device's code." }
            check(current.incoming == null) { "Resume the saved connection before using another code." }
            current.seed
        }
        // Discovery has no claim side effects. Leave the journal free while the peer is located.
        val invite = if (locator != null) {
            val capsule = requireNotNull(matchDevice(seed, null, locator, {}, review))
            inspect(capsule)
        } else withContext(Dispatchers.IO) { port.resolveManual(seed, code) }
        check(stillCurrent() && consent == libraryConsentScope() && scopes == libraryConsentScopes?.invoke()) {
            "The code or library selection changed. Connect again with the current selection."
        }
        require(invite.isDeviceLink) { "Enter the device code shown in Bluefin Connect." }
        return receive(invite.code, consentScope = consent, consentScopes = scopes)
    }

    suspend fun receive(code: String, consentScope: String? = libraryConsentScope(),
        consentScopes: List<String>? = libraryConsentScopes?.invoke()): DeviceLinkView = owned(restore = false) {
        var current = identity()
        check(current.outgoing == null) { "Close this device's current code before using another device's code." }
        val pending = current.incoming
        if (pending == null) {
            check(current.peers.size < deviceLinkMaximumPeers) { "Remove an old linked device before adding another." }
            val inspected = port.inspect(code)
            require(inspected.isDeviceLink) { "Use Library account settings for an account invitation." }
            require(inspected.expiresAtUnixMs > clock()) { "This code has expired. Ask for a fresh code." }
            val next = DeviceLinkIncoming(nextRequest(), inspected.code)
            pairingStartedScopes?.invoke(next.requestId, consentScopes ?: listOfNotNull(consentScope))
                ?: pairingStarted(next.requestId, consentScope)
            save(current.copy(incoming = next)) // Before Prepare, retaining exact identity and request.
        } else {
            require(pending.code == code) { "Resume the saved connection before using another code." }
        }
        advanceClaim()
        view()
    }

    private fun advanceClaim() {
        var current = profile()
        var pending = current.incoming ?: return
        if (pending.expired) {
            notice = "The saved request expired. Clear it before scanning a fresh code."
            return
        }
        if (pending.phase == "preparing") {
            val reply = port.claim(current.seed, pending, "meshDeviceLinkClaimPrepare")
            if (reply.state != "prepared") { claimUnavailable(reply, pending); return }
            pending = pending.copy(phase = "confirming", peer = checkNotNull(reply.peer))
            save(profile().copy(incoming = pending)) // Provisional peer is durable before Confirm.
        }
        if (pending.phase == "confirming") {
            val reply = port.claim(current.seed, pending, "meshDeviceLinkClaimConfirm")
            if (reply.state == "pending") {
                check(reply.peer == pending.peer)
                // Only an authenticated Pending Confirm permits the library-only side channel.
                // It never promotes this provisional identity to music, groups, or generic peers.
                if (reply.libraryPeerAddress != null && pending.libraryPeerAddress != reply.libraryPeerAddress) {
                    pending = pending.copy(libraryPeerAddress = reply.libraryPeerAddress)
                    save(profile().copy(incoming = pending))
                }
                notice = "Devices are connecting. Adding shared libraries…"
                return
            }
            if (reply.state != "confirmed") { claimUnavailable(reply, pending); return }
            check(reply.peer == pending.peer) { "The device identity changed. Keep the saved request." }
            pending = pending.copy(phase = "acknowledging")
            current = profile().remember(checkNotNull(pending.peer), reply.peerAddress)
            save(current.copy(incoming = pending)) // Peer promotion and pending acknowledgment are one CAS.
        }
        if (pending.phase == "acknowledging") {
            pairingPeerSaved(pending.requestId, checkNotNull(pending.peer))
            if (libraryHandoffPending(pending.requestId)) {
                notice = "Devices saved. Finishing shared library access…"
                return
            }
            val reply = port.claim(profile().seed, pending, "meshDeviceLinkClaimAcknowledge")
            when (reply.state) {
                "confirmed" -> {
                    check(reply.peer == pending.peer)
                    save(profile().remember(checkNotNull(pending.peer), reply.peerAddress).copy(incoming = null))
                    notice = "Device linked."
                }
                "expired" -> {
                    // Confirm already proved both durable peer records before this phase.
                    save(profile().copy(incoming = null))
                    notice = "Device linked. The final confirmation window has ended."
                }
                "pending", "unavailable" -> notice = "Device saved. Resume to finish its confirmation."
                else -> error("The final device receipt is invalid.")
            }
        }
    }

    private fun claimUnavailable(reply: DeviceLinkReply, pending: DeviceLinkIncoming) {
        when (reply.state) {
            "expired" -> {
                save(profile().copy(incoming = pending.copy(expired = true)))
                notice = "The saved request expired. Clear it before scanning a fresh code."
            }
            "unavailable" -> notice = "The other device is unavailable. Resume this same request to try again."
            else -> error("The device link returned an invalid claim state.")
        }
    }

    suspend fun clearExpiredClaim(): DeviceLinkView = owned {
        val current = profile()
        check(current.incoming?.expired == true) { "Keep this unfinished request and resume it." }
        cancelLibraryHandoff(checkNotNull(current.incoming).requestId)
        save(current.copy(incoming = null))
        notice = "Expired request cleared. Your device identity and saved links are preserved."
        view()
    }

    suspend fun forget(peer: DeviceLinkPeer): DeviceLinkView = owned {
        val current = profile()
        check(current.outgoing == null && current.incoming == null) { "Finish the pending connection before removing a device." }
        remote?.takeIf { it.connects(peer) }?.let { remote = null; it.stop() }
        removeLibraryHandoffs(peer)
        music?.forget(current.seed, peer) // Fence this peer's grants/readers before removing its protected identity.
        protocols?.forget(current.seed, peer)
        save(current.copy(peers = current.peers.filterNot { it == peer }, peerRoutes = current.peerRoutes.filterNot { it.peer == peer },
            meshGroups = current.meshGroups.map { group ->
            group.copy(peerEndpoints = group.peerEndpoints.filterNot { it == peer.endpointId })
        }))
        notice = "Saved device removed."
        view()
    }

    private fun songs() = checkNotNull(music) { "Local song sharing is unavailable in this build." }
    suspend fun importedAudio(): ImportedAudioCatalog = owned { songs().catalog() }
    suspend fun importAudio(path: String, title: String): ImportedAudioCatalog = owned { songs().importAudio(path, title) }
    suspend fun removeAudio(id: String): ImportedAudioCatalog = owned { songs().removeAudio(id) }
    suspend fun shareAudio(peer: DeviceLinkPeer, id: String): DeviceLinkView = owned {
        val current = profile()
        require(peer in current.peers) { "Link this exact device before sharing a song." }
        songs().share(current.seed, peer, id)
        view()
    }
    suspend fun stopSharing(grantId: String): DeviceLinkView = owned {
        songs().stopSharing(grantId); view()
    }
    suspend fun openSong(offer: PeerMusicOffer): PeerMusicReader {
        var acquired: PeerMusicReader? = null
        try {
            return owned {
                val current = profile()
                require(offer.issuer in current.peers) { "Link the device that shared this song first." }
                songs().open(current.seed, offer.issuer, offer).also { acquired = it }
            }
        } catch (cancelled: CancellationException) {
            withContext(NonCancellable) { acquired?.let { closeSong(it.handle) } }
            throw cancelled
        }
    }
    suspend fun closeSong(handle: String): DeviceLinkView = owned { songs().close(handle); view() }

    private fun mesh() = checkNotNull(protocols) { "The device mesh is unavailable in this build." }
    suspend fun nearbyConfiguration(): DevicePeerNearbyConfiguration = owned {
        mesh().nearbyConfiguration(identity())
    }
    suspend fun refreshNearbyRoute(sighting: DevicePeerDiscovery) {
        val prepared = owned {
            val current = profile()
            require(current.meshEnabled && sighting.peer in current.peers)
            Triple(record.revision, current, mesh().prepareRouteProbe(current, sighting))
        }
        // Discovery is untrusted and may be slow. Neither the protected journal
        // nor other peers' controls wait behind this authenticated network probe.
        val verified = withContext(Dispatchers.IO) { prepared.third.verify() }
        currentCoroutineContext().ensureActive()
        owned {
            val current = profile()
            check(record.revision == prepared.first && current.seed == prepared.second.seed &&
                current.meshEnabled && sighting.peer in current.peers) { "This nearby observation is no longer current." }
            require(verified.peer == sighting.peer)
            val previous = current.peerRoutes.firstOrNull { it.peer == verified.peer }
            require(verified.relayUrls.all { it in previous?.relayUrls.orEmpty() })
            if (previous != verified) {
                save(current.copy(peerRoutes = current.peerRoutes.filterNot { it.peer == verified.peer } + verified))
                mesh().refresh(profile())
            }
        }
    }
    suspend fun refreshMesh(): DeviceLinkView = owned {
        record.profile?.let { current ->
            try { mesh().refresh(current) } catch (error: Exception) { mesh().failed(error) }
        }
        view()
    }
    suspend fun setMeshEnabled(enabled: Boolean): DeviceLinkView = owned {
        val current = identity()
        // Commit pause/restore intent first; a restart cannot silently undo a successful save.
        save(current.copy(meshEnabled = enabled))
        if (enabled) mesh().refresh(profile()) else mesh().pause(current.seed)
        view()
    }
    suspend fun meshNetworkChanged(): DeviceLinkView = owned {
        record.profile?.let { current ->
            try { mesh().networkChanged(current) } catch (error: Exception) { mesh().failed(error) }
        }
        view()
    }
    suspend fun joinMeshGroup(name: String, code: String?, peers: List<DeviceLinkPeer>): DeviceLinkView = owned {
        val current = identity()
        require(peers.isNotEmpty() && peers.all { it in current.peers }) { "Select linked devices for this group." }
        val group = if (code.isNullOrBlank()) DeviceMeshGroup.create(name, peers) else DeviceMeshGroup.fromCode(name, code, peers)
        val next = current.meshGroups.filterNot { it.topic == group.topic } + group
        require(next.size <= meshMaximumGroups) { "Leave an existing group before creating another." }
        save(current.copy(meshGroups = next))
        mesh().refresh(profile()); view()
    }
    suspend fun leaveMeshGroup(topic: String): DeviceLinkView = owned {
        val current = profile()
        save(current.copy(meshGroups = current.meshGroups.filterNot { it.topic == topic }))
        mesh().refresh(profile()); view()
    }
    suspend fun notifyMeshGroup(topic: String): DeviceLinkView = owned { mesh().notify(profile(), topic); view() }
    suspend fun shareMeshBlob(peer: DeviceLinkPeer, bytes: ByteArray): DeviceBlobOffer = owned { mesh().share(profile(), peer, bytes) }
    suspend fun revokeMeshBlob(grantId: String): DeviceLinkView = owned { mesh().revoke(profile().seed, grantId); view() }
    suspend fun receiveMeshBlob(offer: DeviceBlobOffer): ByteArray {
        val download = owned { mesh().beginReceive(profile(), offer) }
        var received: ByteArray? = null
        try {
            // Range I/O holds only this transfer's fence. Peer removal and other
            // grants keep their own coordinator admission while a range waits.
            withContext(Dispatchers.IO) { received = download.receive() }
            val delivered = owned { mesh().finishReceive(profile(), download, checkNotNull(received)) }
            received = null
            return delivered
        } finally {
            received?.fill(0)
            withContext(NonCancellable) { owned { mesh().closeReceive(download) } }
        }
    }

    suspend fun qr(invite: DeviceLinkInvite, dark: Boolean): ByteArray = owned {
        val outgoing = profile().outgoing
        check(outgoing != null && outgoing.invite == invite && !outgoing.closing && invite.expiresAtUnixMs > clock()) { "This code is no longer active." }
        port.qr(invite.code, dark)
    }

    private fun observeIfNeeded() {
        if (!automaticObservation) return
        val current = record.profile ?: return
        val key = current.outgoing?.requestId ?: current.incoming?.takeIf { !it.expired }?.requestId ?: return
        if (observationKey == key && observation?.isActive == true) return
        observation?.cancel()
        observationKey = key
        val job = observerScope.launch(start = CoroutineStart.LAZY) {
            val ownedJob = currentCoroutineContext()[Job]
            try {
                val delays = longArrayOf(1_000, 2_000, 4_000, 8_000, 15_000, 30_000)
                var retry = 0
                // The saved protocol state, not a screen lifetime or poll count, owns recovery.
                while (true) {
                    waitForObservation(delays[retry])
                    try {
                        val result = refresh()
                        if (!result.pending || result.expiredClaim) return@launch
                        retry = 0
                    } catch (cancelled: CancellationException) { throw cancelled }
                    catch (_: Exception) {
                        retry = minOf(retry + 1, delays.lastIndex)
                        mutex.withLock {
                            notice = "Connection saved. Bluefin will retry automatically."
                            nearbyRevision.value += 1
                        }
                    }
                }
            } catch (_: CancellationException) {
                // Acquired transitions finish in NonCancellable; protected state survives shutdown.
            } finally {
                withContext(NonCancellable) {
                    mutex.withLock {
                        if (observation === ownedJob) { observation = null; observationKey = null }
                    }
                }
            }
        }
        observation = job
        job.start()
    }
}
