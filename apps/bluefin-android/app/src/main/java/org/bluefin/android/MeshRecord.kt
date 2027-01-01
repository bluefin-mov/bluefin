package org.bluefin.android

import org.json.JSONObject

/** Use only for owned scratch buffers. JSON strings and provider copies have separate lifetimes. */
internal inline fun <T> ByteArray.useMeshPlaintext(block: (ByteArray) -> T): T =
    try { block(this) } finally { fill(0) }

/** Immutable encoded records prevent an adapter from mutating an observed CAS value. */
internal data class MeshRecord(val revision: Long = 0, val journal: String? = null, val session: String? = null) {
    fun json() = JSONObject().put("version", 1).put("revision", revision)
        .put("journal", journal?.let(::JSONObject) ?: JSONObject.NULL)
        .put("session", session?.let(::JSONObject) ?: JSONObject.NULL)
    companion object {
        const val MAX_BYTES = 256 * 1024
        fun parseAndClear(plaintext: ByteArray): MeshRecord =
            plaintext.useMeshPlaintext { parse(String(it, Charsets.UTF_8)) }

        fun parse(encoded: String): MeshRecord {
            encoded.toByteArray(Charsets.UTF_8).useMeshPlaintext {
                require(it.size <= MAX_BYTES) { "Protected connection state is too large." }
            }
            val value = JSONObject(encoded)
            require(value.keys().asSequence().toSet() == setOf("version", "revision", "journal", "session") && value.get("version") == 1)
            val revision = value.getLong("revision")
            require(revision >= 0 && (value.get("revision") is Int || value.get("revision") is Long))
            fun record(name: String): String? {
                if (value.isNull(name)) return null
                return value.getJSONObject(name).toString()
            }
            return MeshRecord(revision, record("journal"), record("session"))
        }
    }
}

internal interface MeshStore {
    fun load(): MeshRecord
    /** Persist the next revision, including empty tombstones; reject a stale writer. */
    fun compareAndSet(expectedRevision: Long, journal: String?, session: String?): MeshRecord
}
