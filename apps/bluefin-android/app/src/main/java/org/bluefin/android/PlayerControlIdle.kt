package org.bluefin.android

import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput

/** One deadline for transport, title and menus, independent of decoder progress. */
internal object PlayerControlIdle {
    fun delayMs(visible: Boolean, menu: Boolean, held: Boolean, blocked: Boolean): Long? =
        if (!visible || held || blocked) null else if (menu) 12_000L else 4_000L
}

/** Observe input without consuming native touch, remote navigation or seeking. */
internal fun Modifier.playerActivity(guide: PlayerGuide): Modifier =
    onPreviewKeyEvent { event ->
        guide.interact(event.type == KeyEventType.KeyDown)
        false
    }.pointerInput(guide) {
        try {
            awaitPointerEventScope {
                while (true) {
                    val event = awaitPointerEvent(PointerEventPass.Initial)
                    guide.interact(event.changes.any { it.pressed })
                }
            }
        } finally { guide.held = false }
    }
