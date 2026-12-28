package org.bluefin.android

import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class DeviceLibraryHandoffsTest {
    private val peer = DeviceLinkPeer("02".repeat(32), "03".repeat(32))
    private val request = "04".repeat(16)
    private val scope = "05".repeat(32)
    private val route get() = JSONObject().put("routeId", "06".repeat(32)).put("userId", "account")
        .put("serverAddress", JSONObject().put("service", "bluefin/connect/1")
            .put("endpoint_id", JSONArray(List(32) { 7 })).put("server_certificate_sha256", JSONArray(List(32) { 8 })))
        .put("label", "Library")
    private fun notice(id: String = "09".repeat(32), fingerprint: String = "10".repeat(32)) =
        JSONObject().put("peer", peer.json()).put("route", route).put("requestId", "11".repeat(32))
            .put("registrationId", id).put("recipientFingerprint", fingerprint)
    private class Store : MeshStore {
        var value = MeshRecord()
        var unavailable = false
        override fun load(): MeshRecord { check(!unavailable) { "Protected storage locked" }; return value }
        override fun compareAndSet(expectedRevision: Long, journal: String?, session: String?): MeshRecord {
            check(!unavailable && expectedRevision == value.revision)
            return MeshRecord(expectedRevision + 1, journal, session).also { value = it }
        }
    }
    @Test fun onlyAnExplicitPeerGrantCanShareOrRegrantWithdrawnLinks() {
        val store = Store()
        val handoffs = DeviceLibraryHandoffs(store)
        val existing = listOf(peer)
        assertFalse(handoffs.sharing(scope, existing).first)
        assertTrue(runCatching { handoffs.share(scope, existing, true) }.isFailure)
        handoffs.share(scope, existing, null)
        val saved = DeviceLibraryHandoffs(store)
        assertEquals(false to setOf(peer), saved.sharing(scope, existing))
        assertFalse(saved.sharing("other", existing).first)
        saved.cancelPeer(peer)
        assertTrue(runCatching { saved.share(scope, existing, true) }.isFailure)
        assertTrue(saved.sharing(scope, existing).second.isEmpty())
        saved.share(scope, existing, null)
        saved.share(scope, existing, false)
        assertEquals(false to setOf(peer), saved.sharing(scope, existing))
    }

    @Test fun restartPreservesOriginalScopeAndNeverGrantsTheNewCurrentAccount() {
        val store = Store()
        val first = DeviceLibraryHandoffs(store)
        first.begin(request, scope)
        first.begin(request, "different-account")
        first.peerSaved(request, peer)
        val recovered = DeviceLibraryHandoffs(store)
        assertEquals(0, recovered.offers(listOf(peer), "different-account", route).length())
        assertEquals(1, recovered.offers(listOf(peer), scope, route).length())
        assertTrue(recovered.authorize(notice(), scope))
        assertNull(store.value.session)
    }
    @Test fun enrollmentKeyIsPinnedAndConsumedConsentCannotReplaceARevokedGrant() {
        val handoffs = DeviceLibraryHandoffs(Store())
        handoffs.begin(request, scope); handoffs.peerSaved(request, peer)
        handoffs.offers(listOf(peer), scope, route)
        assertTrue(handoffs.authorize(notice(), scope))
        assertFalse(handoffs.authorize(notice(fingerprint = "12".repeat(32)), scope))
        assertTrue(handoffs.pending(request))
        handoffs.approved(notice(), scope)
        assertFalse(handoffs.pending(request))
        assertTrue(handoffs.authorize(notice(), scope))
        assertFalse("One approval cannot become a fresh session after revocation",
            handoffs.authorize(notice(id = "13".repeat(32)), scope))
    }
    @Test fun removingPeerCancelsSavedConsentBeforeAnyLaterNotice() {
        val handoffs = DeviceLibraryHandoffs(Store())
        handoffs.begin(request, scope); handoffs.peerSaved(request, peer)
        handoffs.offers(listOf(peer), scope, route)
        handoffs.cancelPeer(peer)
        assertFalse(handoffs.pending())
        assertEquals(0, handoffs.offers(listOf(peer), scope, route).length())
        assertFalse(handoffs.authorize(notice(), scope))
    }
    @Test fun oldPendingRequestCannotInventConsentDuringRecovery() {
        val handoffs = DeviceLibraryHandoffs(Store())
        handoffs.peerSaved(request, peer)
        assertFalse(handoffs.pending())
        assertEquals(0, handoffs.offers(listOf(peer), scope, route).length())
        assertFalse(handoffs.authorize(notice(), scope))
    }
    private val noNetwork = object : DeviceLibraryPort {
        override suspend fun pairing(): DeviceLibraryPairing? = null
        override suspend fun seed(): String = error("No network")
        override fun account(): Account? = null
        override fun available() = true
        override suspend fun canBegin() = true
        override suspend fun call(operation: String, fields: JSONObject, owner: Account?): JSONObject = error("No network")
        override suspend fun accept(session: JSONObject, route: JSONObject, expectedOwnerScope: String?) = error("No network")
    }
    @Test fun pendingHandoffSchedulesEvenWithoutALibraryJournal() = runBlocking {
        val handoffs = DeviceLibraryHandoffs(Store())
        handoffs.begin(request, scope); handoffs.peerSaved(request, peer)
        assertTrue(DeviceLibraryLinks(Store(), noNetwork, automaticRecovery = false, handoffs = handoffs).hasPending())
    }
    @Test fun lockedProtectedStateKeepsBackgroundRecoveryPending() = runBlocking {
        val store = Store().apply { unavailable = true }
        assertTrue(DeviceLibraryLinks(store, noNetwork, automaticRecovery = false).hasPending())
        val lockedHandoffs = DeviceLibraryHandoffs(Store().apply { unavailable = true })
        assertTrue(DeviceLibraryLinks(Store(), noNetwork, automaticRecovery = false, handoffs = lockedHandoffs).hasPending())
    }
}
