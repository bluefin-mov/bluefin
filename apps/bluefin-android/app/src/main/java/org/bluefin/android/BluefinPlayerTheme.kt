package org.bluefin.android

import android.content.res.ColorStateList
import android.graphics.Color
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.TextView
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
    val background = context.getColor(R.color.bluefin_icon_background)
    val foreground = Color.rgb(245, 247, 252)
    val periwinkle = Color.rgb(128, 136, 165)
    val reduced = playerOpaqueControls(context)
    val glass = Color.argb(if (reduced) 255 else 214, 28, 41, 59)
    setBackgroundColor(background)
    setShutterBackgroundColor(background)
    val tint = ColorStateList.valueOf(foreground)
    // Precompose the logo tint over slate for buttons that can float outside
    // the bottom bar. White icons keep their contrast over white video too.
    val selection = androidx.core.graphics.ColorUtils.compositeColors(Color.argb(163, 128, 136, 165), Color.rgb(28, 41, 59))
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
        if (view is TextView) view.setTextColor(foreground)
        if (view is ImageView) {
            view.imageTintList = tint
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


internal val PlayerGlass = androidx.compose.ui.graphics.Color(0xD61C293B)
internal val PlayerWhite = androidx.compose.ui.graphics.Color(0xFFF5F7FC)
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
            .background(if (focused) { if (opaque) androidx.compose.ui.graphics.Color(0xFF5C667F) else PlayerPeriwinkle.copy(alpha = .62f) }
                else androidx.compose.ui.graphics.Color.Transparent, shape)
            .border(1.dp, if (focused) PlayerPeriwinkle.copy(alpha = .78f) else androidx.compose.ui.graphics.Color.Transparent, shape),
        colors = androidx.compose.material3.ButtonDefaults.textButtonColors(contentColor = PlayerWhite,
            disabledContentColor = PlayerWhite.copy(alpha = .4f)), content = content,
    )
}
