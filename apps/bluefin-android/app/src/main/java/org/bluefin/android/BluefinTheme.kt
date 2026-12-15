package org.bluefin.android

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.ImageShader
import androidx.compose.ui.graphics.ShaderBrush
import androidx.compose.ui.graphics.TileMode
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.geometry.CornerRadius

private val Navy = Color(0xFF071828)
private val Silver = Color(0xFFA2ACB0)
private val Periwinkle = Color(0xFF8088A5)

private val LogoLight = lightColorScheme(
    primary = Periwinkle, onPrimary = Navy,
    primaryContainer = Periwinkle, onPrimaryContainer = Navy,
    secondary = Periwinkle, onSecondary = Navy,
    secondaryContainer = Periwinkle, onSecondaryContainer = Navy,
    tertiary = Periwinkle, onTertiary = Navy,
    tertiaryContainer = Periwinkle, onTertiaryContainer = Navy,
    background = Silver, onBackground = Navy,
    surface = Silver, onSurface = Navy, surfaceVariant = Silver, onSurfaceVariant = Navy,
    outline = Navy, outlineVariant = Periwinkle,
    inverseSurface = Navy, inverseOnSurface = Silver, inversePrimary = Periwinkle,
    surfaceTint = Color.Transparent, scrim = Navy,
    error = Navy, onError = Silver, errorContainer = Periwinkle, onErrorContainer = Navy,
    surfaceBright = Silver, surfaceDim = Silver,
    surfaceContainerLowest = Silver, surfaceContainerLow = Silver, surfaceContainer = Silver,
    surfaceContainerHigh = Silver, surfaceContainerHighest = Silver,
)

private val LogoDark = darkColorScheme(
    primary = Periwinkle, onPrimary = Navy,
    primaryContainer = Periwinkle, onPrimaryContainer = Navy,
    secondary = Periwinkle, onSecondary = Navy,
    secondaryContainer = Periwinkle, onSecondaryContainer = Navy,
    tertiary = Periwinkle, onTertiary = Navy,
    tertiaryContainer = Periwinkle, onTertiaryContainer = Navy,
    background = Navy, onBackground = Silver,
    surface = Navy, onSurface = Silver, surfaceVariant = Navy, onSurfaceVariant = Silver,
    outline = Silver, outlineVariant = Periwinkle,
    inverseSurface = Silver, inverseOnSurface = Navy, inversePrimary = Navy,
    surfaceTint = Color.Transparent, scrim = Navy,
    error = Periwinkle, onError = Navy, errorContainer = Periwinkle, onErrorContainer = Navy,
    surfaceBright = Navy, surfaceDim = Navy,
    surfaceContainerLowest = Navy, surfaceContainerLow = Navy, surfaceContainer = Navy,
    surfaceContainerHigh = Navy, surfaceContainerHighest = Navy,
)

@Composable
internal fun bluefinColorScheme(): ColorScheme = bluefinColorScheme(isSystemInDarkTheme())

internal fun bluefinColorScheme(dark: Boolean): ColorScheme = if (dark) LogoDark else LogoLight

/** The actual app window controls the experience, including rotation and split-screen resizing. */
internal fun bluefinUsesTelevisionLayout(width: Float, height: Float): Boolean =
    width > 0 && height > 0 && width > height

// A single reusable texture. No bitmap allocations while the user moves focus.
private val periwinkleGrain by lazy {
    val side = 256
    val values = FloatArray(side * side)
    var seed = 0xd31f7a6bL
    for ((step, amplitude) in listOf(1 to 1.14f, 4 to 5.3f, 8 to 5.7f, 32 to 1.3f)) {
        val count = side / step
        val field = FloatArray(count * count) {
            seed = (1664525L * seed + 1013904223L) and 0xffffffffL
            (seed.toFloat() / 2147483648f - 1f) * amplitude
        }
        for (y in 0 until side) for (x in 0 until side) {
            val u = (x % step).toFloat() / step
            val v = (y % step).toFloat() / step
            val a = y / step * count
            val b = (a + count) % field.size
            val i = x / step
            val j = (i + 1) % count
            values[y * side + x] += (field[a+i] * (1-v) + field[b+i] * v) * (1-u) +
                (field[a+j] * (1-v) + field[b+j] * v) * u
        }
    }
    val center = values.average().toFloat()
    val pixels = IntArray(values.size) { i ->
        val offset = values[i] - center
        android.graphics.Color.rgb(128 + Math.round(offset * 1.1f), 136 + Math.round(offset), 165 + Math.round(offset * .78f))
    }
    android.graphics.Bitmap.createBitmap(pixels, side, side, android.graphics.Bitmap.Config.ARGB_8888).asImageBitmap()
}

internal fun Modifier.periwinkleSelection(active: Boolean, lens: Boolean = true): Modifier {
    if (!active) return this
    return drawWithCache {
        val grain = ShaderBrush(ImageShader(periwinkleGrain, TileMode.Repeated, TileMode.Repeated))
        val rim = Brush.verticalGradient(listOf(Silver.copy(alpha = .76f), Periwinkle, Navy.copy(alpha = .26f)))
        onDrawBehind {
            drawRect(grain)
            if (lens) {
                val radius = CornerRadius(size.height / 2)
                drawRoundRect(rim, cornerRadius = radius, style = androidx.compose.ui.graphics.drawscope.Stroke(2f))
            }
        }
    }
}
