package org.bluefin.android

import android.annotation.SuppressLint
import android.content.Intent
import android.content.res.AssetManager
import android.content.res.Configuration
import android.graphics.Color
import android.media.AudioManager
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import android.provider.OpenableColumns
import android.webkit.ValueCallback
import android.view.KeyEvent
import android.view.View
import android.webkit.CookieManager
import android.webkit.RenderProcessGoneDetail
import android.webkit.ServiceWorkerClient
import android.webkit.ServiceWorkerController
import android.webkit.WebChromeClient
import android.webkit.WebMessage
import android.webkit.WebMessagePort
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.addCallback
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.ComposeView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import java.io.IOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.launch

/** One private host for the packaged Rust view on touch and remote devices. */
class GpuiActivity : ComponentActivity() {
    private lateinit var root: FrameLayout
    private lateinit var policy: GpuiWebPolicy
    private var web: WebView? = null
    private var connectPort: WebMessagePort? = null
    private var fullscreen: View? = null
    private var fullscreenCallback: WebChromeClient.CustomViewCallback? = null
    private var lease: VideoReaders.Lease? = null
    private var webHandlesInsets = false
    private var ready = false
    private var exitUntil = 0L
    private var connecting = false
    private var youtube: ComposeView? = null
    private var musicAssistant: ComposeView? = null
    private val reads = mutableMapOf<String, kotlinx.coroutines.Job>()
    private var highlights: kotlinx.coroutines.Job? = null
    private var games: GpuiGames? = null
    private var levelExport: Pair<String,(Boolean)->Unit>? = null
    private val saveGameLevel = registerForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
        val request=levelExport ?: return@registerForActivityResult
        levelExport=null
        lifecycleScope.launch {
            val ok=withContext(Dispatchers.IO) {
                runCatching {
                    require(uri?.scheme=="content")
                    contentResolver.openOutputStream(uri!!,"w")?.use {it.write(request.first.toByteArray(Charsets.UTF_8))} ?: error("No export destination")
                    true
                }.getOrDefault(false)
            }
            request.second(ok)
        }
    }

    private var gameFiles: ValueCallback<Array<Uri>>? = null
    private var musicFiles: ValueCallback<Array<Uri>>? = null
    private val pickMusic = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        val callback = musicFiles ?: return@registerForActivityResult
        lifecycleScope.launch {
            val selected = withContext(Dispatchers.IO) {
                if (uri?.scheme != "content") return@withContext null
                try {
                    val columns = arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
                    contentResolver.query(uri, columns, null, null, null)?.use { cursor ->
                        if (!cursor.moveToFirst() || cursor.isNull(0) || cursor.isNull(1)) return@use null
                        MusicPlaylistDocument.admit(uri.scheme, cursor.getString(0), cursor.getLong(1))?.let { uri }
                    }
                } catch (_: RuntimeException) { null }
            }
            if (musicFiles === callback) {
                musicFiles = null
                callback.onReceiveValue(if (ready && web?.url == policy.entry && selected != null) arrayOf(selected) else null)
            }
        }
    }
    private val pickGames = registerForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        val callback = gameFiles ?: return@registerForActivityResult
        lifecycleScope.launch {
            val files = withContext(Dispatchers.IO) {
                uris.take(64).filter { uri ->
                    if (uri.scheme != "content") return@filter false
                    try {
                        val columns = arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
                        contentResolver.query(uri, columns, null, null, null)?.use { c ->
                            c.moveToFirst() && !c.isNull(1) && gpuiGameFile(c.getString(0), c.getLong(1))
                        } == true
                    } catch (_: RuntimeException) { false }
                }
            }
            if (gameFiles === callback) {
                gameFiles = null
                callback.onReceiveValue(if (web?.url == policy.entry && files.isNotEmpty()) files.toTypedArray() else null)
            }
        }
    }
    private val connect = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        connecting = false
        // A signed-in library or explicit Sources request needs the native
        // player. Otherwise keep the viewport, filters and compiled GPU state.
        if (result.data == null && (result.resultCode == RESULT_OK || result.resultCode == RESULT_FIRST_USER)) {
            setResult(result.resultCode)
            finish()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (!resources.getBoolean(R.bool.bluefin_gpui_bundled)) { finish(); return }
        policy = GpuiWebPolicy(getString(R.string.bluefin_public_catalog_origin))
        WindowCompat.setDecorFitsSystemWindows(window, false)
        root = FrameLayout(this)
        ViewCompat.setOnApplyWindowInsetsListener(root) { view, insets ->
            val padding = insets.getInsets(WindowInsetsCompat.Type.systemBars() or
                WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime())
            // Current WebViews expose system bars and cutouts through CSS
            // safe-area-inset-*. GPUI already positions controls inside them.
            if (fullscreen != null || (webHandlesInsets && web != null && youtube == null && musicAssistant == null)) {
                view.setPadding(0, 0, 0, 0)
            } else {
                view.setPadding(padding.left, padding.top, padding.right, padding.bottom)
            }
            insets
        }
        setContentView(root)
        onBackPressedDispatcher.addCallback(this) { back() }
        lifecycleScope.launch {
            try {
                MusicService.stopAndJoin()
                if (isFinishing) return@launch
                val television = resources.configuration.uiMode and Configuration.UI_MODE_TYPE_MASK == Configuration.UI_MODE_TYPE_TELEVISION
                val document = withContext(Dispatchers.IO) {
                    val seed = gpuiSourceSeed(FreeLibraryPreferences.read(this@GpuiActivity),
                        PublicLivePreference.enabled(this@GpuiActivity))
                    val index = assets.open("gpui/index.html").bufferedReader().use { it.readText() }
                    GpuiDocument(index, seed, policy, television)
                }
                if (isFinishing) return@launch
                val view = WebView(this@GpuiActivity)
                web = view
                // M144 forwards insets to all WebViews, including split screen.
                // Preserve the host padding on older engines and for TV overscan.
                val major = WebView.getCurrentWebViewPackage()?.versionName
                    ?.substringBefore('.')?.toIntOrNull() ?: 0
                webHandlesInsets = !television && major >= 144
                configure(view, document)
                root.addView(view)
                ViewCompat.requestApplyInsets(root)
                view.requestFocus()
                view.loadUrl(policy.entry)
                // start() returns before GPUI asynchronously tries WebGPU and then
                // WebGL2. Its input textarea appears only after a renderer exists.
                var checks = 0
                while (web === view && !isFinishing && !ready) {
                    delay(250)
                    if (!lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) continue
                    if (++checks >= 120) { unavailable(); break }
                    if (view.url != policy.entry) continue
                    view.evaluateJavascript(STARTUP) { state ->
                        if (web === view && !isFinishing && !ready) when (state) {
                            "1" -> {
                                if (view.url != policy.entry) return@evaluateJavascript
                                try {
                                    bindConnect(view)
                                } catch (_: RuntimeException) {
                                    unavailable()
                                    return@evaluateJavascript
                                }
                                view.evaluateJavascript("window.bluefinNativeButtons = true", null)
                                ready = true
                                focusInput()
                            }
                            "-1" -> unavailable()
                        }
                    }
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                unavailable()
            }
        }
    }

    // postWebMessage transfers to the main frame only, with an exact target
    // origin. Neither subresources nor other WebViews receive this endpoint.
    private fun bindConnect(view: WebView) {
        val (receiver, sender) = view.createWebMessageChannel()
        connectPort = receiver
        games?.cancel()
        games = GpuiGames(this, lifecycleScope,
            foreground={web===view && !isFinishing && !connecting && fullscreen==null && youtube==null && view.url==policy.entry && connectPort===receiver && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)},
            respond={reply->if(web===view && !isFinishing && view.url==policy.entry && connectPort===receiver)runCatching{receiver.postMessage(WebMessage(reply))};Unit},
            export={data,done->
                levelExport?.second?.invoke(false)
                levelExport=data to done
                try{saveGameLevel.launch("maze.bluefin-level")}catch(_:RuntimeException){levelExport=null;done(false)}
            })
        receiver.setWebMessageCallback(object : WebMessagePort.WebMessageCallback() {
            override fun onMessage(port: WebMessagePort, message: WebMessage) {
                if (web !== view || isFinishing || connecting || fullscreen != null || youtube != null || musicAssistant != null ||
                    !lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) ||
                    view.url != policy.entry || !message.ports.isNullOrEmpty()) return
                val payload = message.data ?: return
                if(payload.startsWith("games:")){games?.receive(payload);return}
                if (payload.startsWith("public:") && !policy.hasPublicService) {
                    val read = GpuiPublicRead.parse(payload) ?: return
                    if (read.id in reads || reads.size >= 12) return
                    val job = lifecycleScope.launch(start = kotlinx.coroutines.CoroutineStart.LAZY) {
                        try {
                            val result = read.execute(BluefinRuntime.core(this@GpuiActivity))
                            if (web === view && !isFinishing && view.url == policy.entry && connectPort === receiver) {
                                runCatching { receiver.postMessage(WebMessage("public:${read.id}:$result")) }
                            }
                        } finally {
                            if (connectPort === receiver) reads.remove(read.id)
                        }
                    }
                    reads[read.id] = job
                    job.start()
                    return
                }
                if (payload.startsWith("cancel:") && !policy.hasPublicService) {
                    reads.remove(payload.removePrefix("cancel:"))?.cancel()
                    return
                }
                if (payload == "highlights" && !policy.hasPublicService) {
                    if (highlights?.isActive == true) return
                    highlights = lifecycleScope.launch {
                        val rows = GpuiYouTubeHighlights.read()
                        if (web === view && !isFinishing && view.url == policy.entry && connectPort === receiver) {
                            runCatching { receiver.postMessage(WebMessage(rows)) }
                        }
                    }
                    return
                }
                if (payload.startsWith("youtube:")) {
                    val url = payload.removePrefix("youtube:")
                    val route = gpuiYouTubeRoute(url) ?: return
                    showYouTube(view, url, route)
                    return
                }
                if (payload == "music-assistant") {
                    showMusicAssistant(view)
                    return
                }
                if (payload == "remote") {
                    connecting = true
                    connect.launch(Intent(this@GpuiActivity, RemoteActivity::class.java))
                    return
                }
                if (!policy.acceptsConnect(view.url, payload, false)) return
                connecting = true
                connect.launch(Intent(this@GpuiActivity, GpuiConnectActivity::class.java))
            }
        })
        view.postWebMessage(WebMessage("", arrayOf(sender)), Uri.parse(policy.origin))
    }

    private fun showMusicAssistant(view: WebView) {
        val core=BluefinRuntime.core(this)
        if(core.account==null || core.cleanupPending) { message("Sign in to your Bluefin account first.");return }
        view.evaluateJavascript("document.querySelectorAll('video,audio').forEach(m=>m.pause())",null)
        view.onPause();view.visibility=View.GONE
        val screen=ComposeView(this)
        musicAssistant=screen
        ViewCompat.requestApplyInsets(root)
        screen.setContent {
            MaterialTheme(colorScheme=bluefinColorScheme()) {
                Surface(Modifier.fillMaxSize()) { NativeMusicAssistantScreen(core,::closeMusicAssistant) }
            }
        }
        root.addView(screen,FrameLayout.LayoutParams(-1,-1));screen.requestFocus()
    }

    private fun closeMusicAssistant() {
        val screen=musicAssistant?:return
        musicAssistant=null
        root.removeView(screen);screen.disposeComposition()
        ViewCompat.requestApplyInsets(root)
        web?.visibility=View.VISIBLE
        if(!isFinishing && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) { web?.onResume();focusInput() }
    }

    // The provider never navigates the GPUI WebView and receives no message
    // port. The existing native screen owns consent and fresh video admission.
    private fun showYouTube(view: WebView, url: String, route: GpuiYouTubeRoute) {
        if (!FreeLibraryPreferences.read(this).masterEnabled) {
            message("Enable public libraries to open YouTube.")
            return
        }
        if (route == GpuiYouTubeRoute.ACCOUNT) {
            openYouTubePage(this, url, ::message)
            return
        }
        exitUntil = 0L
        view.evaluateJavascript("document.querySelectorAll('video,audio').forEach(m=>m.pause())", null)
        view.onPause()
        view.visibility = View.GONE
        val screen = ComposeView(this)
        youtube = screen
        ViewCompat.requestApplyInsets(root)
        screen.setContent {
            MaterialTheme(colorScheme = bluefinColorScheme()) {
                Surface(Modifier.fillMaxSize()) {
                    if (route == GpuiYouTubeRoute.WATCH && policy.hasPublicService && NativeCore.available) {
                        YouTubeSourceScreen(BluefinRuntime.core(this@GpuiActivity), initialInput = url, done = ::closeYouTube)
                    } else {
                        YouTubeBrowser(initialUrl = url, close = ::closeYouTube)
                    }
                }
            }
        }
        root.addView(screen, FrameLayout.LayoutParams(-1, -1))
        screen.requestFocus()
    }

    private fun closeYouTube() {
        val screen = youtube ?: return
        youtube = null
        ViewCompat.requestApplyInsets(root)
        root.removeView(screen)
        screen.disposeComposition()
        web?.visibility = View.VISIBLE
        if (!isFinishing && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) {
            web?.onResume()
            focusInput()
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun configure(view: WebView, document: GpuiDocument) {
        view.setBackgroundColor(getColor(R.color.bluefin_icon_background))
        view.isFocusableInTouchMode = true
        view.importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
        view.isSaveEnabled = false
        view.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            allowFileAccess = false
            allowContentAccess = false
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            safeBrowsingEnabled = true
            javaScriptCanOpenWindowsAutomatically = false
            setSupportMultipleWindows(false)
            // Rust creates the media element only for a user-selected play action.
            mediaPlaybackRequiresUserGesture = false
            cacheMode = WebSettings.LOAD_NO_CACHE
        }
        CookieManager.getInstance().setAcceptThirdPartyCookies(view, false)
        ServiceWorkerController.getInstance().setServiceWorkerClient(GpuiWorker(applicationContext.assets, policy))
        view.webViewClient = object : WebViewClient() {
            override fun onPageFinished(view: WebView, url: String) {
                if (url == policy.entry) updateOutputVolume()
            }

            override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
                val destination = request.requestHeaders.entries.firstOrNull { it.key.equals("Sec-Fetch-Dest", true) }?.value
                val route = policy.route(request.url.toString(), request.method, request.isForMainFrame,
                    request.requestHeaders.keys, destination)
                if (route == GpuiRoute.NETWORK) return null
                if (route == GpuiRoute.DENY) return denied()
                if (route == GpuiRoute.WORKER) return workerScript(assets)
                val stream = try {
                    if (route == GpuiRoute.INDEX) document.html.byteInputStream()
                    else assets.open("gpui/" + route.file)
                } catch (_: IOException) { return denied() }
                val headers = mapOf("Cache-Control" to "no-store", "X-Content-Type-Options" to "nosniff",
                    "Referrer-Policy" to "no-referrer", "Content-Security-Policy" to document.csp)
                return WebResourceResponse(route.mime, if (route == GpuiRoute.WASM || route.mime == "image/webp" || route.mime == "application/octet-stream") null else "UTF-8",
                    200, "OK", headers, stream)
            }

            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                val url = request.url.toString()
                if (request.method == "GET" && policy.publisher(url, request.isForMainFrame, request.hasGesture())) {
                    val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url)).addCategory(Intent.CATEGORY_BROWSABLE)
                    runCatching { startActivity(intent) }.onFailure { message("No app could open this publisher.") }
                }
                // The initial loadUrl is the only navigation inside this WebView.
                return true
            }

            override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
                if (request.isForMainFrame) unavailable()
            }

            override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
                destroyWebView()
                unavailable()
                return true
            }
        }
        view.webChromeClient = object : WebChromeClient() {
            override fun onShowFileChooser(view: WebView, callback: ValueCallback<Array<Uri>>, params: FileChooserParams): Boolean {
                // Only the packaged document can request these bounded pickers.
                // Never retain URI permissions or enable general file URL access.
                if (view !== web || !ready || view.url != policy.entry || gameFiles != null || musicFiles != null || params.isCaptureEnabled) return false
                if (params.mode == FileChooserParams.MODE_OPEN) {
                    musicFiles = callback
                    try { pickMusic.launch(arrayOf("*/*")) }
                    catch (_: RuntimeException) {
                        musicFiles = null
                        callback.onReceiveValue(null)
                        message("No playlist file picker available")
                    }
                    return true
                }
                if (params.mode != FileChooserParams.MODE_OPEN_MULTIPLE) return false
                gameFiles = callback
                try {
                    pickGames.launch(arrayOf("*/*"))
                } catch (_: android.content.ActivityNotFoundException) {
                    gameFiles = null
                    callback.onReceiveValue(null)
                    message("No file picker available")
                }
                return true
            }

            override fun onShowCustomView(view: View, callback: CustomViewCallback) {
                if (fullscreen != null || isFinishing || web == null) { callback.onCustomViewHidden(); return }
                fullscreen = view
                fullscreenCallback = callback
                root.addView(view, FrameLayout.LayoutParams(-1, -1))
                view.setBackgroundColor(Color.BLACK)
                view.requestFocus()
                WindowCompat.getInsetsController(window, root).apply {
                    systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                    hide(WindowInsetsCompat.Type.systemBars())
                }
                ViewCompat.requestApplyInsets(root)
            }
            override fun onHideCustomView() = hideFullscreen()
        }
    }

    private fun hideFullscreen() {
        val view = fullscreen ?: return
        fullscreen = null
        val callback = fullscreenCallback
        fullscreenCallback = null
        root.removeView(view)
        callback?.onCustomViewHidden()
        WindowCompat.getInsetsController(window, root).show(WindowInsetsCompat.Type.systemBars())
        ViewCompat.requestApplyInsets(root)
        focusInput()
    }

    private fun focusInput() {
        val view = web ?: return
        if (fullscreen != null || youtube != null) return
        view.requestFocus()
        if (ready) view.evaluateJavascript("document.querySelector('textarea')?.focus({preventScroll:true})", null)
    }

    // Expose only a relative playback level to the local document. No recording,
    // global settings observer or background polling is required.
    private fun updateOutputVolume() {
        val view = web ?: return
        if (view.url != policy.entry) return
        val audio = getSystemService(AudioManager::class.java) ?: return
        val music = AudioManager.STREAM_MUSIC
        val max = audio.getStreamMaxVolume(music).coerceAtLeast(1)
        val value = if (audio.isStreamMute(music)) 0 else audio.getStreamVolume(music).coerceIn(0, max)
        view.evaluateJavascript("""
            document.documentElement.dataset.bluefinOutput = String($value / $max)
            document.querySelectorAll('video').forEach(v => v.dispatchEvent(new Event('volumechange')))
        """.trimIndent(), null)
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val view = web
        if (!ready || view == null || fullscreen != null || youtube != null || musicAssistant != null) return super.dispatchKeyEvent(event)
        if (event.keyCode == KeyEvent.KEYCODE_VOLUME_UP || event.keyCode == KeyEvent.KEYCODE_VOLUME_DOWN ||
            event.keyCode == KeyEvent.KEYCODE_VOLUME_MUTE) {
            val handled = super.dispatchKeyEvent(event)
            view.post { updateOutputVolume() }
            return handled
        }
        // A and B remain Enter and Back. A console also needs two independent
        // action buttons and Select. Never type these shortcuts into other views.
        val shortcut = gpuiGameShortcut(event.keyCode)
        if (shortcut != null && event.action in KeyEvent.ACTION_DOWN..KeyEvent.ACTION_UP) {
            if (event.repeatCount == 0) {
                val type = if (event.action == KeyEvent.ACTION_DOWN) "keydown" else "keyup"
                view.evaluateJavascript("""
                    if (window.bluefinPlayingGame === true) {
                      document.querySelector('textarea')?.dispatchEvent(new KeyboardEvent('$type', {
                        key:'${shortcut.first}',code:'${shortcut.second}',bubbles:true,cancelable:true
                      }))
                    }
                """.trimIndent(), null)
            }
            return true
        }
        val code = gpuiRemoteKey(event.keyCode) ?: return super.dispatchKeyEvent(event)
        if (event.action == KeyEvent.ACTION_DOWN) {
            exitUntil = 0L
            focusInput()
        }
        // Keep actual Android key events for browser user activation, modifiers,
        // repeats and IME. In particular, map D-pad center to the DOM Enter key.
        val key = if (code == event.keyCode) event else KeyEvent(event.downTime, event.eventTime, event.action,
            code, event.repeatCount, event.metaState, event.deviceId, 0, event.flags, event.source)
        view.dispatchKeyEvent(key)
        return true
    }

    private fun back() {
        if (musicAssistant != null) { closeMusicAssistant();return }
        if (youtube != null) { closeYouTube(); return }
        if (fullscreen != null) { hideFullscreen(); return }
        val now = SystemClock.elapsedRealtime()
        val view = web
        if (!ready || view == null || now < exitUntil) { finish(); return }
        view.evaluateJavascript(ESCAPE) { game ->
            if (web === view && !isFinishing && game != "true") {
                exitUntil = now + 2500
                message("Press Back again for Android features")
            }
        }
    }

    override fun onStart() {
        super.onStart()
        if (isFinishing) return
        lease = foregroundVideoReaders.register { finish() }
        if (lease == null) unavailable()
    }

    override fun onResume() {
        super.onResume()
        if (youtube != null || musicAssistant != null) return
        web?.onResume()
        updateOutputVolume()
        focusInput()
    }

    override fun onPause() {
        if(levelExport==null)games?.cancel()
        web?.evaluateJavascript("document.querySelectorAll('video,audio').forEach(m=>m.pause())", null)
        web?.onPause()
        super.onPause()
    }

    override fun onStop() {
        // Keep the native MA form while its isolated provider Activity is open.
        closeYouTube()
        hideFullscreen()
        foregroundVideoReaders.finished(lease)
        lease = null
        super.onStop()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        web?.setBackgroundColor(getColor(R.color.bluefin_icon_background))
        // GPUI observes canvas size and the WebView's system appearance.
        ViewCompat.requestApplyInsets(root)
    }

    private fun destroyWebView() {
        games?.cancel();games=null
        levelExport?.second?.invoke(false);levelExport=null
        val view = web ?: return
        web = null
        gameFiles?.onReceiveValue(null)
        gameFiles = null
        musicFiles?.onReceiveValue(null)
        musicFiles = null
        closeMusicAssistant()
        closeYouTube()
        reads.values.toList().forEach { it.cancel() }
        reads.clear()
        highlights?.cancel()
        connectPort?.close()
        connectPort = null
        hideFullscreen()
        root.removeView(view)
        view.destroy()
    }

    override fun onDestroy() {
        destroyWebView()
        super.onDestroy()
    }

    private fun message(text: String) = Toast.makeText(this, text, Toast.LENGTH_SHORT).show()
    private fun unavailable() {
        if (isFinishing) return
        message("Bluefin GPUI couldn't start. Using the Android app.")
        finish()
    }

    private companion object {
        const val STARTUP = """(() => {
          if (!window.isSecureContext || !window.WebAssembly ||
              document.querySelector('#status')?.textContent.includes('could not start') ||
              document.querySelector('body > p')?.textContent.includes('Failed to initialize browser graphics')) return -1
          return document.querySelector('body > canvas') && document.querySelector('body > textarea') ? 1 : 0
        })()"""
        const val ESCAPE = """(() => {
          const game = window.bluefinPlayingGame === true
          const input = document.querySelector('textarea')
          for (const type of ['keydown','keyup'])
            input?.dispatchEvent(new KeyboardEvent(type, {key:'Escape',code:'Escape',bubbles:true,cancelable:true}))
          return game
        })()"""
    }
}

private fun denied() = WebResourceResponse("text/plain", "UTF-8", 403, "Forbidden", emptyMap(), null)

// Worker registration and updates can bypass WebViewClient. Serve the packaged
// script through both paths, without retaining an Activity in the global client.
private class GpuiWorker(private val assets: AssetManager, private val policy: GpuiWebPolicy) : ServiceWorkerClient() {
    override fun shouldInterceptRequest(request: WebResourceRequest): WebResourceResponse? =
        when (policy.workerRoute(request.url.toString(), request.method)) {
            GpuiRoute.WORKER -> workerScript(assets)
            null -> null
            else -> denied()
        }
}

// Client-local media routes can be handled by the worker. Never let an
// arbitrary upstream receive a signed-in library header from this host.
private fun workerScript(assets: AssetManager): WebResourceResponse = try {
    WebResourceResponse("text/javascript", "UTF-8", 200, "OK", mapOf(
        "Cache-Control" to "no-store", "X-Content-Type-Options" to "nosniff",
        "Service-Worker-Allowed" to "/gpui/", "Content-Security-Policy" to "default-src 'none'; connect-src 'none'"
    ), assets.open("gpui/media-worker.js"))
} catch (_: IOException) { denied() }

// Match game-controls.js. GPUI validates the selected bytes before running them.
internal fun gpuiGameFile(name: String?, size: Long): Boolean {
    if (name == null || name.length !in 4..255 || name.lastIndexOf('.') <= 0 ||
        name.any { it == '/' || it == '\\' || it.isISOControl() }) return false
    return when (name.substringAfterLast('.').lowercase()) {
        "ch8", "sc8", "sch8" -> size in 2L..3584L
        "nes" -> size in 16400L..2097168L
        "sms", "gg", "sg", "sg1000", "pce" -> size in 2L..4194304L
        "gb", "gbc" -> size in 32768L..8388608L && size.countOneBits() == 1
        "bluefin-level" -> size in 2L..4096L
        else -> false
    }
}

internal fun gpuiGameShortcut(key: Int): Pair<String, String>? = when (key) {
    KeyEvent.KEYCODE_BUTTON_X -> "x" to "KeyX"
    KeyEvent.KEYCODE_BUTTON_Y -> "z" to "KeyZ"
    KeyEvent.KEYCODE_BUTTON_SELECT -> " " to "Space"
    else -> null
}

internal fun gpuiRemoteKey(key: Int): Int? = when (key) {
    KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_BUTTON_A -> KeyEvent.KEYCODE_ENTER
    KeyEvent.KEYCODE_BUTTON_B, KeyEvent.KEYCODE_BUTTON_START -> KeyEvent.KEYCODE_ESCAPE
    KeyEvent.KEYCODE_MENU -> KeyEvent.KEYCODE_TAB
    KeyEvent.KEYCODE_SEARCH -> KeyEvent.KEYCODE_SLASH
    KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_DPAD_UP,
    KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_TAB -> key
    else -> null
}
