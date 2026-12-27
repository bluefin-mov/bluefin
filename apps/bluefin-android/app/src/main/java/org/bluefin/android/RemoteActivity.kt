package org.bluefin.android

import android.annotation.SuppressLint
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.text.InputType
import android.view.View
import android.view.WindowManager
import android.webkit.*
import android.widget.*
import androidx.activity.ComponentActivity
import androidx.activity.addCallback
import java.net.URI

// No imported profiles, intent payloads, redirects, credentials or arbitrary paths.
internal fun remoteDestination(text: String): URI? {
    if (text.length !in 1..512 || !text.startsWith("https://")) return null
    val input = runCatching { URI(text) }.getOrNull() ?: return null
    val host = input.host ?: return null
    if (input.userInfo != null || input.rawFragment != null || input.port == 0 || input.port > 65535 ||
        host.endsWith(".") || host.equals("appassets.androidplatform.net", true) ||
        input.rawAuthority != host + (if (input.port == -1) "" else ":" + input.port)) return null
    // WebView folds case, omits the default port and interprets abbreviated
    // or octal IPv4 addresses. Only approve unambiguous numeric addresses.
    if (host.startsWith("[")) {
        if ('%' in host) return null
    } else {
        val labels = host.split('.')
        if (host.length > 253 || labels.any { it.length !in 1..63 || it.startsWith('-') || it.endsWith('-') }) return null
        if (labels.last().matches(Regex("(?i)([0-9]+|0x[0-9a-f]*)")) &&
            (labels.size != 4 || labels.any { it.toUByteOrNull()?.toString() != it })) return null
    }
    val authority = host.lowercase() + if (input.port == -1 || input.port == 443) "" else ":" + input.port
    val url = URI("https://" + authority + input.rawPath + (input.rawQuery?.let { "?$it" } ?: ""))
    if (url.rawPath == "/remote.html" && url.rawQuery == null) return url
    if (url.rawPath != "/stream.html") return null
    val ids = Regex("""hostId=(0|[1-9]\d{0,9})&appId=(0|[1-9]\d{0,9})""").matchEntire(url.rawQuery ?: "") ?: return null
    return url.takeIf { ids.groupValues.drop(1).all { it.toUIntOrNull() != null } }
}

/** Isolated system decoder and input surface. It never receives the packaged page's
 * library port, file chooser, media permissions or native navigation handlers. */
class RemoteActivity : ComponentActivity() {
    private var surface: WebView? = null
    private val dp get() = resources.displayMetrics.density
    private fun label(text: String, size: Float = 16f) = TextView(this).apply {
        this.text = text
        textSize = size
        setTextColor(Color.WHITE)
        setPadding(0, (10 * dp).toInt(), 0, (10 * dp).toInt())
    }
    private fun column() = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setBackgroundColor(Color.rgb(7, 24, 40))
        fitsSystemWindows = true
    }
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        onBackPressedDispatcher.addCallback(this) { disconnect(); finish() }
        if (Build.VERSION.SDK_INT < 28) {
            setContentView(label("Remote requires Android 9 or later for separate browser storage."))
            return
        }
        setup()
    }
    private fun setup(issue: String? = null) {
        val form = column()
        val pad = (24 * dp).toInt()
        form.setPadding(pad, pad, pad, pad)
        form.addView(label("Remote", 25f))
        if (issue != null) form.addView(label(issue))
        form.addView(label("Use your own computer and a trusted viewer. Only transmit content you have permission to share. Respect service terms and capture restrictions."))
        val address = EditText(this).apply {
            hint = "https://desktop.example.org/remote.html"
            setHintTextColor(Color.LTGRAY)
            setTextColor(Color.WHITE)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
            isSingleLine = true
            isSaveEnabled = false
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
        }
        form.addView(address)
        form.addView(label("For Moonlight Web, paste the complete Desktop stream link. The gateway handles sign-in and input. Disconnecting leaves the remote computer signed in."))
        form.addView(Button(this).apply {
            text = "Review connection"
            setOnClickListener {
                val url = remoteDestination(address.text.toString().trim())
                if (url == null) {
                    address.error = "Use HTTPS with /remote.html or /stream.html?hostId=1&appId=2"
                } else {
                    val mapping = url.query?.let { "Desktop " + it.replace("&", ", ") }
                        ?: "Bluefin screen viewer"
                    android.app.AlertDialog.Builder(this@RemoteActivity)
                        .setTitle("Connect to this computer?")
                        .setMessage("${url.rawAuthority}\n$mapping\n\nVerify the address and mapping before entering credentials. This site can receive your keyboard and pointer input.")
                        .setNegativeButton("Cancel", null)
                        .setPositiveButton("Connect") { _, _ -> if (!isFinishing && lifecycle.currentState.isAtLeast(androidx.lifecycle.Lifecycle.State.RESUMED)) open(url) }
                        .show()
                }
            }
        })
        form.addView(Button(this).apply { text = "Done"; setOnClickListener { finish() } })
        setContentView(ScrollView(this).apply { addView(form); isFillViewport = true })
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun open(url: URI) {
        if (surface != null) return
        val panel = column()
        val top = LinearLayout(this)
        top.addView(label(url.rawAuthority), LinearLayout.LayoutParams(0, -2, 1f))
        top.addView(Button(this).apply { text = "Disconnect"; setOnClickListener { disconnect(); finish() } })
        panel.addView(top)
        val web = WebView(this)
        surface = web
        web.setBackgroundColor(Color.BLACK)
        web.isSaveEnabled = false
        web.importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
        web.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            mediaPlaybackRequiresUserGesture = false
            allowFileAccess = false
            allowContentAccess = false
            cacheMode = WebSettings.LOAD_NO_CACHE
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            setSupportMultipleWindows(true)
        }
        CookieManager.getInstance().setAcceptThirdPartyCookies(web, false)
        web.webChromeClient = object : WebChromeClient() {
            override fun onPermissionRequest(request: PermissionRequest) = request.deny()
        }
        web.webViewClient = object : WebViewClient() {
            private fun failed(view: WebView) {
                if (surface !== view || isFinishing) return
                disconnect()
                setup("Could not open the desktop. Check the address, network and HTTPS certificate.")
            }
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) =
                !request.isForMainFrame || request.url.toString() != url.toString()
            override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
                val target = request.url
                if (target.scheme == "https" && target.encodedAuthority == url.rawAuthority &&
                    (!request.isForMainFrame || target.toString() == url.toString())) return null
                return WebResourceResponse("text/plain", "UTF-8", 403, "Blocked", emptyMap(), null)
            }
            override fun onPageStarted(view: WebView, location: String?, icon: android.graphics.Bitmap?) {
                if (location != url.toString()) failed(view)
            }
            override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
                if (request.isForMainFrame) failed(view)
            }
            override fun onReceivedHttpError(view: WebView, request: WebResourceRequest, errorResponse: WebResourceResponse) {
                if (request.isForMainFrame) failed(view)
            }
            override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
                if (surface === view) {
                    disconnect(rendererGone = true)
                    if (!isFinishing) setup("The desktop closed. Review the connection to try again.")
                }
                return true
            }
        }
        web.setDownloadListener { _, _, _, _, _ -> }
        panel.addView(web, LinearLayout.LayoutParams(-1, 0, 1f))
        setContentView(panel)
        web.keepScreenOn = true
        // This process uses its own data directory. Clear any session left by
        // a killed process before an approved page can authenticate.
        WebStorage.getInstance().deleteAllData()
        CookieManager.getInstance().removeAllCookies {
            if (surface === web && !isFinishing) {
                web.loadUrl(url.toString())
                web.requestFocus()
            }
        }
    }
    private fun disconnect(rendererGone: Boolean = false) {
        val web = surface ?: return
        surface = null
        (web.parent as? android.view.ViewGroup)?.removeView(web)
        if (!rendererGone) web.stopLoading()
        web.destroy()
        CookieManager.getInstance().removeAllCookies(null)
        WebStorage.getInstance().deleteAllData()
    }
    override fun onStop() {
        if (surface != null) { disconnect(); finish() }
        super.onStop()
    }
    override fun onDestroy() { disconnect(); super.onDestroy() }
}
