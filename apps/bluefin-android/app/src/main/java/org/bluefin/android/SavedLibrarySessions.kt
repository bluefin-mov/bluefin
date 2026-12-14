package org.bluefin.android

import org.json.JSONArray
import org.json.JSONObject

internal data class SavedLibraryChoice(val account: Account, val label: String)
internal fun pairedLibraryAccount(session: JSONObject) = Account(session.getString("apiOrigin"), session.getString("userId"),
    "", session.getString("deviceId"), session.getString("sessionId")).validate()

/** Separate protected custody. Only verified entries appear as selectable libraries. */
internal class SavedLibrarySessions(private val store: MeshStore) {
    private val lock = Any()
    private fun load(): Pair<MeshRecord, JSONObject> {
        val record = store.load(); check(record.session == null)
        val journal = record.journal?.let(::JSONObject) ?: JSONObject().put("version", 1).put("libraries", JSONArray())
        check(journal.getInt("version") == 1 && journal.getJSONArray("libraries").length() <= 32)
        val values = items(journal)
        check(values.map { pairedLibraryAccount(it.getJSONObject("session")).scope }.distinct().size == values.size)
        return record to journal
    }
    private fun items(journal: JSONObject) = journal.getJSONArray("libraries").let { a -> (0 until a.length()).map(a::getJSONObject) }
    private fun save(record: MeshRecord, journal: JSONObject) { store.compareAndSet(record.revision, journal.toString(), null) }
    fun choices(): List<SavedLibraryChoice> = synchronized(lock) {
        items(load().second).filter { it.getBoolean("verified") }.map {
            SavedLibraryChoice(pairedLibraryAccount(it.getJSONObject("session")), it.getString("label"))
        }
    }
    fun session(owner: Account, prepared: Boolean = false): JSONObject? = synchronized(lock) {
        items(load().second).firstOrNull { (prepared || it.getBoolean("verified")) && pairedLibraryAccount(it.getJSONObject("session")) == owner }
            ?.getJSONObject("session")?.let { JSONObject(it.toString()) }
    }
    /** Native validation runs before this method. Network verification follows before verified(). */
    fun retain(session: JSONObject, label: String, verified: Boolean = false) = synchronized(lock) {
        val owner = pairedLibraryAccount(session)
        val (record, journal) = load()
        val previous = items(journal).firstOrNull { pairedLibraryAccount(it.getJSONObject("session")) == owner }
        if (previous != null) {
            val original = previous.getJSONObject("session")
            for (field in listOf("sessionId", "deviceSeed", "deviceId", "userId", "apiOrigin", "serverAddress")) {
                check(original.get(field).toString() == session.get(field).toString()) { "The saved library credential changed." }
            }
            if (verified && !previous.getBoolean("verified")) { previous.put("verified", true); save(record, journal) }
            return@synchronized
        }
        check(journal.getJSONArray("libraries").length() < 32) { "Remove a saved library before adding another." }
        journal.getJSONArray("libraries").put(JSONObject().put("session", JSONObject(session.toString()))
            .put("label", label.filterNot(Char::isISOControl).take(80).ifBlank { "Connected library" }).put("verified", verified))
        save(record, journal)
    }
    fun verified(owner: Account) = synchronized(lock) {
        val (record, journal) = load()
        val value = checkNotNull(items(journal).firstOrNull { pairedLibraryAccount(it.getJSONObject("session")) == owner })
        if (!value.getBoolean("verified")) { value.put("verified", true); save(record, journal) }
    }
    fun remove(owner: Account) = synchronized(lock) {
        val (record, journal) = load()
        journal.put("libraries", JSONArray(items(journal).filter { pairedLibraryAccount(it.getJSONObject("session")) != owner }))
        save(record, journal)
    }
}
