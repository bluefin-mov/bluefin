package org.bluefin.android

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.*
import org.json.JSONArray
import org.json.JSONObject

private enum class AssistantPage { LIBRARY, SEARCH, PLAYLISTS, PLAYLIST_TRACKS }

/** No server token, provider URI or arbitrary command is exposed to the packaged web page. */
@Composable internal fun NativeMusicAssistantScreen(core: CoreClient, done: ()->Unit) {
    val owner=core.account
    if(owner==null || core.cleanupPending) { Column(Modifier.padding(24.dp)) { Text("Sign in to your Bluefin account first.");TextButton(onClick=done){Text("Done")} };return }
    key(owner) { MusicAssistantBody(core,owner,done) }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable private fun MusicAssistantBody(core: CoreClient, owner: Account, done: ()->Unit) {
    val context=LocalContext.current
    val scope=rememberCoroutineScope()
    val vault=remember(owner) { MusicAssistantVault(context,owner.scope) }
    val calls=remember(owner) { MusicAssistantCalls(owner,{core.account},{core.cleanupPending}) { operation,fields->
        withContext(Dispatchers.IO) {
            check(NativeCore.available) { "The native connection core is unavailable." }
            val input=JSONObject(fields.toString()).put("operation",operation).put("clientPlatform","android")
            check(input.toString().toByteArray(Charsets.UTF_8).size<=65536)
            decodeNativeReply(operation,JSONObject(NativeCore.invoke(input.toString())))
        }
    } }
    var server by remember { mutableStateOf("") }
    var token by remember { mutableStateOf("") }
    var connection by remember { mutableStateOf<MusicAssistantConnection?>(null) }
    var players by remember { mutableStateOf(emptyList<JSONObject>()) }
    var selected by remember { mutableStateOf<String?>(null) }
    var queue by remember { mutableStateOf<JSONObject?>(null) }
    var rows by remember { mutableStateOf(emptyList<JSONObject>()) }
    var page by remember { mutableStateOf(AssistantPage.LIBRARY) }
    var offset by remember { mutableStateOf(0) }
    var nextOffset by remember { mutableStateOf(0) }
    var previousOffsets by remember { mutableStateOf(emptyList<Int>()) }
    var hasMore by remember { mutableStateOf(false) }
    var playlist by remember { mutableStateOf<JSONObject?>(null) }
    var search by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    var notice by remember { mutableStateOf<String?>(null) }
    var pending by remember { mutableStateOf<Job?>(null) }
    var transfer by remember { mutableStateOf<MusicAssistantTransfer?>(null) }
    var transferName by remember { mutableStateOf("") }
    var truncated by remember { mutableStateOf(false) }
    var restoring by remember { mutableStateOf(true) }
    val busy=pending!=null || restoring
    fun capable(name:String)=connection?.info?.optJSONObject("capabilities")?.optBoolean(name)==true
    fun run(mutation:Boolean=false, action:suspend ()->Unit) {
        if(pending!=null || restoring || !calls.active())return
        val job=scope.launch(start=CoroutineStart.LAZY) {
            error=null;notice=null
            try{action()}
            catch(cancel:CancellationException){throw cancel}
            catch(_:Exception){if(calls.active())error=if(mutation)"The action may have completed. Refresh the affected queue or library before trying again." else "The connection could not complete this step. Check the address, token, account permissions and API compatibility."}
            finally{pending=null}
        }
        pending=job;job.start()
    }
    suspend fun loadPlayers(active:MusicAssistantConnection) {
        val result=calls.request(MusicAssistantOperation.PLAYERS,active)
        val items=result.optJSONArray("Items")?:JSONArray()
        check(items.length()<=200)
        players=(0 until items.length()).map{items.getJSONObject(it)}
        if(players.none{it.optString("id")==selected&&it.optBoolean("available")})selected=null
    }
    suspend fun loadPage(active:MusicAssistantConnection, target:AssistantPage, at:Int=0, selectedPlaylist:JSONObject?=playlist, back:Boolean=false) {
        val op=when(target){AssistantPage.LIBRARY->MusicAssistantOperation.LIBRARY;AssistantPage.SEARCH->MusicAssistantOperation.SEARCH;AssistantPage.PLAYLISTS->MusicAssistantOperation.PLAYLISTS;AssistantPage.PLAYLIST_TRACKS->MusicAssistantOperation.PLAYLIST_TRACKS}
        val fields=JSONObject().put("limit",25)
        if(target==AssistantPage.SEARCH)fields.put("query",search.trim()) else fields.put("offset",at)
        if(target==AssistantPage.PLAYLIST_TRACKS)fields.put("playlistId",checkNotNull(selectedPlaylist).getString("id"))
        val result=calls.request(op,active,fields)
        val items=result.getJSONArray("items");check(items.length()<=25)
        rows=(0 until items.length()).map{items.getJSONObject(it)}
        previousOffsets=if(target!=page || at==0 || selectedPlaylist?.optString("id")!=playlist?.optString("id"))emptyList()
            else if(back)previousOffsets.dropLast(1) else previousOffsets+offset
        page=target;offset=at;nextOffset=result.optInt("nextOffset",at+rows.size)
        hasMore=result.optBoolean("hasMore") && target!=AssistantPage.SEARCH
        check(!hasMore || nextOffset>at&&nextOffset<=100000)
        playlist=selectedPlaylist
    }
    suspend fun refreshQueue(active:MusicAssistantConnection) {
        val player=checkNotNull(selected)
        val result=calls.request(MusicAssistantOperation.QUEUE,active,JSONObject().put("playerId",player))
        check((result.optJSONArray("items")?.length()?:0)<=50)
        queue=result
    }
    LaunchedEffect(owner) {
        try {
            val saved=withContext(Dispatchers.IO){vault.load()}
            if(saved!=null && calls.active()) {
                server=saved.server
                val info=calls.request(MusicAssistantOperation.CONNECT,saved)
                val current=MusicAssistantConnection.restore(owner.scope,saved.saved().put("info",info))
                connection=current
                loadPlayers(current)
                if(info.optJSONObject("capabilities")?.optBoolean("library")==true)loadPage(current,AssistantPage.LIBRARY)
            }
        }catch(cancel:CancellationException){throw cancel}
        catch(_:Exception){error="The saved Music Assistant connection could not be opened. Its protected credentials have been kept."}
        finally{restoring=false}
    }
    LaunchedEffect(owner) { while(isActive) { delay(250);if(!calls.active()){token="";connection=null;rows=emptyList();players=emptyList();queue=null;pending?.cancel();done();break} } }
    DisposableEffect(owner) { onDispose {
        pending?.cancel()
        musicAssistantHostActivity(context)?.finishActivity(MUSIC_ASSISTANT_REQUEST)
    } }
    fun openManagement(address:String) {
        if(android.os.Build.VERSION.SDK_INT<28) { error="Isolated provider management requires Android 9 or newer.";return }
        try {
            val host=checkNotNull(musicAssistantHostActivity(context))
            check(calls.active())
            host.startActivityForResult(android.content.Intent(context,MusicAssistantManagementActivity::class.java)
                .putExtra("server",address).putExtra("profile",owner.scope),MUSIC_ASSISTANT_REQUEST)
        }
        catch(_:RuntimeException){error="The isolated Music Assistant page could not open."}
    }
    LazyColumn(Modifier.fillMaxSize().padding(horizontal=24.dp,vertical=16.dp),verticalArrangement=Arrangement.spacedBy(12.dp)) {
        item { Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceBetween) { Text("Music Assistant",style=MaterialTheme.typography.headlineMedium);TextButton(onClick=done){Text("Done")} } }
        item { Text("Connect your own Music Assistant server. Your token stays in protected native storage for this Bluefin account. Playback uses the players and service permissions already configured there.") }
        if(connection==null) item {
            Column(verticalArrangement=Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(server,{server=it.take(2048)},label={Text("Music Assistant HTTPS address")},singleLine=true,enabled=!busy,modifier=Modifier.fillMaxWidth())
                OutlinedTextField(token,{token=it.take(4096)},label={Text("Music Assistant access token")},singleLine=true,visualTransformation=PasswordVisualTransformation(),keyboardOptions=KeyboardOptions(keyboardType=KeyboardType.Password),enabled=!busy,modifier=Modifier.fillMaxWidth())
                OutlinedButton(enabled=!busy&&android.os.Build.VERSION.SDK_INT>=28&&musicAssistantHttps(server)!=null,onClick={openManagement(checkNotNull(musicAssistantHttps(server)))}) { Text("Open Music Assistant") }
                Text("Sign in to your server here to manage providers or create an access token in your Music Assistant profile.",style=MaterialTheme.typography.bodySmall)
                Button(enabled=!busy&&musicAssistantHttps(server)!=null&&token.isNotBlank(),onClick={run {
                    val address=checkNotNull(musicAssistantHttps(server));val credential=token
                    val info=calls.connect(address,credential)
                    val current=MusicAssistantConnection(owner.scope,checkNotNull(musicAssistantHttps(info.getString("server"))),credential,info)
                    check(calls.active());withContext(Dispatchers.IO){vault.save(current)};check(calls.active())
                    token="";connection=current;server=current.server
                    loadPlayers(current)
                    if(info.optJSONObject("capabilities")?.optBoolean("library")==true)loadPage(current,AssistantPage.LIBRARY)
                }}) {Text("Connect")}
            }
        }
        connection?.let { active->
            item {
                Column(verticalArrangement=Arrangement.spacedBy(8.dp)) {
                    Text(active.info.optString("name","Music Assistant"),style=MaterialTheme.typography.titleLarge)
                    Text(active.info.optString("username")+" · "+active.server)
                    Row(horizontalArrangement=Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(enabled=!busy&&android.os.Build.VERSION.SDK_INT>=28,onClick={openManagement(active.server)}){Text("Manage providers")}
                        TextButton(enabled=!busy,onClick={run { withContext(Dispatchers.IO){vault.clear()};connection=null;token="";rows=emptyList();players=emptyList();queue=null;selected=null }}){Text("Disconnect")}
                    }
                    Text("Choose a player",style=MaterialTheme.typography.titleMedium)
                    TextButton(enabled=!busy,onClick={run{loadPlayers(active)}}){Text("Refresh players")}
                }
            }
            itemsIndexed(players) { _,player->
                OutlinedButton(enabled=!busy&&player.optBoolean("available"),onClick={selected=player.getString("id");queue=null}) {
                    Text((if(selected==player.optString("id"))"✓ " else "")+player.optString("name")+(if(player.optBoolean("grouped"))" · Group" else "")+(if(!player.optBoolean("available"))" · Unavailable" else ""))
                }
            }
            if(selected!=null&&capable("queue")) item {
                Column(verticalArrangement=Arrangement.spacedBy(8.dp)) {
                    TextButton(enabled=!busy,onClick={run{refreshQueue(active)}}){Text("Refresh queue")}
                    FlowRow(horizontalArrangement=Arrangement.spacedBy(6.dp)) {
                        for((label,action,capability) in listOf(Triple("Previous","previous","previous"),Triple("Play","play","resume"),Triple("Pause","pause","pause"),Triple("Next","next","next"),Triple("Stop","stop","stop"))) {
                            TextButton(enabled=!busy&&queue?.optString("id")?.isNotBlank()==true&&capable(capability),onClick={run(true){calls.request(MusicAssistantOperation.CONTROL,active,JSONObject().put("queueId",queue!!.getString("id")).put("action",action));refreshQueue(active)}}){Text(label)}
                        }
                    }
                    queue?.let { q->
                        Text(q.optString("name")+" · "+q.optString("state"))
                        val items=q.optJSONArray("items")?:JSONArray()
                        for(i in 0 until minOf(items.length(),50)){val row=items.getJSONObject(i);Text((if(row.optBoolean("current"))"▶ " else "")+row.optString("title")+" · "+row.optString("artist"))}
                        if(q.optBoolean("truncated"))Text("Showing the first 50 queue entries.")
                    }
                }
            }
            item {
                Column(verticalArrangement=Arrangement.spacedBy(8.dp)) {
                    Row(horizontalArrangement=Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(enabled=!busy&&capable("library"),onClick={run{loadPage(active,AssistantPage.LIBRARY)}}){Text("Library")}
                        OutlinedButton(enabled=!busy&&capable("playlists"),onClick={run{loadPage(active,AssistantPage.PLAYLISTS)}}){Text("Playlists")}
                    }
                    if(capable("search")) {
                        OutlinedTextField(search,{search=it.take(200)},label={Text("Search your Music Assistant library")},singleLine=true,enabled=!busy,modifier=Modifier.fillMaxWidth())
                        Button(enabled=!busy&&search.isNotBlank(),onClick={run{loadPage(active,AssistantPage.SEARCH)}}){Text("Search")}
                    }
                    if(page==AssistantPage.PLAYLIST_TRACKS&&playlist!=null) {
                        Text(playlist!!.optString("title"),style=MaterialTheme.typography.titleLarge)
                        OutlinedButton(enabled=!busy,onClick={run {
                            val target=checkNotNull(playlist);val preview=MusicAssistantTransfer();var at=0;var more=true;var read=0
                            while(more&&read<200) {
                                val reply=calls.request(MusicAssistantOperation.PLAYLIST_TRACKS,active,JSONObject().put("playlistId",target.getString("id")).put("limit",minOf(25,200-read)).put("offset",at))
                                val songs=reply.getJSONArray("items");check(songs.length()<=minOf(25,200-read))
                                for(i in 0 until songs.length()) {
                                    val song=songs.getJSONObject(i);val metadata=song.optJSONObject("match")
                                    if(metadata==null)preview.accept(JSONObject().put("kind","missing"))
                                    else { check(calls.active());val matched=core.callOwned(owner,"musicServicesLibraryMatch",JSONObject().put("track",JSONObject(metadata.toString())));check(calls.active());preview.accept(matched) }
                                    read++
                                }
                                more=reply.optBoolean("hasMore");val next=reply.optInt("nextOffset",at+songs.length());check(!more||next>at&&songs.length()>0);at=next
                            }
                            if(more && read==200) {
                                val tail=calls.request(MusicAssistantOperation.PLAYLIST_TRACKS,active,JSONObject().put("playlistId",target.getString("id")).put("limit",1).put("offset",at))
                                check(tail.getJSONArray("items").length()==0) { "This playlist exceeds the 200-entry transfer limit." }
                                more=false
                            }
                            transferName=target.optString("title").take(200);truncated=more;transfer=preview
                        }}){Text("Match to Bluefin playlist")}
                    }
                }
            }
            itemsIndexed(rows) { _,row->
                Card(Modifier.fillMaxWidth()) { Column(Modifier.padding(16.dp),verticalArrangement=Arrangement.spacedBy(6.dp)) {
                    Text(row.optString("title"),style=MaterialTheme.typography.titleMedium)
                    if(page==AssistantPage.PLAYLISTS) {
                        if(row.optBoolean("dynamic"))Text("Dynamic playlist")
                        TextButton(enabled=!busy,onClick={run{loadPage(active,AssistantPage.PLAYLIST_TRACKS,0,row)}}){Text("View tracks")}
                    } else {
                        Text(row.optString("artist")+row.optString("album").takeIf{it.isNotBlank()}?.let{" · $it"}.orEmpty())
                        Row(horizontalArrangement=Arrangement.spacedBy(8.dp)) { for(mode in listOf("play","add")) {
                            TextButton(enabled=!busy&&selected!=null&&capable("play")&&row.optBoolean("available"),onClick={run(true){calls.request(MusicAssistantOperation.PLAY,active,JSONObject().put("playerId",checkNotNull(selected)).put("uri",row.getString("uri")).put("mode",mode));notice=if(mode=="play")"Playback requested." else "Added to queue.";if(capable("queue"))refreshQueue(active)}}){Text(if(mode=="play")"Play now" else "Add to queue")}
                        } }
                    }
                } }
            }
            item { Row(horizontalArrangement=Arrangement.spacedBy(8.dp)) {
                if(offset>0&&page!=AssistantPage.SEARCH)TextButton(enabled=!busy,onClick={run{loadPage(active,page,previousOffsets.lastOrNull()?:0,back=true)}}){Text("Previous")}
                if(hasMore)TextButton(enabled=!busy,onClick={run{loadPage(active,page,nextOffset)}}){Text("Next")}
                if(rows.isNotEmpty())Text("${offset+1}–${offset+rows.size}")
            } }
        }
        item {
            Column(verticalArrangement=Arrangement.spacedBy(8.dp)) {
                if(busy)LinearProgressIndicator(Modifier.fillMaxWidth())
                error?.let{Text(it,color=MaterialTheme.colorScheme.error)}
                notice?.let{Text(it)}
                Text("Music Assistant controls its own authorized players. Actions already sent can complete after leaving this screen.",style=MaterialTheme.typography.bodySmall)
            }
        }
    }
    transfer?.let { preview-> AlertDialog(onDismissRequest={if(!busy)transfer=null},title={Text("Save matched playlist")},text={Column(verticalArrangement=Arrangement.spacedBy(8.dp)) {
        OutlinedTextField(transferName,{transferName=it.take(200)},label={Text("Playlist name")},enabled=!busy)
        Text("${preview.ids.size} matched library entries · ${preview.ambiguous} ambiguous · ${preview.missing} unavailable")
        if(truncated)Text("Only the first 200 tracks were matched. This creates a playlist containing the matching songs already in your Bluefin library.")
    }},confirmButton={TextButton(enabled=!busy&&preview.ids.isNotEmpty()&&transferName.isNotBlank()&&transferName.toByteArray(Charsets.UTF_8).size<=256,onClick={run(true) {
        check(calls.active());core.callOwned(owner,"createPlaylist",JSONObject().put("name",transferName.trim()).put("itemIds",JSONArray(preview.ids)));check(calls.active());transfer=null;notice="Playlist saved to your Bluefin library."
    }}){Text("Save playlist")}},dismissButton={TextButton(enabled=!busy,onClick={transfer=null}){Text("Cancel")}}) }
}

private const val MUSIC_ASSISTANT_REQUEST=6173
private fun musicAssistantHostActivity(context:android.content.Context):android.app.Activity? {
    var current=context
    repeat(16) {
        if(current is android.app.Activity)return current as android.app.Activity
        current=(current as? android.content.ContextWrapper)?.baseContext?:return null
    }
    return null
}
