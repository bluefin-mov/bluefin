package org.bluefin.android

import java.net.URI
import org.json.JSONObject

internal enum class MusicAssistantOperation(val wire: String, val fields: Set<String> = emptySet()) {
    CONNECT("musicAssistantConnect"), PLAYERS("musicAssistantPlayers"),
    LIBRARY("musicAssistantLibrary", setOf("limit", "offset")),
    SEARCH("musicAssistantSearch", setOf("query", "limit")),
    QUEUE("musicAssistantQueue", setOf("playerId")),
    PLAY("musicAssistantPlay", setOf("playerId", "uri", "mode")),
    CONTROL("musicAssistantControl", setOf("queueId", "action")),
    PLAYLISTS("musicAssistantPlaylists", setOf("limit", "offset")),
    PLAYLIST_TRACKS("musicAssistantPlaylistTracks", setOf("playlistId", "limit", "offset"))
}

internal fun musicAssistantHttps(value: String): String? {
    if (value.length !in 1..2048 || value.any(Char::isISOControl)) return null
    val uri=runCatching { URI(value.trim()) }.getOrNull() ?: return null
    if (uri.scheme != "https" || uri.host.isNullOrBlank() || uri.rawUserInfo != null || uri.rawFragment != null || uri.rawQuery != null || uri.port == 0 || uri.port > 65535) return null
    if (uri.rawPath.orEmpty().any { it.code>127 } || uri.rawPath.orEmpty().contains('%') || uri.path.orEmpty().contains('\\') || uri.normalize()!=uri) return null
    return uri.toASCIIString().trimEnd('/')
}

/** Only MA credentials enter this object. Bluefin account authority is a separate captured value. */
internal class MusicAssistantConnection(val ownerScope: String, val server: String, private val token: String, val info: JSONObject) {
    init {
        require(ownerScope.matches(Regex("[0-9a-f]{64}")))
        require(musicAssistantHttps(server)==server)
        require(token.length in 1..4096 && token.matches(Regex("[A-Za-z0-9._~+/=-]+")))
        for(name in listOf("serverId","userId")) require(info.optString(name).length in 1..512)
    }
    fun fields(): JSONObject = JSONObject().put("server",server).put("token",token).put("allowLocalHttp",false)
        .put("expectedServerId",info.getString("serverId")).put("expectedUserId",info.getString("userId"))
    fun saved(): JSONObject = JSONObject().put("version",1).put("owner",ownerScope).put("server",server).put("token",token).put("info",JSONObject(info.toString()))
    companion object {
        fun restore(owner: String, value: JSONObject): MusicAssistantConnection {
            require(value.getInt("version")==1 && value.getString("owner")==owner)
            require(value.keys().asSequence().toSet()==setOf("version","owner","server","token","info"))
            return MusicAssistantConnection(owner,value.getString("server"),value.getString("token"),value.getJSONObject("info"))
        }
        fun initialFields(server: String, token: String): JSONObject {
            require(musicAssistantHttps(server)==server)
            require(token.length in 1..4096 && token.matches(Regex("[A-Za-z0-9._~+/=-]+")))
            return JSONObject().put("server",server).put("token",token).put("allowLocalHttp",false)
        }
    }
}

internal class MusicAssistantCalls(private val owner: Account, private val current: ()->Account?, private val cleaning: ()->Boolean,
    private val exchange: suspend (String,JSONObject)->JSONObject) {
    fun active() = current()==owner && !cleaning()
    suspend fun connect(server: String, token: String): JSONObject {
        check(active()) { "The Bluefin account changed." }
        val result=exchange(MusicAssistantOperation.CONNECT.wire,MusicAssistantConnection.initialFields(server,token))
        check(active()) { "The Bluefin account changed." }
        return result
    }
    suspend fun request(operation: MusicAssistantOperation, connection: MusicAssistantConnection, fields: JSONObject = JSONObject()): JSONObject {
        check(active() && connection.ownerScope==owner.scope) { "The Bluefin account changed." }
        require(fields.keys().asSequence().all { it in operation.fields }) { "Unsupported Music Assistant fields." }
        val request=connection.fields()
        if(operation==MusicAssistantOperation.PLAYLIST_TRACKS && connection.info.optJSONObject("capabilities")?.opt("wholePlaylist")==true)
            request.put("wholePlaylist",true)
        fields.keys().forEach { request.put(it,fields.get(it)) }
        val result=exchange(operation.wire,request)
        check(active()) { "The Bluefin account changed." }
        return result
    }
}

internal fun musicAssistantUiRoute(server: String, target: String): Boolean {
    val base=musicAssistantHttps(server)?.let(::URI) ?: return false
    val next=runCatching { URI(target) }.getOrNull() ?: return false
    return next.scheme=="https" && next.host.equals(base.host,true) &&
        (if(next.port<0)443 else next.port)==(if(base.port<0)443 else base.port) && next.rawUserInfo==null &&
        !next.rawPath.orEmpty().contains('\\')
}

/** The destination playlist accepts only IDs returned by Bluefin's account-owned match operation. */
internal class MusicAssistantTransfer {
    private val ordered=mutableListOf<String>()
    var matched=0; private set
    var ambiguous=0; private set
    var missing=0; private set
    val ids: List<String> get()=ordered.toList()
    fun accept(reply: JSONObject) {
        check(matched+ambiguous+missing<200)
        when(reply.optString("kind")) {
            "matched"->{
                val id=reply.getString("id")
                require(id.matches(Regex("[0-9a-fA-F]{32}|[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}")))
                ordered.add(id);matched++
            }
            "ambiguous"->ambiguous++
            "missing"->missing++
            else->error("The library returned an invalid playlist match.")
        }
    }
}

/** Web profile selection precedes native account initialization in these isolated processes. */
internal fun isolatedBluefinWebProfile(packageName:String,processName:String):String? = when(processName) {
    "$packageName:remote"->"remote"
    "$packageName:music-assistant"->"music-assistant"
    else->null
}
