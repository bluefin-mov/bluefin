package org.bluefin.android

import android.content.res.ColorStateList
import android.graphics.Color
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.TextView
import androidx.compose.foundation.background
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
    val periwinkle = Color.rgb(181, 186, 244)
    val glass = Color.argb(218, 42, 53, 69)
    setBackgroundColor(background)
    setShutterBackgroundColor(background)
    val tint = ColorStateList(arrayOf(
        intArrayOf(android.R.attr.state_focused), intArrayOf(android.R.attr.state_pressed),
        intArrayOf(android.R.attr.state_selected), intArrayOf()),
        intArrayOf(periwinkle, periwinkle, periwinkle, foreground))
    fun name(view: View) = runCatching { view.resources.getResourceEntryName(view.id) }.getOrDefault("")
    fun colorControl(view: View) {
        val id = name(view)
        if (id in setOf("exo_bottom_bar", "exo_extra_controls_scroll_view")) view.setBackgroundColor(glass)
        if (id == "exo_controls_background") view.setBackgroundColor(Color.TRANSPARENT)
        if (view is TextView) view.setTextColor(if (id == "exo_position") periwinkle else foreground)
        if (view is ImageView) view.imageTintList = tint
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


internal val PlayerGlass = androidx.compose.ui.graphics.Color(0xDA2A3545)
internal val PlayerWhite = androidx.compose.ui.graphics.Color(0xFFF5F7FC)
internal val PlayerPeriwinkle = androidx.compose.ui.graphics.Color(0xFFB5BAF4)

@androidx.compose.runtime.Composable
internal fun PlayerMenuButton(
    onClick: () -> Unit,
    modifier: androidx.compose.ui.Modifier = androidx.compose.ui.Modifier,
    enabled: Boolean = true,
    content: @androidx.compose.runtime.Composable androidx.compose.foundation.layout.RowScope.() -> Unit,
) {
    var focused by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(false) }
    androidx.compose.material3.TextButton(
        onClick = onClick, enabled = enabled,
        modifier = modifier.onFocusChanged { focused = it.hasFocus }
            .background(if (focused) PlayerPeriwinkle.copy(alpha = .26f) else androidx.compose.ui.graphics.Color.Transparent,
                androidx.compose.foundation.shape.RoundedCornerShape(16.dp)),
        colors = androidx.compose.material3.ButtonDefaults.textButtonColors(contentColor = PlayerWhite,
            disabledContentColor = PlayerWhite.copy(alpha = .4f)), content = content,
    )
}
