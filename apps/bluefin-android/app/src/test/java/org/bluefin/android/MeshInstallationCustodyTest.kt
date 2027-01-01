package org.bluefin.android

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
}
