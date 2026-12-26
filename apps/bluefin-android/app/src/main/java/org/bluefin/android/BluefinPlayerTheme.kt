package org.bluefin.android

import android.graphics.Color
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.TextView
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import android.graphics.Canvas
import android.graphics.ColorFilter
import android.graphics.PixelFormat
import android.graphics.PorterDuff
import android.graphics.PorterDuffColorFilter
import android.graphics.Rect
import android.graphics.drawable.Drawable
import androidx.compose.material3.LocalTextStyle
import androidx.compose.runtime.CompositionLocalProvider
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.StateListDrawable
import android.os.Build
import android.content.Context
import androidx.compose.ui.platform.LocalContext
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.unit.dp
import androidx.media3.ui.DefaultTimeBar
import androidx.media3.ui.PlayerControlView
import androidx.media3.ui.PlayerView

/** Theme only the native controls; video frames, artwork and subtitle accessibility settings stay media-owned. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
internal fun PlayerView.applyBluefinPlayerColors() {
    // Media3 can replace play/pause icons without a Compose update. The
    // pre-draw observer checks cached weak references, never the view tree.
    val rimObserver = playerRimObservers.getOrPut(this) {
        val observer = PlayerIconObserver()
        addOnAttachStateChangeListener(object : View.OnAttachStateChangeListener {
            override fun onViewAttachedToWindow(view: View) { view.viewTreeObserver.addOnPreDrawListener(observer) }
            override fun onViewDetachedFromWindow(view: View) {
                if (view.viewTreeObserver.isAlive) view.viewTreeObserver.removeOnPreDrawListener(observer)
            }
        })
        if (isAttachedToWindow) viewTreeObserver.addOnPreDrawListener(observer)
        observer
    }
    val background = context.getColor(R.color.bluefin_icon_background)
    val foreground = Color.WHITE
    val periwinkle = Color.rgb(128, 136, 165)
    val reduced = playerOpaqueControls(context)
    val glass = Color.argb(if (reduced) 255 else 163, 4, 8, 16)
    setBackgroundColor(background)
    setShutterBackgroundColor(background)
    val selection = if (reduced) Color.rgb(79, 87, 109) else Color.argb(107, 128, 136, 165)
    fun focusBackground() = StateListDrawable().apply {
        for (state in intArrayOf(android.R.attr.state_focused, android.R.attr.state_pressed, android.R.attr.state_selected)) {
            addState(intArrayOf(state), GradientDrawable().apply {
                setColor(selection); cornerRadius = 14 * context.resources.displayMetrics.density
                setStroke(1, periwinkle)
            })
        }
        addState(intArrayOf(), android.graphics.drawable.ColorDrawable(Color.TRANSPARENT))
    }
    fun name(view: View) = runCatching { view.resources.getResourceEntryName(view.id) }.getOrDefault("")
    fun colorControl(view: View) {
        val id = name(view)
        if (id in setOf("exo_bottom_bar", "exo_extra_controls_scroll_view")) view.setBackgroundColor(glass)
        if (id == "exo_controls_background") view.setBackgroundColor(Color.TRANSPARENT)
        if (view is TextView) {
            view.setTextColor(foreground)
            view.setShadowLayer(2 * context.resources.displayMetrics.density, 0f, context.resources.displayMetrics.density, Color.BLACK)
        }
        if (view is ImageView) {
            // The icon itself gets a fine silhouette rim. Its unfocused
            // background stays fully transparent, including center controls.
            rimObserver.watch(view)
            rimPlayerIcon(view)
            if (view.isClickable || view.isFocusable) view.background = focusBackground()
        }
        if (view is DefaultTimeBar) {
            view.setPlayedColor(periwinkle); view.setScrubberColor(periwinkle)
            view.setBufferedColor(Color.argb(155, 245, 247, 252)); view.setUnplayedColor(Color.argb(64, 245, 247, 252))
            view.setAdMarkerColor(periwinkle); view.setPlayedAdMarkerColor(periwinkle)
        }
        if (view is ViewGroup) for (index in 0 until view.childCount) colorControl(view.getChildAt(index))
    }
    fun findControls(view: View) {
        if (view is PlayerControlView) colorControl(view)
        else if (view is ViewGroup) for (index in 0 until view.childCount) findControls(view.getChildAt(index))
    }
    findControls(this)
}


private val playerRimObservers = java.util.WeakHashMap<PlayerView, PlayerIconObserver>()

private class PlayerIconObserver : android.view.ViewTreeObserver.OnPreDrawListener {
    private val icons = mutableListOf<java.lang.ref.WeakReference<ImageView>>()
    fun watch(view: ImageView) {
        if (icons.none { it.get() === view }) icons.add(java.lang.ref.WeakReference(view))
    }
    override fun onPreDraw(): Boolean {
        var index = 0
        while (index < icons.size) {
            val view = icons[index].get()
            if (view == null) icons.removeAt(index) else { rimPlayerIcon(view); index++ }
        }
        return true
    }
}

private fun rimPlayerIcon(view: ImageView) {
    val source = view.drawable ?: return
    if (source is PlayerIconRim) return
    // No tint writes, allocations, or source mutations on unchanged frames.
    if (view.imageTintList != null) view.imageTintList = null
    val rim = PlayerIconRim(source.mutate(), view.resources.displayMetrics.density)
    view.setImageDrawable(rim)
    // Replacing the old drawable clears its callback; reconnect afterward.
    rim.attach()
}

/** A one-pixel dark silhouette keeps white Media3 icons visible on white
 * pictures without painting a block under an unfocused transport control. */
private class PlayerIconRim(private val source: Drawable, density: Float) : Drawable(), Drawable.Callback {
    private val rim = density.coerceIn(1f, 2f)
    private val offsets = floatArrayOf(-rim, 0f, rim, 0f, 0f, -rim, 0f, rim)
    private val dark = PorterDuffColorFilter(Color.argb(235, 0, 0, 0), PorterDuff.Mode.SRC_IN)
    private val white = PorterDuffColorFilter(Color.WHITE, PorterDuff.Mode.SRC_IN)
    private var drawing = false
    private var externalFilter: ColorFilter? = null
    fun attach() { source.callback = this }
    override fun getIntrinsicWidth() = source.intrinsicWidth
    override fun getIntrinsicHeight() = source.intrinsicHeight
    override fun onBoundsChange(bounds: Rect) { source.bounds = bounds }
    override fun isStateful() = source.isStateful
    override fun onStateChange(state: IntArray) = source.setState(state)
    override fun onLevelChange(level: Int) = source.setLevel(level)
    override fun onLayoutDirectionChanged(layoutDirection: Int) = source.setLayoutDirection(layoutDirection)
    override fun jumpToCurrentState() = source.jumpToCurrentState()
    override fun setVisible(visible: Boolean, restart: Boolean): Boolean {
        val changed = super.setVisible(visible, restart)
        return source.setVisible(visible, restart) || changed
    }
    override fun setAlpha(alpha: Int) { source.alpha = alpha }
    override fun setColorFilter(filter: ColorFilter?) { externalFilter = filter; invalidateSelf() }
    @Deprecated("Drawable opacity is no longer used")
    override fun getOpacity() = PixelFormat.TRANSLUCENT
    override fun draw(canvas: Canvas) {
        drawing = true
        try {
            source.colorFilter = dark
            for (index in offsets.indices step 2) {
                val save = canvas.save(); canvas.translate(offsets[index], offsets[index + 1]); source.draw(canvas); canvas.restoreToCount(save)
            }
            source.colorFilter = externalFilter ?: white
            source.draw(canvas)
        } finally { drawing = false }
    }
    override fun invalidateDrawable(who: Drawable) { if (!drawing) invalidateSelf() }
    override fun scheduleDrawable(who: Drawable, what: Runnable, whenMillis: Long) = scheduleSelf(what, whenMillis)
    override fun unscheduleDrawable(who: Drawable, what: Runnable) = unscheduleSelf(what)
}

internal val PlayerTextShadow = androidx.compose.ui.graphics.Shadow(
    color = androidx.compose.ui.graphics.Color.Black.copy(alpha = .94f),
    offset = androidx.compose.ui.geometry.Offset(0f, 1f), blurRadius = 2.5f)

internal val PlayerGlass = androidx.compose.ui.graphics.Color(0xA3040810)
internal val PlayerWhite = androidx.compose.ui.graphics.Color(0xFFFFFFFF)
internal val PlayerPeriwinkle = androidx.compose.ui.graphics.Color(0xFF8088A5)

internal fun playerOpaqueControls(context: Context): Boolean =
    (Build.VERSION.SDK_INT >= 34 && (context.getSystemService(android.app.UiModeManager::class.java)?.contrast ?: 0f) > 0f) ||
    (Build.VERSION.SDK_INT >= 36 && context.getSystemService(android.view.accessibility.AccessibilityManager::class.java)?.isHighContrastTextEnabled == true)

@androidx.compose.runtime.Composable
internal fun playerGlassColor(): androidx.compose.ui.graphics.Color =
    if (playerOpaqueControls(LocalContext.current)) PlayerGlass.copy(alpha = 1f) else PlayerGlass

@androidx.compose.runtime.Composable
internal fun PlayerMenuButton(
    onClick: () -> Unit,
    modifier: androidx.compose.ui.Modifier = androidx.compose.ui.Modifier,
    enabled: Boolean = true,
    content: @androidx.compose.runtime.Composable androidx.compose.foundation.layout.RowScope.() -> Unit,
) {
    val opaque = playerOpaqueControls(LocalContext.current)
    val shape = androidx.compose.foundation.shape.RoundedCornerShape(16.dp)
    var focused by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(false) }
    androidx.compose.material3.TextButton(
        onClick = onClick, enabled = enabled,
        modifier = modifier.onFocusChanged { focused = it.hasFocus }
            .background(if (focused) { if (opaque) androidx.compose.ui.graphics.Color(0xFF4F576D) else PlayerPeriwinkle.copy(alpha = .42f) }
                else androidx.compose.ui.graphics.Color.Transparent, shape)
            .border(1.dp, if (focused) PlayerPeriwinkle.copy(alpha = .78f) else androidx.compose.ui.graphics.Color.Transparent, shape),
        colors = androidx.compose.material3.ButtonDefaults.textButtonColors(contentColor = PlayerWhite,
            disabledContentColor = PlayerWhite.copy(alpha = .4f)), content = {
            CompositionLocalProvider(LocalTextStyle provides LocalTextStyle.current.copy(shadow = PlayerTextShadow)) {
                content()
            }
        },
    )
}
