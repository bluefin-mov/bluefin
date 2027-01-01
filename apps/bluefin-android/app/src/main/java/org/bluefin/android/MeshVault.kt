package org.bluefin.android

import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.RandomAccessFile
import java.nio.file.Files
import java.security.KeyStore
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.SecretKeyFactory
import javax.crypto.spec.GCMParameterSpec

private enum class MeshVaultScope(val directory: String, val alias: String) {
    ACCOUNT("mesh-v1", "bluefin-mesh-v1"),
    DEVICE_LINKS("device-links-v1", "bluefin-device-links-v1"),
    LIBRARY_LINKS("library-links-v1", "bluefin-library-links-v1"),
    SAVED_LIBRARIES("saved-libraries-v1", "bluefin-saved-libraries-v1"),
    LIBRARY_HANDOFFS("library-handoffs-v1", "bluefin-library-handoffs-v1"),
    INSTALLATION("mesh-installation-v1", "bluefin-mesh-installation-v1")
}

/** Device-only encrypted journal. File locking and revisions also fence stale processes. */
internal class MeshVault private constructor(context: Context, private val scope: MeshVaultScope,
    private val syncParent: (File) -> Unit) : MeshStore {
    constructor(context: Context, syncParent: (File) -> Unit = ::syncMeshDirectory) :
        this(context, MeshVaultScope.ACCOUNT, syncParent)
    private val root = File(context.noBackupFilesDir.canonicalFile, scope.directory).apply {
        val created = mkdirs()
        check(created || isDirectory) { "Protected connection directory is unavailable." }
        check(!Files.isSymbolicLink(toPath()))
        if (created) syncMeshDirectory(parentFile!!)
    }
    private val file = File(root, "journal")
    private val atomic = AtomicFile(file)
    private val lock = File(root, "journal.lock")
    private val strongBox = Build.VERSION.SDK_INT >= Build.VERSION_CODES.P &&
        context.packageManager.hasSystemFeature(PackageManager.FEATURE_STRONGBOX_KEYSTORE)

    private fun key(version: Int, create: Boolean): SecretKey {
        val hardware = version == MeshVaultCodec.STRONG_BOX
        check(!hardware || strongBox) { "Protected connection hardware is unavailable." }
        val alias = if (hardware) scope.alias + "-strongbox-v2" else scope.alias
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val key = if (store.containsAlias(alias)) {
            checkNotNull(store.getKey(alias, null) as? SecretKey) { "Protected connection key is unavailable." }
        } else {
            check(create && (hardware || !strongBox)) { "Protected connection key is unavailable." }
            val spec = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setKeySize(256)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P && hardware) spec.setIsStrongBoxBacked(true)
            KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply {
                init(spec.build())
            }.generateKey()
        }
        if (hardware && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val factory = SecretKeyFactory.getInstance(key.algorithm, "AndroidKeyStore")
            val info = factory.getKeySpec(key, KeyInfo::class.java) as KeyInfo
            check(info.securityLevel == KeyProperties.SECURITY_LEVEL_STRONGBOX && info.keySize == 256) {
                "Protected connection hardware could not be confirmed."
            }
        }
        return key
    }

    private fun <T> locked(body: () -> T): T = synchronized(processLock) {
        for (path in listOf(file, File(root, "journal.bak"), File(root, "journal.new"), lock)) {
            check(!Files.isSymbolicLink(path.toPath())) { "Invalid protected connection path." }
        }
        RandomAccessFile(lock, "rw").use { handle -> handle.channel.lock().use { body() } }
    }

    override fun load(): MeshRecord = locked { read() }

    private fun envelope(): String? {
        if (!file.exists() && !File(root, "journal.bak").exists()) return null
        val bytes = atomic.openRead().use { input ->
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(8192)
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                check(out.size() + count <= MeshVaultCodec.MAX_ENVELOPE_BYTES) { "Protected connection envelope is too large." }
                out.write(buffer, 0, count)
            }
            out.toByteArray()
        }
        return String(bytes, Charsets.UTF_8)
    }

    private fun read(): MeshRecord {
        val encoded = envelope() ?: return MeshRecord()
        val version = MeshVaultCodec.version(encoded)
        val record = MeshVaultCodec.open(encoded, key(version, false), scope.alias, version)
        if (strongBox) {
            val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
            if (store.containsAlias(scope.alias)) {
                // A process killed between the rename and deletion resumes here.
                // Never retire the previous alias on a failed read, write or sync.
                MeshVaultCodec.upgrade(record, version, scope.alias,
                    hardware = { key(MeshVaultCodec.STRONG_BOX, version == 1) },
                    publish = ::publish,
                    sync = { syncParent(root) },
                    retire = { store.deleteEntry(scope.alias) })
            }
        }
        return record
    }

    override fun compareAndSet(expectedRevision: Long, journal: String?, session: String?): MeshRecord = locked {
        val current = read()
        check(current.revision == expectedRevision) { "The protected connection was changed by another operation." }
        val next = MeshRecord.parse(MeshRecord(Math.addExact(expectedRevision, 1), journal, session).json().toString())
        val version = if (strongBox) MeshVaultCodec.STRONG_BOX else 1
        val key = key(version, !file.exists() && !File(root, "journal.bak").exists())
        val encoded = MeshVaultCodec.seal(next, key, scope.alias, version)
        check(publish(encoded) == next) { "Protected connection commit could not be confirmed." }
        syncParent(root)
        next
    }

    private fun publish(encoded: String): MeshRecord {
        val output = atomic.startWrite()
        var committed = false
        try {
            output.write(encoded.toByteArray(Charsets.UTF_8))
            // AtomicFile implementations can log a failed sync instead of
            // throwing. Require an acknowledged file sync before publishing.
            output.fd.sync()
            atomic.finishWrite(output)
            committed = true
            // AtomicFile may also log a failed rename. An acknowledged CAS must
            // load the exact encrypted revision we just published, not its predecessor.
            val stored = checkNotNull(envelope())
            check(stored == encoded) { "Protected connection commit could not be confirmed." }
            val version = MeshVaultCodec.version(stored)
            return MeshVaultCodec.open(stored, key(version, false), scope.alias, version)
        } catch (failure: Exception) {
            // On older Android releases failWrite deletes the base file before
            // restoring its backup. After finishWrite that backup is gone: keep
            // the committed authority if parent-directory durability is unknown.
            if (!committed) atomic.failWrite(output)
            throw failure
        }
    }

    companion object {
        private val processLock = Any()
        fun deviceLinks(context: Context): MeshStore = MeshVault(context, MeshVaultScope.DEVICE_LINKS, ::syncMeshDirectory)
        fun libraryLinks(context: Context): MeshStore = MeshVault(context, MeshVaultScope.LIBRARY_LINKS, ::syncMeshDirectory)
        fun savedLibraries(context: Context) = MeshVault(context, MeshVaultScope.SAVED_LIBRARIES, ::syncMeshDirectory)
        fun libraryHandoffs(context: Context): MeshStore = MeshVault(context, MeshVaultScope.LIBRARY_HANDOFFS, ::syncMeshDirectory)
        fun installation(context: Context): MeshStore = MeshVault(context, MeshVaultScope.INSTALLATION, ::syncMeshDirectory)
    }
}

private fun syncMeshDirectory(root: File) {
    val fd = android.system.Os.open(root.path, android.system.OsConstants.O_RDONLY, 0)
    try { android.system.Os.fsync(fd) } finally { android.system.Os.close(fd) }
}

/** The Android Keystore supplies the key; this codec is also exercised by host tests. */
internal object MeshVaultCodec {
    const val MAX_ENVELOPE_BYTES = ((MeshRecord.MAX_BYTES + 16 + 2) / 3) * 4 + 256
    private const val defaultDomain = "bluefin-mesh-v1"
    const val STRONG_BOX = 2
    fun version(encoded: String): Int {
        require(encoded.toByteArray(Charsets.UTF_8).size <= MAX_ENVELOPE_BYTES)
        val version = JSONObject(encoded).get("version")
        require(version == 1 || version == STRONG_BOX)
        return version as Int
    }

    // Called under the same journal lock as CAS, only after authenticating the
    // original envelope. Changing custody must never change the logical revision.
    fun upgrade(record: MeshRecord, version: Int, domain: String, hardware: () -> SecretKey,
                publish: (String) -> MeshRecord, sync: () -> Unit, retire: () -> Unit) {
        require(version == 1 || version == STRONG_BOX)
        if (version == 1) {
            val sealed = seal(record, hardware(), domain, STRONG_BOX)
            check(publish(sealed) == record) { "Protected connection rotation could not be confirmed." }
        }
        sync()
        retire()
    }

    private fun aad(domain: String, version: Int): ByteArray {
        require(domain in setOf(defaultDomain, "bluefin-device-links-v1", "bluefin-mesh-installation-v1", "bluefin-library-links-v1", "bluefin-library-handoffs-v1", "bluefin-saved-libraries-v1"))
        require(version == 1 || version == STRONG_BOX)
        return (if (version == 1) domain else "$domain-strongbox-v2").toByteArray(Charsets.UTF_8)
    }
    fun seal(record: MeshRecord, key: SecretKey, domain: String = defaultDomain, version: Int = 1): String {
        val plain = record.json().toString()
        MeshRecord.parse(plain)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key); updateAAD(aad(domain, version)) }
        val body = plain.toByteArray(Charsets.UTF_8).useMeshPlaintext { cipher.doFinal(it) }
        return JSONObject().put("version", version).put("iv", Base64.getEncoder().encodeToString(cipher.iv))
            .put("body", Base64.getEncoder().encodeToString(body)).toString()
    }
    fun open(encoded: String, key: SecretKey, domain: String = defaultDomain, version: Int = 1): MeshRecord {
        require(encoded.toByteArray(Charsets.UTF_8).size <= MAX_ENVELOPE_BYTES)
        val value = JSONObject(encoded)
        require(value.keys().asSequence().toSet() == setOf("version", "iv", "body") && value.get("version") == version)
        val iv = Base64.getDecoder().decode(value.getString("iv")); require(iv.size == 12)
        val body = Base64.getDecoder().decode(value.getString("body")); require(body.size <= MeshRecord.MAX_BYTES + 16)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply {
            init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, iv)); updateAAD(aad(domain, version))
        }
        return MeshRecord.parseAndClear(cipher.doFinal(body))
    }
}
