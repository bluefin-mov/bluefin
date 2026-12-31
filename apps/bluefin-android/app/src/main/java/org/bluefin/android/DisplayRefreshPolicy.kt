package org.bluefin.android

internal data class DisplayRefreshMode(val width: Int, val height: Int, val refreshRate: Float)

/** Keep the current pixel dimensions and accept the best refresh rate the display advertises. */
internal fun browserRefreshRate(width: Int, height: Int, modes: List<DisplayRefreshMode>): Float =
    modes.asSequence()
        .filter { it.width == width && it.height == height && it.refreshRate.isFinite() && it.refreshRate > 0f }
        .map { it.refreshRate }
        .maxOrNull() ?: 0f
