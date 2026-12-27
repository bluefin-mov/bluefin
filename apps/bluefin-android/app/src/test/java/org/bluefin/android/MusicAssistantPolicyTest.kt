package org.bluefin.android

import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import javax.crypto.spec.SecretKeySpec

class MusicAssistantPolicyTest {
    private val owner=Account("https://bluefin.test","person-a","bluefin-session-secret","device")
    private fun connection(account:Account=owner)=MusicAssistantConnection(account.scope,"https://music.test","ma-secret-token",JSONObject().put("serverId","ma-server").put("userId","ma-user"))
    @Test fun providerAndRemoteWebViewsHaveSeparateProfilesBeforeNativeAccountStartup() {
        assertEquals("music-assistant",isolatedBluefinWebProfile("org.bluefin.android.playerqa","org.bluefin.android.playerqa:musicassistant"))
        assertEquals("remote",isolatedBluefinWebProfile("org.bluefin.android","org.bluefin.android:remote"))
        assertNull(isolatedBluefinWebProfile("org.bluefin.android","org.bluefin.android"))
        assertNull(isolatedBluefinWebProfile("org.bluefin.android","org.bluefin.android:music-assistant"))
        assertNull(isolatedBluefinWebProfile("org.bluefin.android","other.app:musicassistant"))
        assertNull(isolatedBluefinWebProfile("org.bluefin.android","org.bluefin.android:musicassistant-extra"))
    }
    @Test fun serverAndManagementRoutesAreHttpsAndOriginBounded() {
        assertEquals("https://music.test",musicAssistantHttps("https://music.test/"))
        for(url in listOf("http://music.test","https://user:pass@music.test","https://music.test/?token=secret","file:///music.json","https://music.test/a/../b","https://music.test/%2fother","https://music.test/🎵"))assertNull(url,musicAssistantHttps(url))
        assertTrue(musicAssistantUiRoute("https://music.test","https://music.test:443/settings#providers"))
        for(url in listOf("https://music.test.evil/settings","http://music.test","https://music.test:8443/settings","https://music.test@evil.test/settings","file:///local"))assertFalse(url,musicAssistantUiRoute("https://music.test",url))
    }
    @Test fun requestsNeverMergeBluefinCredentialsOrCallerDefinedAuthority()= runBlocking {
        var count=0
        val calls=MusicAssistantCalls(owner,{owner},{false}) { op,fields->
            count++;assertEquals("musicAssistantQueue",op)
            assertEquals("ma-secret-token",fields.getString("token"));assertFalse(fields.toString().contains(owner.token))
            assertFalse(fields.getBoolean("allowLocalHttp"));assertEquals("ma-server",fields.getString("expectedServerId"))
            JSONObject().put("items",org.json.JSONArray())
        }
        calls.request(MusicAssistantOperation.QUEUE,connection(),JSONObject().put("playerId","speaker"))
        assertEquals(1,count)
        try{calls.request(MusicAssistantOperation.QUEUE,connection(),JSONObject().put("token","other"));fail()}catch(_:IllegalArgumentException){}
        assertEquals(1,count)
    }
    @Test fun wholePlaylistIsAdvertisedByNativeHandshakeAndNotCallerControlled()= runBlocking {
        val modes=mutableListOf<Boolean>()
        val calls=MusicAssistantCalls(owner,{owner},{false}){op,fields->
            assertEquals("musicAssistantPlaylistTracks",op);modes+=fields.optBoolean("wholePlaylist");JSONObject()
        }
        val fields=JSONObject().put("playlistId","1").put("limit",25).put("offset",0)
        val advertised=connection();advertised.info.put("capabilities",JSONObject().put("wholePlaylist",true))
        calls.request(MusicAssistantOperation.PLAYLIST_TRACKS,advertised,fields)
        calls.request(MusicAssistantOperation.PLAYLIST_TRACKS,connection(),fields)
        assertEquals(listOf(true,false),modes)
        try{calls.request(MusicAssistantOperation.PLAYLIST_TRACKS,connection(),JSONObject(fields.toString()).put("wholePlaylist",true));fail()}catch(_:IllegalArgumentException){}
        assertEquals(2,modes.size)
    }
    @Test fun accountChangesFenceLateResultsWithoutRetryingMutations()= runBlocking {
        var current:Account?=owner;var attempts=0
        val calls=MusicAssistantCalls(owner,{current},{false}){_,_->attempts++;current=owner.copy(userId="person-b");JSONObject()}
        try{calls.request(MusicAssistantOperation.PLAY,connection(),JSONObject().put("playerId","speaker").put("uri","library://track/one").put("mode","play"));fail()}catch(_:IllegalStateException){}
        assertEquals(1,attempts)
        try{calls.request(MusicAssistantOperation.PLAYERS,connection());fail()}catch(_:IllegalStateException){}
        assertEquals(1,attempts)
    }
    @Test fun credentialsAreBoundedAndProtectedEnvelopeAuthenticatesItsAccount() {
        val key=SecretKeySpec(ByteArray(32){it.toByte()},"AES")
        val sealed=MusicAssistantVaultCodec.seal(connection(),key)
        assertFalse(sealed.contains("ma-secret-token"));assertFalse(sealed.contains(owner.token))
        assertEquals("https://music.test",MusicAssistantVaultCodec.open(owner.scope,sealed,key).server)
        try{MusicAssistantVaultCodec.open(owner.copy(userId="other").scope,sealed,key);fail()}catch(_:Exception){}
        try{MusicAssistantConnection.initialFields("https://music.test","x".repeat(4097));fail()}catch(_:IllegalArgumentException){}
        val tampered=JSONObject(sealed);val bytes=java.util.Base64.getDecoder().decode(tampered.getString("body"));bytes[0]=(bytes[0].toInt() xor 1).toByte()
        tampered.put("body",java.util.Base64.getEncoder().encodeToString(bytes))
        try{MusicAssistantVaultCodec.open(owner.scope,tampered.toString(),key);fail()}catch(_:Exception){}
    }
    @Test fun transferPreservesOrderedRepeatsAndNeverAcceptsForeignLocationsAsLibraryIds() {
        val preview=MusicAssistantTransfer();val id="00000000-0000-0000-0000-000000000001"
        repeat(2){preview.accept(JSONObject().put("kind","matched").put("id",id))}
        preview.accept(JSONObject().put("kind","ambiguous"));preview.accept(JSONObject().put("kind","missing"))
        assertEquals(listOf(id,id),preview.ids);assertEquals(2,preview.matched);assertEquals(1,preview.ambiguous);assertEquals(1,preview.missing)
        try{preview.accept(JSONObject().put("kind","matched").put("id","https://other.test/file"));fail()}catch(_:IllegalArgumentException){}
        repeat(196){preview.accept(JSONObject().put("kind","missing"))}
        try{preview.accept(JSONObject().put("kind","missing"));fail()}catch(_:IllegalStateException){}
    }
}
