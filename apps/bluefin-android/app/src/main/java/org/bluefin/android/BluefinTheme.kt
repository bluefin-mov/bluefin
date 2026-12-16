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
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.res.imageResource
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

// drawable-nodpi preserves the reference scale on phones and TVs. Repeat
// source pixels in the shader instead of enlarging a patch to the component.
@Composable
internal fun Modifier.bluefinCanvas(): Modifier {
    val tile = ImageBitmap.imageResource(if (isSystemInDarkTheme()) R.drawable.bluefin_navy else R.drawable.bluefin_silver)
    return drawWithCache {
        val grain = ShaderBrush(ImageShader(tile, TileMode.Repeated, TileMode.Repeated))
        onDrawBehind { drawRect(grain) }
    }
}

@Composable
internal fun Modifier.periwinkleSelection(active: Boolean, lens: Boolean = true): Modifier {
    if (!active) return this
    val tile = ImageBitmap.imageResource(R.drawable.bluefin_periwinkle)
    return drawWithCache {
        val grain = ShaderBrush(ImageShader(tile, TileMode.Repeated, TileMode.Repeated))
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
