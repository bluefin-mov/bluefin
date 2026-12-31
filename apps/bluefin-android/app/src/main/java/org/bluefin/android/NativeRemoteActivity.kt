package org.bluefin.android

import android.graphics.Color
import android.hardware.input.InputManager
import android.os.Bundle
import android.view.Gravity
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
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
    private var input: NativeRemoteInput? = null
    private var mapController = false
    private val devices = object : InputManager.InputDeviceListener {
        override fun onInputDeviceAdded(deviceId: Int) = Unit
        override fun onInputDeviceRemoved(deviceId: Int) { input?.removeDevice(deviceId) }
        override fun onInputDeviceChanged(deviceId: Int) { input?.removeDevice(deviceId) }
    }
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
        BrowserDisplayRefresh(this).attach()
        getSystemService(InputManager::class.java)?.registerInputDeviceListener(devices, null)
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
                    "Start sharing on the computer, then select it here. Use the same personal passkey on both devices. Choose keyboard and mouse or sound below. The computer must also allow each service."
                }
                val saved = CheckBox(this@NativeRemoteActivity).apply {
                    text = "Connect to a saved Mac share"
                    setTextColor(Color.WHITE)
                }
                val control = CheckBox(this@NativeRemoteActivity).apply { text = "Request keyboard and mouse"; setTextColor(Color.WHITE) }
                val gamepad = CheckBox(this@NativeRemoteActivity).apply {
                    text = "Use gamepad as keyboard · D-pad or left stick for arrows, A for Space, B for Escape"
                    setTextColor(Color.WHITE)
                    isEnabled = false
                }
                control.setOnCheckedChangeListener { _, checked ->
                    gamepad.isEnabled = checked
                    if (!checked) gamepad.isChecked = false
                }
                val sound = CheckBox(this@NativeRemoteActivity).apply { text = "Request computer sound"; setTextColor(Color.WHITE) }
                if (targets.isNotEmpty()) {
                    list.addView(saved, list.childCount - 1)
                    list.addView(control, list.childCount - 1)
                    list.addView(gamepad, list.childCount - 1)
                    list.addView(sound, list.childCount - 1)
                }
                for (target in targets) {
                    list.addView(action("View · ${target.peer.label}") {
                        if (attempt == null) {
                            mapController = control.isChecked && gamepad.isChecked
                            connect(target, saved.isChecked, (if (control.isChecked) 1 else 0) or (if (sound.isChecked) 2 else 0))
                        }
                    }, list.childCount - 1)
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                status.text = "Couldn’t open your protected device links. Check Bluefin Connect."
            }
        }
    }

    private fun connect(target: NativeRemoteTarget, saved: Boolean, requested: Int) {
        val canvas = NativeRemoteSurface(this)
        surface = canvas
        canvas.isFocusableInTouchMode = true
        canvas.setOnTouchListener { view, event ->
            val owner = input ?: return@setOnTouchListener false
            if (event.isFromSource(InputDevice.SOURCE_MOUSE)) {
                if (event.actionMasked == MotionEvent.ACTION_DOWN) view.requestFocus()
                if (!owner.motion(event.x, event.y, view.width, view.height)) return@setOnTouchListener false
                val masks = intArrayOf(MotionEvent.BUTTON_PRIMARY, MotionEvent.BUTTON_SECONDARY, MotionEvent.BUTTON_TERTIARY)
                return@setOnTouchListener masks.withIndex().all { (button, mask) -> owner.button(button, event.buttonState and mask != 0) }
            }
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> { view.requestFocus(); owner.motion(event.x, event.y, view.width, view.height) && owner.button(0, true) }
                MotionEvent.ACTION_MOVE -> owner.motion(event.x, event.y, view.width, view.height)
                MotionEvent.ACTION_UP -> owner.motion(event.x, event.y, view.width, view.height) && owner.button(0, false)
                MotionEvent.ACTION_CANCEL, MotionEvent.ACTION_POINTER_DOWN -> owner.release()
                else -> true
            }
        }
        canvas.setOnFocusChangeListener { _, focused -> if (!focused) input?.release() }
        canvas.setOnGenericMotionListener { view, event ->
            val owner = input ?: return@setOnGenericMotionListener false
            if (event.isFromSource(InputDevice.SOURCE_JOYSTICK)) {
                if (!mapController || !view.hasFocus()) return@setOnGenericMotionListener false
                if (event.actionMasked == MotionEvent.ACTION_CANCEL) {
                    return@setOnGenericMotionListener owner.removeDevice(event.deviceId)
                }
                return@setOnGenericMotionListener event.actionMasked == MotionEvent.ACTION_MOVE &&
                    owner.directions(event.deviceId, event.getAxisValue(MotionEvent.AXIS_X),
                        event.getAxisValue(MotionEvent.AXIS_Y), event.getAxisValue(MotionEvent.AXIS_HAT_X),
                        event.getAxisValue(MotionEvent.AXIS_HAT_Y))
            }
            when (event.actionMasked) {
                MotionEvent.ACTION_HOVER_MOVE -> owner.motion(event.x, event.y, view.width, view.height)
                MotionEvent.ACTION_SCROLL -> owner.wheel(event.getAxisValue(MotionEvent.AXIS_VSCROLL).toInt())
                MotionEvent.ACTION_BUTTON_PRESS, MotionEvent.ACTION_BUTTON_RELEASE -> {
                    val button = when (event.actionButton) {
                        MotionEvent.BUTTON_PRIMARY -> 0
                        MotionEvent.BUTTON_SECONDARY -> 1
                        MotionEvent.BUTTON_TERTIARY -> 2
                        else -> -1
                    }
                    button >= 0 && owner.button(button, event.actionMasked == MotionEvent.ACTION_BUTTON_PRESS)
                }
                else -> false
            }
        }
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
                    val completed = canvas.viewLinkedScreen(links, target, key, saved, requested, { input = it }) { w, h ->
                        status.text = if (input != null) "Control · ${target.peer.label}" else "Viewing · ${target.peer.label}"
                        if (ratio == 0f && input != null) canvas.requestFocus()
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
                input?.close(); input = null
                bound = false
                canvas.keepScreenOn = false
                canvas.unbind()
                surface = null
                attempt = null
            }
            if (!isFinishing && !isDestroyed) choose(result)
        }
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val control = input
        val fromPad = event.isFromSource(InputDevice.SOURCE_GAMEPAD) ||
            event.device?.supportsSource(InputDevice.SOURCE_GAMEPAD) == true
        val usage = if (!fromPad) remoteKeyUsage(event.keyCode)
            else if (mapController) remoteGamepadUsage(event.keyCode) else null
        if (control != null && usage != null && surface?.hasFocus() == true &&
            (event.action == KeyEvent.ACTION_DOWN || event.action == KeyEvent.ACTION_UP)) {
            if (event.repeatCount == 0 || event.action == KeyEvent.ACTION_UP) {
                control.key(usage, event.action == KeyEvent.ACTION_DOWN && !event.isCanceled, event.deviceId)
            }
            return true
        }
        return super.dispatchKeyEvent(event)
    }

    private fun leave() {
        input?.close(); input = null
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
        getSystemService(InputManager::class.java)?.unregisterInputDeviceListener(devices)
        input?.close(); input = null
        surface?.unbind()
        attempt?.cancel()
        super.onDestroy()
    }
}
