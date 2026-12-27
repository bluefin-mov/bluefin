package org.bluefin.android

import android.content.Context
import android.media.MediaCodecList
import android.net.Uri
import androidx.annotation.OptIn
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.foundation.background
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.Alignment
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.common.PlaybackException
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.MediaSession
import androidx.media3.ui.PlayerView
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.selects.select
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONArray
import org.json.JSONObject

/** Observations only. Decoder presence does not prove an individual stream is playable. */
fun decoderObservations(context: Context? = null): JSONObject {
    val codecs = runCatching { MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos }.getOrDefault(emptyArray())
    val types = codecs.filter { !it.isEncoder }.flatMap { it.supportedTypes.toList() }.distinct().sorted()
    val displayRanges = displayHdrRanges(context)
    return JSONObject().put("schemaVersion", 2).put("decoderMimeTypes", JSONArray(types))
        .put("nativeProbeSupported", false).put("hdrQualified", false).put("passthroughQualified", false)
        .put("displayHdrTypes", JSONArray(displayRanges.toList())).put("audioOutputProfiles", audioOutputProfiles(context, codecs))
        .put("videoProfiles", runCatching { videoDecoderProfiles(codecs, displayRanges) }.getOrElse { JSONArray() })
}

@OptIn(UnstableApi::class)
@Composable
fun PlaybackScreen(item: LibraryItem, model: LibraryModel, offline: Boolean = false, audioQueue: List<LibraryItem> = listOf(item), freeLibrary: FreeLibraryPlayback? = null, publicChannel: PublicLivePlayback? = null, onEpisode: ((LibraryItem) -> Unit)? = null, onFinished: (Boolean) -> Unit) {
    if (freeLibrary?.audio == true) {
        FreeLibraryAudioScreen(freeLibrary, model) { onFinished(false) }
        return
    }
    if (item.audio && freeLibrary == null) {
        MusicScreen(item, model, offline, audioQueue) { onFinished(false) }
        return
    }
    val context = LocalContext.current
    val owner = remember(item.id) { model.core.account }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var status by remember(item.id) { mutableStateOf("Preparing playback…") }
    var closing by remember(item.id) { mutableStateOf(false) }
    var ended by remember(item.id) { mutableStateOf(false) }
    var exit by remember(item.id) { mutableStateOf(false) }
    var disposed by remember(item.id) { mutableStateOf(false) }
    val preview = remember(item.id, freeLibrary?.key) { model.demo && freeLibrary == null }
    val publicLive = publicChannel != null

    val library = !preview && !offline && !publicLive && freeLibrary == null && owner != null
    val guide = remember(item.id,owner) { PlayerGuide() }
    val player = remember(item.id) { nativeVideoPlayer(context, item.audio) }
    var controls by remember(player) { mutableStateOf<PlayerView?>(null) }
    var transport by remember(player) { mutableStateOf<VideoTransport?>(null) }
    val surfaceOwner = remember(player) {
        VideoSurfaceOwner<Player, PlayerView>(player, { it.player }, { view, owner -> view.player = owner })
    }
    var firstFrame by remember(player) { mutableStateOf(false) }
    val session = remember(player) { MediaSession.Builder(context, player).build() }
    var position by remember(player) { mutableStateOf(0L) }
    val finished = remember(player) { CompletableDeferred<Unit>() }
    val failed = remember(player) { CompletableDeferred<PlaybackException>() }
    var pendingRecovery by remember(player) { mutableStateOf<PlaybackException?>(null) }
    var compatibilityUsed by remember(player) { mutableStateOf(false) }
    var compatibilityInFlight by remember(player) { mutableStateOf(false) }
    var readerLease by remember(player) { mutableStateOf<VideoReaders.Lease?>(null) }
    var readerStarted by remember(player) { mutableStateOf(false) }
    fun stopReader() {
        if (!disposed) {
            if (player.mediaItemCount > 0) position = player.currentPosition.coerceAtLeast(0)
            player.stop()
            player.clearMediaItems()
        }
    }
    fun requestExit() {
        exit = true
        stopReader()
        finished.complete(Unit)
    }
    DisposableEffect(context, freeLibrary, publicChannel) {
        val stores = (FreeLibraryPreferences.stores(context) + PublicLivePreference.store(context)).distinct()
        val listener = android.content.SharedPreferences.OnSharedPreferenceChangeListener { _, _ ->
            if (freeLibrary != null && FreeLibraryPreferences.read(context) != freeLibrary.access ||
                publicChannel != null && PublicLivePreference.read(context) != publicChannel.access) requestExit()
        }
        if (freeLibrary != null || publicChannel != null) stores.forEach { it.registerOnSharedPreferenceChangeListener(listener) }
        onDispose { stores.forEach { it.unregisterOnSharedPreferenceChangeListener(listener) } }
    }
    DisposableEffect(player, lifecycle) {
        val lease = foregroundVideoReaders.register { requestExit() }
        readerLease = lease
        val listener = object : Player.Listener {
            override fun onRenderedFirstFrame() { firstFrame = true }
            override fun onPlayerError(error: PlaybackException) {
                if (compatibilityInFlight) return
                if (library && item.type != "TvChannel" && !exit && !closing && !compatibilityUsed &&
                    model.core.account == owner && VideoPlaybackPolicy.canRecover(error.errorCode)) {
                    position = player.currentPosition.coerceAtLeast(0)
                    player.stop()
                    pendingRecovery = error
                } else {
                    stopReader()
                    failed.complete(error)
                }
            }
            override fun onPlaybackStateChanged(state: Int) { if (state == Player.STATE_ENDED) { ended = true; requestExit() } }
        }
        // Video belongs to this foreground screen. Background music has its own service.
        val observer = LifecycleEventObserver { _, event -> if (event == Lifecycle.Event.ON_STOP) requestExit() }
        player.addListener(listener); lifecycle.addObserver(observer)
        onDispose {
            lifecycle.removeObserver(observer); player.removeListener(listener)
            requestExit()
            disposed = true
            surfaceOwner.close()
            controls = null
            session.release(); player.release()
            // If the coroutine never started, there can be no captured plan.
            if (!readerStarted) foregroundVideoReaders.finished(lease)
        }
    }
    LaunchedEffect(guide.plan, owner) {
        if (!library || guide.plan == null || owner == null || item.type == "TvChannel") return@LaunchedEffect
        // Ancillary reads must not block the play request or create a second decoder.
        runCatching { guide.cues = cues(item,model.core.callOwned(owner,"mediaSegments",JSONObject().put("itemId",item.id))) }
        if (item.type == "Episode" && item.seriesId != null) runCatching {
            val query = JSONObject().put("seriesId",item.seriesId).put("playerPage",true).put("limit",2).put("startItemId",item.id)
            guide.next = following(item,model.core.callOwned(owner,"seriesEpisodes",query).items())
            val seasonPage = JSONObject().put("seriesId",item.seriesId).put("seasonId",item.seasonId)
                .put("playerPage",true).put("limit",200).put("startIndex",0)
            guide.previous = preceding(item,model.core.callOwned(owner,"seriesEpisodes",seasonPage).items())
        }
    }
    LaunchedEffect(item.id) {
        readerStarted = true
        val lease = readerLease
        var plan: JSONObject? = null
        var startAttempted = false
        var reportJob: Job? = null
        var showError = false
        fun checkAdmission() {
            if (exit || disposed || !lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED) || model.core.account != owner ||
                publicChannel != null && (PublicLivePreference.read(context) != publicChannel.access || !publicChannel.access.permits(publicChannel.channel.id)) ||
                freeLibrary != null && (FreeLibraryPreferences.read(context) != freeLibrary.access ||
                    !freeLibrary.access.permits(freeLibrary.item))) {
                requestExit()
                error("Video playback was closed before preparation completed.")
            }
        }
        fun fields() = JSONObject().put("itemId", item.id)
            .put("mediaSourceId", plan?.optString("mediaSourceId"))
            .put("playSessionId", plan?.optString("playSessionId"))
            .put("playMethod", plan?.optString("playMethod"))
            .put("liveStreamId", plan?.optJSONObject("source")?.optString("LiveStreamId"))
            .put("positionTicks", position * 10000 + (plan?.optLong("startOffsetTicks") ?: 0))
        try {
            check(lease != null) { "Finish closing the previous video before playing another." }
            check(freeLibrary == null || item.id == freeLibrary.item.id && item.type == freeLibrary.item.libraryItem.type) {
                "The selected free library media changed."
            }
            check(publicChannel == null || freeLibrary == null && item.id == publicChannel.channel.id && item.type == "TvChannel") {
                "The explicit public channel selection changed."
            }
            MusicService.stopAndJoin()
            if (freeLibrary != null) {
                checkAdmission()
                val publicPlan = model.core.freeLibraryPlan(freeLibrary.item, freeLibrary.access) {
                    !exit && !disposed && model.core.account == owner &&
                        FreeLibraryPreferences.read(context) == freeLibrary.access
                }
                currentCoroutineContext().ensureActive()
                checkAdmission()
                player.setMediaItem(MediaItem.Builder().setUri(publicPlan.streamUrl)
                    .setMimeType(publicPlan.mimeType)
                    .setMediaMetadata(androidx.media3.common.MediaMetadata.Builder()
                        .setTitle(publicPlan.item.title).setArtist(publicPlan.item.creator).build())
                    .build())
                player.prepare(); player.play()
                status = publicPlan.item.attribution
            } else if (publicLive) {
                checkAdmission()
                val selected = requireNotNull(publicChannel)
                val channel = model.core.publicLiveChannel(item.id, selected.access) {
                    !exit && !disposed && model.core.account == owner && PublicLivePreference.read(context) == selected.access
                }
                currentCoroutineContext().ensureActive()
                checkAdmission()
                player.setMediaItem(MediaItem.Builder().setUri(channel.streamUrl)
                    .setMimeType(if (channel.id.startsWith("public-live-rp-")) "audio/aac" else androidx.media3.common.MimeTypes.APPLICATION_M3U8).build())
                player.prepare(); player.play()
                status = channel.name + " · " + channel.credit
            } else if (preview) {
                currentCoroutineContext().ensureActive()
                checkAdmission()
                check(item.audio) { "This synthetic catalog entry has no playable media. Choose Three notes at sea." }
                player.setMediaItem(MediaItem.fromUri("asset:///bluefin-tone.wav")); player.prepare(); player.play()
                status = "Original synthetic audio"
            } else {
                checkAdmission()
                val observed = withContext(kotlinx.coroutines.Dispatchers.Default) { decoderObservations(context) }
                checkAdmission()
                // Retrieve any native resource IDs even if the screen is dismissed during a bounded JNI call.
                withContext(NonCancellable) {
                    plan = model.core.callOwned(owner, "playback", JSONObject().put("itemId", item.id).put("startTicks", item.ticks)
                        .put("mediaType", if (item.audio) "Audio" else "Video")
                        .put("fullVideoTimeline", item.type != "TvChannel").put("androidCapabilities", observed)
                        .put("adaptivePlayback", true).put("networkClass", playbackNetworkClass(context))
                        .apply { model.irohConfig()?.let { put("iroh", it) } })
                }
                currentCoroutineContext().ensureActive()
                checkAdmission()
                val p = requireNotNull(plan)
                val uri = Uri.parse(p.getString("url"))
                check(uri.scheme == "http" && uri.host == "127.0.0.1" && uri.userInfo == null && uri.fragment == null) { "Native core did not return its loopback stream proxy" }
                check(p.optJSONObject("headers")?.length() in listOf(null, 0)) { "Unexpected player credentials" }
                check(!p.optBoolean("nativeProbeRequired")) { "This stream needs an unqualified native asset probe" }
                // Admit the saved position before the first load. This avoids
                // opening the beginning and then flushing it to seek elsewhere.
                player.setMediaItem(MediaItem.Builder().setUri(uri).setMimeType(nativeStreamMimeType(p)).build(),
                    VideoPlaybackPolicy.startPositionMs(item.ticks, p.optLong("startOffsetTicks")))
                player.prepare(); player.play()
                status = p.optString("playMethod", "Playing")
                guide.plan = p
            }
            val watchdog = VideoPlaybackWatchdog()
            var startConfirmed = false
            var lastStartAttempt = 0L
            var lastProgress = android.os.SystemClock.elapsedRealtime()
            while (!exit) {
                val completed = withTimeoutOrNull(400) {
                    select {
                        finished.onAwait { true }
                        failed.onAwait { throw it }
                    }
                }
                if (completed == null && !exit) {
                    checkAdmission()
                    val now = android.os.SystemClock.elapsedRealtime()
                    val current = if (pendingRecovery != null) position else player.currentPosition.coerceAtLeast(0)
                    val action = if (pendingRecovery != null) {
                        pendingRecovery = null
                        VideoPlaybackWatchdog.Action.RETRY
                    } else watchdog.poll(now, player.playWhenReady,
                        player.playbackState == Player.STATE_BUFFERING, current, player.bufferedPosition)
                    when (action) {
                        VideoPlaybackWatchdog.Action.WAIT -> Unit
                        VideoPlaybackWatchdog.Action.FAIL -> error("The stream isn’t responding. Check the connection and try again.")
                        VideoPlaybackWatchdog.Action.RETRY -> {
                            val previous = plan
                            if (library && previous != null && item.type != "TvChannel") {
                                check(!compatibilityUsed) { "The compatible stream is not responding. Check the connection and try again." }
                                compatibilityUsed = true
                                compatibilityInFlight = true
                                val oldFields = fields()
                                // Retire the old decoder before closing its proxy; a late
                                // old-stream error must not poison the replacement.
                                player.stop()
                                val observed = withContext(kotlinx.coroutines.Dispatchers.Default) { decoderObservations(context) }
                                checkAdmission()
                                val estimate = androidx.media3.exoplayer.upstream.DefaultBandwidthMeter.getSingletonInstance(context).bitrateEstimate
                                val recovery = recoveryPlaybackRequest(item.id, previous, current, observed, estimate, playbackNetworkClass(context))
                                val ticks = recovery.getLong("startTicks")
                                model.irohConfig()?.let { recovery.put("iroh", it) }
                                reportJob?.join()
                                withContext(NonCancellable) {
                                    // Capture the replacement before any cancellation point.
                                    plan = model.core.callOwned(owner, "playback", recovery)
                                    if (startAttempted) runCatching { model.core.callOwned(owner, "stopped", oldFields) }
                                    val release = runCatching { model.core.callOwned(owner, "releasePlayback", oldFields) }
                                    val stop = runCatching { model.core.callOwned(owner, "stopPlaybackProxy", JSONObject().put("proxyId", previous.getString("proxyId"))) }
                                    if (release.isFailure || stop.isFailure) model.message("The previous stream closed locally; server cleanup could not be confirmed.")
                                }
                                checkAdmission()
                                val replacement = requireNotNull(plan)
                                val uri = Uri.parse(replacement.getString("url"))
                                check(uri.scheme == "http" && uri.host == "127.0.0.1" && uri.userInfo == null && uri.fragment == null) { "Invalid native playback proxy" }
                                check(replacement.optJSONObject("headers")?.length() in listOf(null, 0) && !replacement.optBoolean("nativeProbeRequired")) { "Unqualified replacement stream" }
                                firstFrame = false
                                prepareRecoveredPlayback(player,
                                    MediaItem.Builder().setUri(uri).setMimeType(nativeStreamMimeType(replacement)).build(),
                                    VideoPlaybackPolicy.startPositionMs(ticks, replacement.optLong("startOffsetTicks")))
                                compatibilityInFlight = false
                                guide.plan = replacement
                                startAttempted = false; startConfirmed = false; lastStartAttempt = 0
                                status = "Adjusting quality to the connection…"
                            } else {
                                // Local/public HLS keeps its native ABR and existing timeline.
                                val media = player.currentMediaItem ?: error("The stream was closed.")
                                prepareRecoveredPlayback(player, media, current)
                            }
                        }
                    }
                    position = current
                    if (library && firstFrame && player.isPlaying && !startConfirmed && reportJob?.isActive != true &&
                        (!startAttempted || now - lastStartAttempt >= 10_000)) {
                        // A server failure must not interrupt native playback.
                        // Record a start only once a frame is actually playing.
                        startAttempted = true
                        lastStartAttempt = now
                        val snapshot = fields().put("isPaused", false)
                        reportJob = launch {
                            startConfirmed = runCatching {
                                model.core.callOwned(owner, "started", snapshot)
                            }.isSuccess
                        }
                    }
                    if (library && startConfirmed && reportJob?.isActive != true && now - lastProgress >= 10_000) {
                        lastProgress = now
                        val snapshot = fields().put("isPaused", !player.isPlaying)
                        reportJob = launch { runCatching { model.core.callOwned(owner, "progress", snapshot) } }
                    }
                }
            }
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
            if (!exit && !disposed) {
                status = e.message ?: "Playback unavailable"
                showError = true
            }
        } finally {
            closing = true
            try {
                stopReader()
                withContext(NonCancellable) {
                    reportJob?.join()
                    if (plan != null) {
                        if (startAttempted) runCatching { model.core.callOwned(owner, "stopped", fields()) }
                        val release = runCatching { model.core.callOwned(owner, "releasePlayback", fields()) }
                        val stop = runCatching { model.core.callOwned(owner, "stopPlaybackProxy", JSONObject().put("proxyId", plan!!.getString("proxyId"))) }
                        if (release.isFailure || stop.isFailure) model.message("Playback closed locally. Server resource cleanup could not be confirmed.")
                    }
                }
                foregroundVideoReaders.finished(lease)
            } catch (failure: Throwable) {
                foregroundVideoReaders.failed(lease, failure)
                throw failure
            }
        }
        // The error stays visible only after the player and captured plan are retired.
        if (showError && !exit) {
            closing = false
            finished.await()
        }
        val requested = guide.pending ?: guide.next?.takeIf {
            ended && context.getSharedPreferences("bluefin.video", Context.MODE_PRIVATE).getBoolean("autoplayNext",true)
        }
        if (library && !disposed && model.core.account == owner && onEpisode != null &&
            requested != null && lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) onEpisode(requested)
        else onFinished(ended)
    }
    androidx.activity.compose.BackHandler { requestExit() }
    val accessibility = context.getSystemService(android.view.accessibility.AccessibilityManager::class.java)
    val keepControls = accessibility?.isTouchExplorationEnabled == true
    LaunchedEffect(guide.activity, guide.menu, guide.held, guide.showing, firstFrame, closing, exit, keepControls) {
        val timeout = PlayerControlIdle.delayMs(guide.showing, guide.menu.isNotEmpty(), guide.held,
            blocked = !firstFrame || closing || exit || failed.isCompleted || keepControls) ?: return@LaunchedEffect
        delay(timeout)
        guide.dismiss()
        controls?.hideController()
    }
    LaunchedEffect(guide.showing, guide.menu, controls) {
        if (guide.showing && guide.menu.isEmpty()) controls?.showController() else controls?.hideController()
    }
    val offset = (guide.plan?.optLong("startOffsetTicks") ?: 0) / 10000
    val marker = guide.cues.firstOrNull { position + offset in it.start until it.end &&
        (player.duration <= 0 || it.end <= player.duration + offset) }
    Box(Modifier.fillMaxSize().background(Color.Black)) {
        key(player) { AndroidView(
            factory = { context ->
                object : PlayerView(context) {
                    override fun dispatchTouchEvent(event: android.view.MotionEvent): Boolean {
                        guide.interact(event.actionMasked != android.view.MotionEvent.ACTION_UP &&
                            event.actionMasked != android.view.MotionEvent.ACTION_CANCEL)
                        return super.dispatchTouchEvent(event)
                    }
                    override fun dispatchKeyEvent(event: android.view.KeyEvent): Boolean {
                        guide.interact(event.action == android.view.KeyEvent.ACTION_DOWN)
                        return super.dispatchKeyEvent(event)
                    }
                }.apply {
                    controls = this
                    transport = VideoTransport(this, player)
                    applyBluefinPlayerColors()
                    surfaceOwner.attach(this)
                    useController = true
                    // One timer also owns the title, actions and open menus, even while paused.
                    controllerShowTimeoutMs = 0
                    controllerAutoShow = false
                    controllerHideOnTouch = true
                    setKeepContentOnPlayerReset(true)
                    setShowBuffering(PlayerView.SHOW_BUFFERING_WHEN_PLAYING)
                    setControllerVisibilityListener(PlayerView.ControllerVisibilityListener {
                        if (guide.menu.isEmpty()) {
                            if (it == android.view.View.VISIBLE && !guide.showing) guide.interact()
                            else if (it != android.view.View.VISIBLE) guide.showing = false
                        }
                    })
                    requestFocus()
                }
            },
            modifier = Modifier.fillMaxSize(),
            onReset = null,
            onRelease = {
                transport?.close(); transport = null
                surfaceOwner.detach(it)
                if (controls === it) controls = null
            },
            update = {
                surfaceOwner.attach(it)
                controls = it
                transport?.update(guide.previous?.let { target -> { guide.pending=target;requestExit() } },
                    guide.next?.let { target -> { guide.pending=target;requestExit() } }) { held -> guide.interact(held) }
                it.resizeMode = if (guide.zoom) androidx.media3.ui.AspectRatioFrameLayout.RESIZE_MODE_ZOOM
                    else androidx.media3.ui.AspectRatioFrameLayout.RESIZE_MODE_FIT
                it.setShowSubtitleButton(true)
                it.applyBluefinPlayerColors()
            }
        ) }
        if (!firstFrame && !closing && !exit && !failed.isCompleted && (library || freeLibrary != null)) {
            ItemArtwork(item, model, Modifier.fillMaxSize())
            CircularProgressIndicator(Modifier.align(Alignment.Center))
        }
        AnimatedVisibility(visible = guide.menu.isEmpty() && (guide.showing || closing || failed.isCompleted || player.mediaItemCount == 0),
            enter = fadeIn(), exit = fadeOut(), modifier = Modifier.align(Alignment.TopStart)) {
            Column(Modifier.fillMaxWidth().background(playerGlassColor()).padding(14.dp).playerActivity(guide)) {
                Row(verticalAlignment=Alignment.CenterVertically, horizontalArrangement=Arrangement.spacedBy(12.dp)) {
                    if (library) ItemArtwork(item.copy(artworkSources = listOf(CatalogArtwork(item.seriesId ?: item.id, logo=true))),
                        model,Modifier.widthIn(max=132.dp).heightIn(max=54.dp))
                    Column(Modifier.weight(1f)) {
                        Text(item.name, color=Color.White, style=MaterialTheme.typography.titleMedium.copy(shadow=PlayerTextShadow), maxLines=2)
                        if (!library || guide.plan == null || failed.isCompleted || closing || player.mediaItemCount == 0) Text(status,color=Color.LightGray,style=LocalTextStyle.current.copy(shadow=PlayerTextShadow))
                        else if (player.duration > position && player.isPlaying) {
                            val eta = System.currentTimeMillis() + ((player.duration-position)/player.playbackParameters.speed).toLong()
                            Text("Ends at " + android.text.format.DateFormat.getTimeFormat(context).format(java.util.Date(eta)),
                                color=Color.LightGray,style=MaterialTheme.typography.bodySmall.copy(shadow=PlayerTextShadow))
                        }
                    }
                    if (library && guide.plan != null && !closing && player.mediaItemCount > 0) PlayerMenuButton(onClick={ guide.interact(); guide.menu = "More" }) { Text("More") }
                    PlayerMenuButton(onClick={requestExit()}, enabled=!closing) { Text(if (closing) "Closing…" else "Back to library",color=Color.White) }
                }
            }
        }
        if (!closing && !exit && guide.menu.isEmpty()) Row(Modifier.align(Alignment.BottomEnd).padding(end=20.dp,bottom=if(guide.showing) 112.dp else 28.dp)
            .horizontalScroll(rememberScrollState()).background(playerGlassColor(),RoundedCornerShape(26.dp)).playerActivity(guide),
            horizontalArrangement=Arrangement.spacedBy(10.dp)) {
            if (marker != null) PlayerMenuButton(onClick={ player.seekTo((marker.end-offset).coerceAtLeast(0)) }) { Text(marker.title) }
            guide.next?.let { next ->
                if (!guide.showing && player.duration > 0 && player.duration-position <= 30_000)
                    PlayerMenuButton(onClick={guide.pending=next;requestExit()}) { Text("Next episode") }
            }
        }
        if (library && owner != null && !closing) PlayerMenu(guide,model,owner,item,player) { guide.pending=it;requestExit() }
    }
}

@OptIn(UnstableApi::class)
@Composable
fun MusicScreen(item: LibraryItem, model: LibraryModel, offline: Boolean, queue: List<LibraryItem>, done: () -> Unit) {
    val context = LocalContext.current
    val owner = remember(item.id, offline) { model.core.account }
    var controller by remember { mutableStateOf<androidx.media3.session.MediaController?>(null) }
    var status by remember { mutableStateOf("Connecting music service…") }
    val scope = rememberCoroutineScope()
    DisposableEffect(item.id, offline) {
        val token = androidx.media3.session.SessionToken(context, android.content.ComponentName(context, MusicService::class.java))
        val future = androidx.media3.session.MediaController.Builder(context, token).buildAsync()
        var disposed = false
        future.addListener({
            if (!disposed) runCatching {
                controller = future.get()
                check(model.core.account == owner && !model.core.cleanupPending) { "The music account changed." }
                MusicService.start(context, queue, offline, model.irohConfig())
            }.onFailure { status = "Music service unavailable" }
        }, androidx.core.content.ContextCompat.getMainExecutor(context))
        onDispose { disposed = true; androidx.media3.session.MediaController.releaseFuture(future) }
    }
    LaunchedEffect(item.id) {
        while (true) { delay(500); MusicService.current()?.let { status = it.status } }
    }
    androidx.activity.compose.BackHandler { done() }
    val allowed = { model.core.account == owner && !model.core.cleanupPending &&
        MusicService.current()?.hasActivePlayback == true && MusicService.current()?.publicPlayback == null }
    ExpandedMusicPlayer(model.core, item.name, "", status, controller, allowed, collapse = done,
        stop = {
            if (model.core.account == owner) MusicService.requestStop()
            scope.launch { if (model.core.account == owner) MusicService.stopAndJoin(); done() }
        })

}
