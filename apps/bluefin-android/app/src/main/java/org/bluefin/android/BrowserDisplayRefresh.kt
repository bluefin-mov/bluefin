package org.bluefin.android

import android.content.Context
import android.hardware.display.DisplayManager
import android.os.Handler
import android.os.Looper
import android.view.View
import androidx.activity.ComponentActivity
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner

/** A foreground window hint, without a mode switch or a persistent system setting. */
internal class BrowserDisplayRefresh(private val activity: ComponentActivity) :
    DefaultLifecycleObserver, DisplayManager.DisplayListener, View.OnAttachStateChangeListener {
    private val displays = activity.getSystemService(Context.DISPLAY_SERVICE) as DisplayManager
    private var active = false
    private var previous = 0f
    private var requested: Float? = null

    fun attach() { activity.lifecycle.addObserver(this) }

    override fun onResume(owner: LifecycleOwner) {
        active = true
        previous = activity.window.attributes.preferredRefreshRate
        displays.registerDisplayListener(this, Handler(Looper.getMainLooper()))
        activity.window.decorView.addOnAttachStateChangeListener(this)
        update()
    }

    override fun onPause(owner: LifecycleOwner) {
        active = false
        displays.unregisterDisplayListener(this)
        activity.window.decorView.removeOnAttachStateChangeListener(this)
        val attributes = activity.window.attributes
        // Do not replace a newer preference made by another window owner.
        if (requested != null && attributes.preferredRefreshRate == requested) {
            attributes.preferredRefreshRate = previous
            activity.window.attributes = attributes
        }
        requested = null
    }

    private fun update() {
        if (!active) return
        val display = activity.window.decorView.display ?: return
        val current = display.mode
        val rate = browserRefreshRate(current.physicalWidth, current.physicalHeight,
            display.supportedModes.map { DisplayRefreshMode(it.physicalWidth, it.physicalHeight, it.refreshRate) })
        val attributes = activity.window.attributes
        if (attributes.preferredDisplayModeId != 0) return
        requested = rate
        if (attributes.preferredRefreshRate != rate) {
            // A refresh-only hint preserves resolution and allows Android to
            // arbitrate video surfaces, battery saver and thermal constraints.
            attributes.preferredRefreshRate = rate
            activity.window.attributes = attributes
        }
    }

    override fun onDisplayChanged(displayId: Int) { update() }
    override fun onDisplayAdded(displayId: Int) { update() }
    override fun onDisplayRemoved(displayId: Int) { update() }
    override fun onViewAttachedToWindow(view: View) { update() }
    override fun onViewDetachedFromWindow(view: View) = Unit
}
