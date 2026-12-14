package org.bluefin.android

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class SavedLibrarySessionsTest {
    private class Store : MeshStore {
        var value = MeshRecord()
        override fun load() = value
        override fun compareAndSet(expectedRevision: Long, journal: String?, session: String?): MeshRecord {
            check(expectedRevision == value.revision)
            return MeshRecord(expectedRevision + 1, journal, session).also { value = it }
        }
    }
    private fun session(id: String) = JSONObject().put("sessionId", id.repeat(64)).put("apiOrigin", "https://library.example")
        .put("userId", "user-" + id).put("deviceId", "device").put("deviceSeed", "f".repeat(64))
        .put("serverAddress", JSONObject().put("service", "bluefin/connect/1"))
    @Test fun preparedSessionSurvivesRestartWithoutBecomingSelectable() {
        val store = Store(); val source = session("a"); val owner = pairedLibraryAccount(source)
        SavedLibrarySessions(store).retain(source, "Library A")
        val restarted = SavedLibrarySessions(store)
        assertTrue(restarted.choices().isEmpty()); assertNull(restarted.session(owner))
        assertNotNull(restarted.session(owner, prepared = true))
        restarted.verified(owner)
        assertEquals(listOf(SavedLibraryChoice(owner, "Library A")), SavedLibrarySessions(store).choices())
    }
    @Test fun exactReplayCannotReplaceTheSavedEnrollmentKey() {
        val sessions = SavedLibrarySessions(Store()); val original = session("a")
        sessions.retain(original, "A"); sessions.verified(pairedLibraryAccount(original))
        assertTrue(runCatching { sessions.retain(JSONObject(original.toString()).put("deviceSeed", "b".repeat(64)), "Changed") }.isFailure)
        assertEquals("f".repeat(64), sessions.session(pairedLibraryAccount(original))!!.getString("deviceSeed"))
    }
    @Test fun removingOneLibraryPreservesTheOtherAccountCredential() {
        val sessions = SavedLibrarySessions(Store()); val a = session("a"); val b = session("b")
        sessions.retain(a, "A", verified = true); sessions.retain(b, "B", verified = true)
        sessions.remove(pairedLibraryAccount(a))
        assertEquals(listOf(pairedLibraryAccount(b)), sessions.choices().map { it.account })
        assertNull(sessions.session(pairedLibraryAccount(a)))
    }
    @Test fun selectedSecondaryRestoresItsOwnCredentialWithoutReplacingThePrimaryRecord() {
        val a = session("a"); val b = session("b"); val primary = Store().apply { value = MeshRecord(1, null, a.toString()) }
        val sessions = SavedLibrarySessions(Store())
        sessions.retain(a, "A", verified = true); sessions.retain(b, "B", verified = true)
        val selected = pairedLibraryAccount(b)
        val coordinator = MeshCoordinator(primary, { operation, fields ->
            check(operation == "meshNativeSession")
            assertEquals(b.getString("sessionId"), fields.getJSONObject("session").getString("sessionId"))
            JSONObject().put("mesh", JSONObject().put("sessionId", b.getString("sessionId"))).put("requestId", "c".repeat(64))
        }, {}, { selected }, savedSessions = sessions)
        coordinator.restoreForOwner(selected)
        val input = JSONObject(); coordinator.decorate(selected, input)
        assertEquals(b.getString("sessionId"), input.getJSONObject("mesh").getString("sessionId"))
        assertEquals(a.getString("sessionId"), JSONObject(primary.value.session!!).getString("sessionId"))
        assertTrue(coordinator.authenticationReady(selected)); assertFalse(coordinator.orphaned)
    }
    private class Accounts(var value: CleanupState) : CleanupStore {
        override fun load() = value
        override fun begin() {}
        override fun write(state: CleanupState) { value = state }
        override fun end() {}
    }
    @Test fun librarySelectionVerifiesBeforeDurableOwnerChangeAndKeepsOwnerOnFailure() {
        val a = pairedLibraryAccount(session("a")); val b = pairedLibraryAccount(session("b"))
        val store = Accounts(CleanupState(a)); val cleanup = CleanupCoordinator(store) { _, _, _ -> error("No implicit logout") }
        assertTrue(runCatching { cleanup.selectMesh(a, b) { error("Not authorized") } }.isFailure)
        assertEquals(a, store.value.owner); assertEquals(a, cleanup.account)
        cleanup.selectMesh(a, b) { assertEquals(a, store.value.owner) }
        assertEquals(b, store.value.owner); assertEquals(b, cleanup.account)
    }
    @Test fun librarySelectionCannotReassignOutstandingPlaybackOrCleanup() {
        val a = pairedLibraryAccount(session("a")); val b = pairedLibraryAccount(session("b"))
        val debt = CleanupResource("proxy", "play", "Transcode", null)
        for (state in listOf(CleanupState(a, resources = listOf(debt)), CleanupState(a, pending = true), CleanupState(a, uncertainPlayback = true))) {
            val cleanup = CleanupCoordinator(Accounts(state)) { _, _, _ -> error("No network") }
            var checked = false
            assertTrue(runCatching { cleanup.selectMesh(a, b) { checked = true } }.isFailure)
            assertFalse(checked)
        }
    }
}
