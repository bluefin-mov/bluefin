package org.bluefin.android

import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import java.io.File
import java.nio.file.Files
import java.security.KeyStore
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import org.json.JSONObject

/** Device-only, account-bound storage. It is never included in Bluefin account exports or WebViews. */
internal class MusicAssistantVault(context: Context, private val owner: String) {
    private val directory=File(context.noBackupFilesDir.canonicalFile,"music-assistant-v1").apply {
        require(owner.matches(Regex("[0-9a-f]{64}")))
        check(mkdirs() || isDirectory)
        check(!Files.isSymbolicLink(toPath()))
    }
    private val file=File(directory,owner)
    private val atomic=AtomicFile(file)
    private fun key(create: Boolean): SecretKey {
        val store=KeyStore.getInstance("AndroidKeyStore").apply{load(null)}
        (store.getKey("bluefin-music-assistant-v1",null) as? SecretKey)?.let{return it}
        check(create) { "Protected Music Assistant key is unavailable." }
        val spec=KeyGenParameterSpec.Builder("bluefin-music-assistant-v1",KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
        if(Build.VERSION.SDK_INT>=28)spec.setUnlockedDeviceRequired(true)
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES,"AndroidKeyStore").apply{init(spec.build())}.generateKey()
    }
    private fun validatePaths() { for(path in listOf(file,File(directory,owner+".bak"),File(directory,owner+".new")))check(!Files.isSymbolicLink(path.toPath())) }
    fun load(): MusicAssistantConnection? = synchronized(lock) {
        validatePaths()
        if(!file.exists()&&!File(directory,owner+".bak").exists())return@synchronized null
        val bytes=atomic.openRead().use { stream->
            val out=java.io.ByteArrayOutputStream();val buffer=ByteArray(4096)
            while(true){val n=stream.read(buffer);if(n<0)break;check(n>0&&out.size()+n<=MusicAssistantVaultCodec.maxBytes);out.write(buffer,0,n)}
            out.toByteArray()
        }
        MusicAssistantVaultCodec.open(owner,String(bytes,Charsets.UTF_8),key(false))
    }
    fun save(connection: MusicAssistantConnection) = synchronized(lock) {
        validatePaths();check(connection.ownerScope==owner)
        val encoded=MusicAssistantVaultCodec.seal(connection,key(true)).toByteArray(Charsets.UTF_8)
        val out=atomic.startWrite()
        try{out.write(encoded);out.fd.sync();atomic.finishWrite(out)}catch(error:Exception){atomic.failWrite(out);throw error}
    }
    fun clear() = synchronized(lock) { validatePaths();atomic.delete();check(!file.exists()&&!File(directory,owner+".bak").exists()) }
    companion object{private val lock=Any()}
}

internal object MusicAssistantVaultCodec {
    const val maxBytes=64*1024
    private fun aad(owner:String):ByteArray {
        require(owner.matches(Regex("[0-9a-f]{64}")))
        return "bluefin/music-assistant/v1/$owner".toByteArray(Charsets.UTF_8)
    }
    fun seal(connection:MusicAssistantConnection,key:SecretKey):String {
        val bytes=connection.saved().toString().toByteArray(Charsets.UTF_8);require(bytes.size<=32*1024)
        val cipher=Cipher.getInstance("AES/GCM/NoPadding").apply{init(Cipher.ENCRYPT_MODE,key);updateAAD(aad(connection.ownerScope))}
        return JSONObject().put("version",1).put("iv",Base64.getEncoder().encodeToString(cipher.iv))
            .put("body",Base64.getEncoder().encodeToString(cipher.doFinal(bytes))).toString()
    }
    fun open(owner:String,encoded:String,key:SecretKey):MusicAssistantConnection {
        require(encoded.toByteArray(Charsets.UTF_8).size<=maxBytes)
        val value=JSONObject(encoded)
        require(value.keys().asSequence().toSet()==setOf("version","iv","body")&&value.getInt("version")==1)
        val iv=Base64.getDecoder().decode(value.getString("iv"));require(iv.size==12)
        val body=Base64.getDecoder().decode(value.getString("body"));require(body.size<=32*1024+16)
        val cipher=Cipher.getInstance("AES/GCM/NoPadding").apply{init(Cipher.DECRYPT_MODE,key,GCMParameterSpec(128,iv));updateAAD(aad(owner))}
        return MusicAssistantConnection.restore(owner,JSONObject(String(cipher.doFinal(body),Charsets.UTF_8)))
    }
}
