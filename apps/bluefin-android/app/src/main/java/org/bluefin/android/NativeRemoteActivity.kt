package org.bluefin.android

import android.graphics.Color
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import android.widget.Button
import android.widget.CheckBox
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.addCallback
import androidx.credentials.exceptions.GetCredentialCancellationException
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** Main process only. No intent fields, browser results or saved credentials. */
class NativeRemoteActivity : ComponentActivity() {
    private var attempt: Job? = null
    private var surface: NativeRemoteSurface? = null
    private var bound = false
    private val links get() = BluefinRuntime.core(this).deviceLinks
    private val pad get() = (16 * resources.displayMetrics.density).toInt()

    private fun panel() = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        fitsSystemWindows = true
        setBackgroundColor(Color.rgb(7, 24, 40))
    }
    private fun label(message: String) = TextView(this).apply {
        text = message
        textSize = 16f
        setTextColor(Color.WHITE)
        setPadding(pad, pad, pad, pad)
        accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
    }
    private fun action(title: String, run: () -> Unit) = Button(this).apply {
        text = title
        isAllCaps = false
        setOnClickListener { if (isAttachedToWindow && hasWindowFocus() && !isFinishing) run() }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        onBackPressedDispatcher.addCallback(this) { leave() }
        choose()
    }

    private fun choose(message: String? = null) {
        val list = panel()
        list.addView(label("View a linked screen").apply { textSize = 24f })
        if (message != null) list.addView(label(message))
        val status = label("Checking linked devices…")
        list.addView(status)
        val back = action("Back to Remote", ::leave)
        list.addView(back)
        setContentView(ScrollView(this).apply { addView(list); isFillViewport = true })
        back.requestFocus()
        lifecycleScope.launch {
            try {
                check(NativeCore.available)
                val targets = links.remoteTargets()
                status.text = if (targets.isEmpty()) {
                    "Link a computer in Bluefin Connect and resume device connections to view its screen."
                } else {
                    "Start sharing on the computer, then select it here. Use the same personal passkey on both devices. View only, without sound."
                }
                val saved = CheckBox(this@NativeRemoteActivity).apply {
                    text = "Connect to a saved Mac share"
                    setTextColor(Color.WHITE)
                }
                if (targets.isNotEmpty()) list.addView(saved, list.childCount - 1)
                for (target in targets) {
                    list.addView(action("View · ${target.peer.label}") {
                        if (attempt == null) connect(target, saved.isChecked)
                    }, list.childCount - 1)
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                status.text = "Couldn’t open your protected device links. Check Bluefin Connect."
            }
        }
    }

    private fun connect(target: NativeRemoteTarget, saved: Boolean) {
        val canvas = NativeRemoteSurface(this)
        surface = canvas
        val screen = panel()
        val top = LinearLayout(this).apply { gravity = Gravity.CENTER_VERTICAL }
        val status = label("Verify your personal passkey…")
        val stop = action("Disconnect", ::leave)
        top.addView(status, LinearLayout.LayoutParams(0, -2, 1f))
        top.addView(stop)
        screen.addView(top)
        val frame = FrameLayout(this).apply { setBackgroundColor(Color.BLACK); addView(canvas) }
        screen.addView(frame, LinearLayout.LayoutParams(-1, 0, 1f))
        setContentView(screen)
        stop.requestFocus()
        var ratio = 0f
        fun fit() {
            if (ratio <= 0 || frame.width <= 0 || frame.height <= 0) return
            val w = minOf(frame.width, (frame.height * ratio).toInt()).coerceAtLeast(1)
            canvas.layoutParams = FrameLayout.LayoutParams(w, (w / ratio).toInt().coerceAtLeast(1), Gravity.CENTER)
        }
        frame.addOnLayoutChangeListener { _, l, t, r, b, oldL, oldT, oldR, oldB ->
            if (r - l != oldR - oldL || b - t != oldB - oldT) fit()
        }
        attempt = lifecycleScope.launch {
            var failure = "Use a personal bluefin.mov passkey with a provider that supports PRF in this app."
            val result = try {
                val key = NativeRemotePasskey.unlock(this@NativeRemoteActivity)
                try {
                    // The system credential sheet briefly owns focus. Wait for
                    // its dismissal, never rebind a previously started call.
                    val ready = withTimeoutOrNull(5_000) {
                        while (!lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) ||
                            !canvas.hasWindowFocus() || !canvas.holder.surface.isValid) delay(30)
                        true
                    }
                    failure = "Couldn’t view the screen. Check sharing, the linked device and the personal passkey."
                    check(ready == true && !isFinishing && surface === canvas)
                    bound = true
                    status.text = "Connecting to ${target.peer.label}…"
                    canvas.keepScreenOn = true
                    val completed = canvas.viewLinkedScreen(links, target, key, saved) { w, h ->
                        status.text = "View only · ${target.peer.label}"
                        ratio = w.toFloat() / h
                        fit()
                    }
                    if (completed) "Screen sharing ended." else failure
                } finally { key.fill(0) }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: GetCredentialCancellationException) {
                "Passkey cancelled."
            } catch (_: LinkageError) {
                "Update Bluefin to use the native viewer."
            } catch (_: Exception) {
                failure
            } finally {
                bound = false
                canvas.keepScreenOn = false
                canvas.unbind()
                surface = null
                attempt = null
            }
            if (!isFinishing && !isDestroyed) choose(result)
        }
    }

    private fun leave() {
        surface?.unbind()
        attempt?.cancel()
        finish()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (bound && !hasFocus) leave()
    }

    override fun onPause() {
        if (bound) leave()
        super.onPause()
    }

    override fun onStop() {
        if (surface != null) leave()
        super.onStop()
    }

    override fun onDestroy() {
        surface?.unbind()
        attempt?.cancel()
        super.onDestroy()
    }
}
