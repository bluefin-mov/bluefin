package org.bluefin.android

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Test
import java.security.InvalidKeyException

class MeshInstallationCustodyTest {
    private fun identity(read: () -> MeshRecord) = MeshInstallationIdentity(object : MeshStore {
        override fun load() = read()
        override fun compareAndSet(expectedRevision: Long, journal: String?, session: String?): MeshRecord =
            throw AssertionError("Unexpected installation write")
    }) { throw AssertionError("Unexpected identity creation") }

    @Test fun deniedOrUnavailableKeyDoesNotTriggerProvisioning() {
        for (failure in listOf(SecurityException("Denied"), InvalidKeyException("Unavailable"))) {
            val installation = identity { throw failure }
            assertSame(failure, assertThrows(failure.javaClass) { installation.seed() })
        }
    }

    @Test fun emptyCommittedInstallationCannotBeReplacedAsFirstUse() {
        val installation = identity { MeshRecord(revision = 1) }
        assertThrows(IllegalStateException::class.java) { installation.seed() }
    }

    @Test fun anUncommittedRecordCannotSupplyASeed() {
        val record = """{"version":1,"deviceSeed":"${"1".repeat(64)}"}"""
        assertThrows(IllegalStateException::class.java) { identity { MeshRecord(0, record) }.seed() }
    }

    @Test fun provisioningRequiresAcknowledgementOfTheExactNextRevision() {
        for (revision in listOf(0L, 2L)) {
            val installation = MeshInstallationIdentity(object : MeshStore {
                override fun load() = MeshRecord()
                override fun compareAndSet(expectedRevision: Long, journal: String?, session: String?) =
                    MeshRecord(revision, journal, session)
            }) { JSONObject().put("deviceSeed", "1".repeat(64)) }
            assertThrows(IllegalStateException::class.java) { installation.seed() }
        }
    }

    @Test fun retryAfterLostAcknowledgementReopensTheSavedKeyWithoutAnotherWrite() {
        var record = MeshRecord()
        var generated = 0
        val installation = MeshInstallationIdentity(object : MeshStore {
            override fun load() = record
            override fun compareAndSet(expectedRevision: Long, journal: String?, session: String?): MeshRecord {
                record = MeshRecord(1, journal, session)
                throw java.io.IOException("Synthetic interruption after publication")
            }
        }) { generated++; JSONObject().put("deviceSeed", "1".repeat(64)) }
        assertThrows(java.io.IOException::class.java) { installation.seed() }
        assertEquals("1".repeat(64), installation.seed())
        assertEquals(1, generated)
    }
}
