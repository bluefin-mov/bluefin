package org.bluefin.android

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import javax.crypto.KeyGenerator

class MeshVaultRotationTest {
    private val domain = "bluefin-device-links-v1"
    private val record = MeshRecord(17, JSONObject().put("prepared", "synthetic").toString(), null)
    private fun key() = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey()

    @Test fun replacingCustodyPreservesExactJournalAndRevision() {
        val old = key()
        val fresh = key()
        val encoded = MeshVaultCodec.seal(record, old, domain)
        assertEquals(1, MeshVaultCodec.version(encoded))
        val opened = MeshVaultCodec.open(encoded, old, domain)
        val events = mutableListOf<String>()
        MeshVaultCodec.upgrade(opened, 1, domain, { fresh }, { bytes ->
            assertEquals(2, MeshVaultCodec.version(bytes))
            assertTrue(runCatching { MeshVaultCodec.open(bytes, old, domain, 2) }.isFailure)
            assertTrue(runCatching { MeshVaultCodec.open(bytes, fresh, "bluefin-mesh-v1", 2) }.isFailure)
            val changed = JSONObject(bytes).put("version", 1).toString()
            assertTrue(runCatching { MeshVaultCodec.open(changed, fresh, domain) }.isFailure)
            events.add("verified")
            MeshVaultCodec.open(bytes, fresh, domain, 2)
        }, { events.add("synced") }, { events.add("retired") })
        assertEquals(listOf("verified", "synced", "retired"), events)
    }

    @Test fun failuresNeverRetireExistingAuthority() {
        for (stage in listOf("generate", "write", "verify", "sync")) {
            var retired = false
            val failure = runCatching {
                MeshVaultCodec.upgrade(record, 1, domain,
                    { check(stage != "generate"); key() },
                    { check(stage != "write"); if (stage == "verify") MeshRecord(18) else record },
                    { check(stage != "sync") }, { retired = true })
            }
            assertTrue(stage, failure.isFailure)
            assertFalse(stage, retired)
        }
    }

    @Test fun restartAfterPublishedRotationDoesNotReencryptOrSkipDirectorySync() {
        var synced = false
        var retired = false
        MeshVaultCodec.upgrade(record, 2, domain, { error("unexpected generation") },
            { error("unexpected write") }, { synced = true }, { check(synced); retired = true })
        assertTrue(retired)
        for (bad in listOf("0", "3", "2.1", "false", "\"2\"")) {
            assertTrue(runCatching { MeshVaultCodec.version("{\"version\":$bad}") }.isFailure)
        }
    }
}
