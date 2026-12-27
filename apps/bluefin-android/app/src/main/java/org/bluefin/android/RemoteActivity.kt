package org.bluefin.android

import android.annotation.SuppressLint
import android.app.AlertDialog
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.text.InputType
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.webkit.*
import android.widget.*
import androidx.activity.ComponentActivity
import androidx.activity.addCallback
import java.lang.ref.WeakReference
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
    private val session = RemoteSession()
    private var dialog: AlertDialog? = null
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
        onBackPressedDispatcher.addCallback(this) { leave() }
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
                if (isFinishing || dialog != null || !isAttachedToWindow) return@setOnClickListener
                val review = session.review(address.text.toString())
                if (review == null) {
                    address.error = "Use HTTPS with /remote.html or /stream.html?hostId=1&appId=2"
                    return@setOnClickListener
                }
                dialog = AlertDialog.Builder(this@RemoteActivity)
                    .setTitle("Connect to this computer?")
                    .setMessage(
                        if (review.publicViewer) {
                            "bluefin.mov\nBluefin screen viewer\n\nView only. When you request a code, Bluefin checks two Connect relays at iroh.link. They can see your network address. Only share your code with a computer you trust."
                        } else {
                            "${review.url.rawAuthority}\n${review.mapping}\n\nVerify the address and mapping before entering credentials. This site can receive your keyboard and pointer input."
                        }
                    )
                    .setNegativeButton("Cancel") { _, _ -> session.cancel(review) }
                    .setPositiveButton("Connect") { _, _ ->
                        val viewer = Viewer(review)
                        if (!isFinishing && session.approve(review, address.text.toString(), viewer, hasWindowFocus())) {
                            viewer.open()
                        }
                    }
                    .setOnDismissListener {
                        session.cancel(review)
                        if (dialog === it) dialog = null
                    }
                    .create().also { prompt ->
                        prompt.window?.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
                        // A second press of the TV remote's Select button must not grant access.
                        prompt.setOnShowListener {
                            prompt.getButton(AlertDialog.BUTTON_NEGATIVE).requestFocus()
                        }
                        prompt.show()
                    }
            }
        })
        form.addView(Button(this).apply { text = "Done"; setOnClickListener { if (isAttachedToWindow) leave() } })
        setContentView(ScrollView(this).apply { addView(form); isFillViewport = true })
    }

    private inner class Viewer(private val review: RemoteSession.Review) : RemoteSession.Viewer {
        private var surface: WebView? = null

        fun open() {
            try {
                val web = WebView(this@RemoteActivity)
                surface = web
                configure(web)
            } catch (_: RuntimeException) {
                failed()
            }
        }

        private fun failed(rendererGone: Boolean = false) {
            if (!session.fail(review, rendererGone) || isFinishing) return
            setup(if (rendererGone) "The desktop closed. Review the connection to try again."
                else "Could not open the desktop. Check the address, network and HTTPS certificate.")
        }

        @SuppressLint("SetJavaScriptEnabled")
        private fun configure(web: WebView) {
            val panel = column()
            val top = LinearLayout(this@RemoteActivity)
            top.addView(label(review.url.rawAuthority), LinearLayout.LayoutParams(0, -2, 1f))
            top.addView(Button(this@RemoteActivity).apply {
                text = "Disconnect"
                setOnClickListener { if (session.disconnect(review)) finish() }
            })
            panel.addView(top)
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
                override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) =
                    !request.isForMainFrame || !session.allowsRequest(review, request.url.toString(), true)

                override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
                    if (session.allowsRequest(review, request.url.toString(), request.isForMainFrame, request.method)) return null
                    return WebResourceResponse("text/plain", "UTF-8", 403, "Blocked", emptyMap(), null)
                }

                override fun onPageStarted(view: WebView, location: String?, icon: android.graphics.Bitmap?) {
                    if (!session.allowsRequest(review, location.orEmpty(), true)) failed()
                }

                override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
                    if (request.isForMainFrame) failed()
                }

                override fun onReceivedHttpError(view: WebView, request: WebResourceRequest, errorResponse: WebResourceResponse) {
                    if (request.isForMainFrame) failed()
                }

                override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
                    failed(rendererGone = true)
                    return true
                }
            }
            web.setDownloadListener { _, _, _, _, _ -> }
            panel.addView(web, LinearLayout.LayoutParams(-1, 0, 1f))
            setContentView(panel)
            web.keepScreenOn = true
            clearBeforeLoading(review)
        }

        override fun load(url: URI) {
            val web = surface ?: return
            try {
                web.loadUrl(url.toString())
                if (surface === web) web.requestFocus()
            } catch (_: RuntimeException) {
                failed()
            }
        }

        override fun release(rendererGone: Boolean) {
            val web = surface ?: return
            surface = null
            try {
                (web.parent as? ViewGroup)?.removeView(web)
                if (!rendererGone) {
                    web.keepScreenOn = false
                    web.stopLoading()
                    web.onPause()
                }
            } finally {
                try {
                    web.destroy()
                } finally {
                    CookieManager.getInstance().removeAllCookies(null)
                    WebStorage.getInstance().deleteAllData()
                }
            }
        }
    }

    // The process has its own data directory. An outstanding platform callback
    // must not retain a cancelled viewer or its Activity while cookies clear.
    private fun clearBeforeLoading(review: RemoteSession.Review) {
        WebStorage.getInstance().deleteAllData()
        val owner = WeakReference(session)
        CookieManager.getInstance().removeAllCookies { owner.get()?.cookiesCleared(review) }
    }

    private fun dismissReview() {
        dialog?.dismiss()
        dialog = null
    }

    private fun leave() {
        session.close()
        dismissReview()
        finish()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) session.focusGained() else if (session.focusLost()) finish()
    }

    override fun onResume() {
        super.onResume()
        session.resume()
    }

    override fun onPause() {
        val wasConnected = session.pause()
        dismissReview()
        if (wasConnected) finish()
        super.onPause()
    }

    override fun onDestroy() {
        session.close()
        dismissReview()
        super.onDestroy()
    }
}
