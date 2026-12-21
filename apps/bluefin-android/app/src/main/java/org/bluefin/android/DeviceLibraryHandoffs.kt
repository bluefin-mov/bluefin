package org.bluefin.android

import org.json.JSONArray
import org.json.JSONObject

/** Account consent is captured before pairing starts, never inferred from a later active account.
 * This small protected journal has no network mutex and is safe to commit inside pairing's receipt boundary.
 */
internal class DeviceLibraryHandoffs(private val store: MeshStore, private val savedWork: () -> Unit = {}) {
    private val lock = Any()
    private fun load(): Pair<MeshRecord, JSONObject> {
        val record = store.load()
        check(record.session == null)
        val journal = record.journal?.let(::JSONObject) ?: JSONObject().put("version", 1).put("items", JSONArray())
        check(journal.getInt("version") == 1 && journal.getJSONArray("items").length() <= 256)
        return record to journal
    }
    private fun items(journal: JSONObject): List<JSONObject> =
        journal.getJSONArray("items").let { values -> (0 until values.length()).map(values::getJSONObject) }
    private fun save(record: MeshRecord, journal: JSONObject) {
        store.compareAndSet(record.revision, journal.toString(), null)
        savedWork()
    }
    fun sharing(scope: String, peers: List<DeviceLinkPeer>): Pair<Boolean, Set<DeviceLinkPeer>> = synchronized(lock) {
        val journal = load().second
        val existing = items(journal)
        (journal.optString("automaticScope") == scope) to peers.filter { peer ->
            existing.any { matches(it, peer, scope) }
        }.toSet()
    }

    /** A single protected commit for saved peers. Explicit withdrawals stay withdrawn. */
    fun share(scope: String, peers: List<DeviceLinkPeer>, automatic: Boolean?) = synchronized(lock) {
        require(scope.isNotBlank())
        val (record, journal) = load()
        val entries = journal.getJSONArray("items")
        val before = entries.length()
        val wasEnabled = journal.optString("automaticScope") == scope
        if (automatic == true) journal.put("automaticScope", scope)
        else if (automatic == false && wasEnabled) journal.remove("automaticScope")
        if (automatic != false) for (peer in peers.distinct()) {
            if (items(journal).any { value ->
                value.optString("issuerScope") == scope && !value.isNull("peer") &&
                    DeviceLinkPeer.parse(value.getJSONObject("peer")) == peer &&
                    (automatic == true || !value.optBoolean("cancelled"))
            }) continue
            check(entries.length() < 256) { "Too many library grants." }
            entries.put(JSONObject().put("requestId", java.util.UUID.randomUUID().toString().replace("-", ""))
                .put("issuerScope", scope).put("peer", peer.json()).put("cancelled", false))
        }
        if (entries.length() != before || (automatic != null && automatic != wasEnabled)) save(record, journal)
    }

    fun begin(requestId: String, issuerScope: String?) = beginScopes(requestId, listOfNotNull(issuerScope))
    fun beginScopes(requestId: String, issuerScopes: List<String>) = synchronized(lock) {
        require(deviceLinkRequestId(requestId))
        val (record, journal) = load()
        if (items(journal).any { it.getString("requestId") == requestId }) return@synchronized
        val scopes = issuerScopes.distinct().ifEmpty { listOf(null) }
        check(scopes.size <= 32 && journal.getJSONArray("items").length() + scopes.size <= 256) { "Too many saved library handoffs." }
        for (scope in scopes) journal.getJSONArray("items").put(JSONObject().put("requestId", requestId)
            .put("issuerScope", scope ?: JSONObject.NULL).put("cancelled", false))
        save(record, journal)
    }
    fun peerSaved(requestId: String, peer: DeviceLinkPeer) = synchronized(lock) {
        val (record, journal) = load(); var changed = false
        for (intent in items(journal).filter { it.getString("requestId") == requestId }) {
            if (!intent.isNull("peer")) check(DeviceLinkPeer.parse(intent.getJSONObject("peer")) == peer) { "The library handoff peer changed." }
            else { intent.put("peer", peer.json()); changed = true }
        }
        if (changed) save(record, journal)
    }
    fun pending(requestId: String? = null): Boolean = synchronized(lock) {
        items(load().second).any { value ->
            (requestId == null || value.getString("requestId") == requestId) &&
                (requestId != null || !value.isNull("peer")) && !value.optBoolean("cancelled") && !value.isNull("issuerScope") && value.isNull("approvedRegistrationId") && !value.optBoolean("alreadyAvailable")
        }
    }
    fun cancelRequest(requestId: String) = cancel { it.getString("requestId") == requestId }
    fun cancelPeer(peer: DeviceLinkPeer) = cancel { !it.isNull("peer") && DeviceLinkPeer.parse(it.getJSONObject("peer")) == peer }
    private fun cancel(matches: (JSONObject) -> Boolean) = synchronized(lock) {
        val (record, journal) = load()
        var changed = false
        for (value in items(journal)) if (matches(value) && !value.optBoolean("cancelled")) {
            value.put("cancelled", true); changed = true
        }
        if (changed) save(record, journal)
    }
    fun cancelPending(scope: String) = cancel {
        it.optString("issuerScope") == scope && it.isNull("approvedRegistrationId") && !it.optBoolean("alreadyAvailable")
    }
    fun withdrawalScopes(): List<String> = synchronized(lock) {
        items(load().second).filter { it.optBoolean("cancelled") && !it.optBoolean("withdrawalSettled") &&
            !it.isNull("peer") && !it.isNull("issuerScope") }.map { it.getString("issuerScope") }.distinct()
    }
    fun shouldWithdraw(notice: JSONObject, scope: String): Boolean = synchronized(lock) {
        items(load().second).any {
            it.optBoolean("cancelled") && it.optString("issuerScope") == scope && !it.isNull("peer") &&
                DeviceLinkPeer.parse(it.getJSONObject("peer")) == DeviceLinkPeer.parse(notice.getJSONObject("peer")) &&
                !it.isNull("route") && sameLibraryRoute(it.getJSONObject("route"), notice.getJSONObject("route")) &&
                (it.isNull("recipientFingerprint") || it.getString("recipientFingerprint") == notice.getString("recipientFingerprint"))
        }
    }
    fun settledWithdrawal(scope: String) = synchronized(lock) {
        val (record, journal) = load(); var changed = false
        for (value in items(journal)) if (value.optBoolean("cancelled") && value.optString("issuerScope") == scope && !value.optBoolean("withdrawalSettled")) {
            value.put("withdrawalSettled", true); changed = true
        }
        if (changed) save(record, journal)
    }

    private fun matches(value: JSONObject, peer: DeviceLinkPeer, scope: String): Boolean =
        !value.optBoolean("cancelled") && value.optString("issuerScope") == scope &&
            !value.isNull("peer") && DeviceLinkPeer.parse(value.getJSONObject("peer")) == peer

    /** The account's route is visible only to peers with this original consent scope. */
    fun offers(peers: List<DeviceLinkPeer>, scope: String, route: JSONObject): JSONArray = synchronized(lock) {
        val (record, journal) = load()
        var changed = false
        val allowed = peers.filter { peer ->
            items(journal).any { value ->
                if (!matches(value, peer, scope)) false
                else if (!value.isNull("route") && !sameLibraryRoute(value.getJSONObject("route"), route)) false
                else {
                    if (value.isNull("route")) { value.put("route", JSONObject(route.toString())); changed = true }
                    true
                }
            }
        }
        if (changed) save(record, journal)
        JSONArray(allowed.map { JSONObject().put("peer", it.json()).put("routes", JSONArray().put(route)) })
    }

    /** A verified notice fixes the separate enrollment key before NAS approval.
     * Completed consent cannot mint a replacement session after revocation.
     */
    fun authorize(notice: JSONObject, scope: String): Boolean = synchronized(lock) {
        val peer = DeviceLinkPeer.parse(notice.getJSONObject("peer"))
        val fingerprint = notice.getString("recipientFingerprint")
        val registration = notice.getString("registrationId")
        require(deviceLinkHex(fingerprint) && deviceLinkHex(registration))
        val (record, journal) = load()
        var changed = false
        val allowed = items(journal).any { value ->
            if (value.optBoolean("alreadyAvailable") || !matches(value, peer, scope) || value.isNull("route") ||
                !sameLibraryRoute(value.getJSONObject("route"), notice.getJSONObject("route")) ||
                (!value.isNull("recipientFingerprint") && value.getString("recipientFingerprint") != fingerprint) ||
                (!value.isNull("approvedRegistrationId") && value.getString("approvedRegistrationId") != registration)) false
            else {
                if (value.isNull("recipientFingerprint")) { value.put("recipientFingerprint", fingerprint); changed = true }
                true
            }
        }
        if (changed) save(record, journal)
        allowed
    }
    /** A recipient's verified availability is not an authorization to create another session. */
    fun available(notice: JSONObject, scope: String): Boolean = synchronized(lock) {
        val peer = DeviceLinkPeer.parse(notice.getJSONObject("peer"))
        val fingerprint = notice.getString("recipientFingerprint")
        require(deviceLinkHex(fingerprint))
        val (record, journal) = load()
        var changed = false
        var matched = false
        for (value in items(journal)) {
            if (matches(value, peer, scope) && !value.isNull("route") &&
                sameLibraryRoute(value.getJSONObject("route"), notice.getJSONObject("route")) &&
                (value.isNull("recipientFingerprint") || value.getString("recipientFingerprint") == fingerprint)) {
                matched = true
                if (!value.optBoolean("alreadyAvailable")) {
                    value.put("recipientFingerprint", fingerprint).put("alreadyAvailable", true); changed = true
                }
            }
        }
        if (changed) save(record, journal)
        matched
    }

    fun approved(notice: JSONObject, scope: String) = synchronized(lock) {
        val peer = DeviceLinkPeer.parse(notice.getJSONObject("peer"))
        val (record, journal) = load()
        var changed = false
        for (value in items(journal)) {
            if (matches(value, peer, scope) && !value.isNull("route") &&
                sameLibraryRoute(value.getJSONObject("route"), notice.getJSONObject("route")) &&
                value.optString("recipientFingerprint") == notice.getString("recipientFingerprint") &&
                value.isNull("approvedRegistrationId")) {
                value.put("approvedRegistrationId", notice.getString("registrationId")); changed = true
            }
        }
        if (changed) save(record, journal)
    }
}

internal fun sameLibraryRoute(left: JSONObject, right: JSONObject): Boolean {
    if (left.optString("routeId") != right.optString("routeId") || left.optString("userId") != right.optString("userId")) return false
    val a = left.optJSONObject("serverAddress") ?: return false
    val b = right.optJSONObject("serverAddress") ?: return false
    return a.optString("service") == b.optString("service") &&
        a.optJSONArray("endpoint_id")?.toString() == b.optJSONArray("endpoint_id")?.toString() &&
        a.optJSONArray("server_certificate_sha256")?.toString() == b.optJSONArray("server_certificate_sha256")?.toString()
}
