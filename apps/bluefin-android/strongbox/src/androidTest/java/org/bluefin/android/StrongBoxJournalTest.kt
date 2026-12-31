package org.bluefin.android

import android.content.Context
import android.content.ContextWrapper
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.os.Process
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.security.InvalidKeyException
import java.security.KeyStore
import java.security.MessageDigest
import java.util.Base64
import javax.crypto.AEADBadTagException
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.SecretKeyFactory

private const val LEGACY = "bluefin-mesh-v1"
private const val HARDWARE = "bluefin-mesh-v1-strongbox-v2"
private const val KEYSTORE = "AndroidKeyStore"
private val prepared = MeshRecord(17, """{"prepared":"synthetic-request"}""", """{"sessionId":"synthetic-owner"}""")

// A ContextWrapper isolates files only. The empty target APK owns a separate
// Keystore namespace. Never touch even these two aliases if either already exists.
private fun withDisposableVault(test: JournalFixture.() -> Unit) {
    val app = InstrumentationRegistry.getInstrumentation().targetContext
    assertEquals("org.bluefin.android.strongbox", app.packageName)
    assertEquals(app.applicationInfo.uid, Process.myUid())
    assertEquals("An owned disposable physical device is required", "true",
        InstrumentationRegistry.getArguments().getString("bluefinDisposableDevice"))
    assertTrue("Android 12 or later is required to confirm KeyInfo.securityLevel",
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
    assertTrue("StrongBox is required", app.packageManager.hasSystemFeature(PackageManager.FEATURE_STRONGBOX_KEYSTORE))

    val store = KeyStore.getInstance(KEYSTORE).apply { load(null) }
    val aliases = listOf(LEGACY, HARDWARE)
    for (alias in aliases) assertFalse("Refusing to reuse an existing key", store.containsAlias(alias))
    val root = Files.createTempDirectory(app.noBackupFilesDir.toPath(), "journal-").toFile()
    val context = object : ContextWrapper(app) { override fun getNoBackupFilesDir() = root }
    try {
        JournalFixture(context, store).test()
    } finally {
        try {
            for (alias in aliases) {
                if (store.containsAlias(alias)) store.deleteEntry(alias)
                assertFalse(store.containsAlias(alias))
            }
        } finally {
            assertTrue("Could not remove the disposable journal", root.deleteRecursively())
        }
    }
}

private class JournalFixture(val context: Context, val store: KeyStore) {
    val journal = File(context.noBackupFilesDir, "mesh-v1/journal")

    fun generateKey(alias: String, purposes: Int = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                    strongBox: Boolean = false): SecretKey {
        assertFalse(store.containsAlias(alias))
        val spec = KeyGenParameterSpec.Builder(alias, purposes)
            .setIsStrongBoxBacked(strongBox)
            .setKeySize(256)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE).apply { init(spec) }.generateKey()
    }

    fun seedLegacy(): String {
        assertEquals(MeshRecord(), MeshVault(context).load())
        val encoded = MeshVaultCodec.seal(prepared, generateKey(LEGACY))
        journal.writeText(encoded)
        assertLegacyReadable(encoded)
        return encoded
    }

    fun assertLegacyReadable(encoded: String) {
        assertEquals(1, MeshVaultCodec.version(encoded))
        assertEquals(prepared, MeshVaultCodec.open(encoded, store.getKey(LEGACY, null) as SecretKey))
    }

    fun info(key: SecretKey): KeyInfo =
        SecretKeyFactory.getInstance(key.algorithm, KEYSTORE).getKeySpec(key, KeyInfo::class.java) as KeyInfo

    fun hardwareKey(): SecretKey {
        val key = store.getKey(HARDWARE, null) as SecretKey
        assertNull(key.encoded)
        val metadata = info(key)
        assertEquals(KeyProperties.SECURITY_LEVEL_STRONGBOX, metadata.securityLevel)
        assertEquals(KeyProperties.ORIGIN_GENERATED, metadata.origin)
        assertEquals(256, metadata.keySize)
        return key
    }

    fun verifyHardwareRecord(expected: MeshRecord): String {
        val key = hardwareKey()
        val encoded = journal.readText()
        assertEquals(2, MeshVaultCodec.version(encoded))
        assertEquals(expected, MeshVaultCodec.open(encoded, key, version = 2))
        return encoded
    }

    fun interruptRotation(): String {
        val legacy = seedLegacy()
        val failure = IOException("Synthetic directory sync failure")
        val interrupted = MeshVault(context) {
            verifyHardwareRecord(prepared)
            assertLegacyReadable(legacy)
            throw failure
        }
        assertSame(failure, assertThrows(IOException::class.java) { interrupted.load() })
        assertLegacyReadable(legacy)
        return verifyHardwareRecord(prepared)
    }

    fun assertUnavailable(encoded: String, failure: Class<out Exception>) {
        assertThrows(failure) { MeshVault(context).load() }
        assertEquals(encoded, journal.readText())
        assertThrows(failure) { MeshVault(context).compareAndSet(prepared.revision, null, null) }
        assertEquals(encoded, journal.readText())
    }
}

private fun digest(encoded: String) = MessageDigest.getInstance("SHA-256")
    .digest(encoded.toByteArray()).joinToString("") { "%02x".format(it) }

class StrongBoxJournalTest {
    @Test fun authenticatedReadRotatesWithoutChangingRevisionOrSession() {
        val results = Bundle()
        withDisposableVault {
            val old = seedLegacy()
            assertEquals(prepared, MeshVault(context).load())
            val rotated = verifyHardwareRecord(prepared)
            assertNotEquals(old, rotated)
            assertFalse(store.containsAlias(LEGACY))
            assertEquals(prepared, MeshVault(context).load())
            assertEquals(rotated, journal.readText())

            val next = MeshVault(context).compareAndSet(prepared.revision, null, prepared.session)
            assertEquals(MeshRecord(18, null, prepared.session), next)
            val committed = verifyHardwareRecord(next)
            assertThrows(IllegalStateException::class.java) {
                MeshVault(context).compareAndSet(prepared.revision, null, null)
            }
            assertEquals(committed, journal.readText())
            assertEquals(next, MeshVault(context).load())
            assertFalse(store.containsAlias(LEGACY))

            // Export only the authenticated synthetic v2 snapshot, never a key.
            results.putString("bluefinReplacementJournal", Base64.getUrlEncoder().withoutPadding()
                .encodeToString(rotated.toByteArray()))
            results.putString("bluefinJournalSha256", digest(rotated))
        }
        InstrumentationRegistry.getInstrumentation().addResults(results)
    }

    @Test fun wrongSecurityLevelCannotReplaceLegacyCustody() = withDisposableVault {
        val old = seedLegacy()
        val wrong = generateKey(HARDWARE)
        assertNotEquals(KeyProperties.SECURITY_LEVEL_STRONGBOX, info(wrong).securityLevel)
        val probe = MeshVaultCodec.seal(prepared, wrong, version = 2)
        assertUnavailable(old, IllegalStateException::class.java)
        assertLegacyReadable(old)
        assertEquals(prepared, MeshVaultCodec.open(probe, store.getKey(HARDWARE, null) as SecretKey, version = 2))

        store.deleteEntry(HARDWARE)
        assertEquals(prepared, MeshVault(context).load())
        verifyHardwareRecord(prepared)
        assertFalse(store.containsAlias(LEGACY))
    }

    @Test fun keystoreRefusalDuringEncryptionLeavesLegacyRecoverable() = withDisposableVault {
        val old = seedLegacy()
        // This key passes the vault's hardware and size checks. Keystore itself must
        // refuse encryption because the generated key is authorized only to decrypt.
        generateKey(HARDWARE, KeyProperties.PURPOSE_DECRYPT, strongBox = true)
        assertEquals(KeyProperties.PURPOSE_DECRYPT, info(hardwareKey()).purposes)
        assertUnavailable(old, InvalidKeyException::class.java)
        assertLegacyReadable(old)
        assertEquals(KeyProperties.PURPOSE_DECRYPT, info(hardwareKey()).purposes)
    }

    @Test fun interruptedSyncResumesWithoutRewritingThePublishedEnvelope() = withDisposableVault {
        val published = interruptRotation()
        assertEquals(prepared, MeshVault(context).load())
        assertEquals(published, verifyHardwareRecord(prepared))
        assertFalse(store.containsAlias(LEGACY))
    }

    @Test fun lostHardwareKeyCannotFallBackToRetainedLegacyKey() = withDisposableVault {
        val published = interruptRotation()
        store.deleteEntry(HARDWARE)
        assertUnavailable(published, IllegalStateException::class.java)
        assertFalse(store.containsAlias(HARDWARE))
        assertTrue(store.containsAlias(LEGACY))
    }
}

class StrongBoxReplacementTest {
    @Test fun anotherInstallationCannotAdoptTheRetainedJournal() = withDisposableVault {
        val args = InstrumentationRegistry.getArguments()
        val snapshot = requireNotNull(args.getString("bluefinReplacementJournal")) {
            "Supply the synthetic snapshot from StrongBoxJournalTest on the first device"
        }
        require(snapshot.length in 1..1024)
        val retained = String(Base64.getUrlDecoder().decode(snapshot), Charsets.UTF_8)
        assertEquals(args.getString("bluefinJournalSha256"), digest(retained))
        assertEquals(2, MeshVaultCodec.version(retained))
        val envelope = JSONObject(retained)
        assertEquals(12, Base64.getDecoder().decode(envelope.getString("iv")).size)
        assertEquals(prepared.json().toString().toByteArray().size + 16,
            Base64.getDecoder().decode(envelope.getString("body")).size)

        // A restored file alone may neither provision a new key nor authorize a write.
        assertEquals(MeshRecord(), MeshVault(context).load())
        journal.writeText(retained)
        assertUnavailable(retained, IllegalStateException::class.java)
        assertFalse(store.containsAlias(HARDWARE))
        assertFalse(store.containsAlias(LEGACY))

        // Provision a fresh installation separately, under the same alias and domain.
        // Keep both files so a failed restore cannot destroy the new authority.
        val freshRoot = Files.createDirectory(context.noBackupFilesDir.toPath().resolve("fresh")).toFile()
        val fresh = object : ContextWrapper(context) { override fun getNoBackupFilesDir() = freshRoot }
        val replacement = MeshVault(fresh).compareAndSet(0, """{"prepared":"new-device"}""", null)
        val replacementFixture = JournalFixture(fresh, store)
        val local = replacementFixture.verifyHardwareRecord(replacement)
        assertUnavailable(retained, AEADBadTagException::class.java)
        assertFalse(store.containsAlias(LEGACY))
        assertEquals(replacement, MeshVault(fresh).load())
        assertEquals(local, replacementFixture.verifyHardwareRecord(replacement))
        InstrumentationRegistry.getInstrumentation().addResults(Bundle().apply {
            putString("bluefinJournalSha256", digest(retained))
        })
    }
}
