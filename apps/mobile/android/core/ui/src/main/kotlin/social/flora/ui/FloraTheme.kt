package social.flora.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import social.flora.design.FloraEasing
import social.flora.design.FloraMotion
import social.flora.design.FloraPalette
import social.flora.design.FloraThemeId
import social.flora.design.LocalFloraPalette
import social.flora.design.LocalFloraThemeId
import social.flora.design.blendFloraPalettes
import social.flora.i18n.LocalFloraStrings

private fun floraColorScheme(palette: FloraPalette): ColorScheme {
    val base = if (palette.isDark) darkColorScheme() else lightColorScheme()
    return base.copy(
        primary = palette.accent,
        onPrimary = palette.bg,
        secondary = palette.textSecondary,
        onSecondary = palette.bg,
        background = palette.bg,
        onBackground = palette.textPrimary,
        surface = palette.surface,
        onSurface = palette.textPrimary,
        surfaceVariant = palette.surfaceElevated,
        onSurfaceVariant = palette.textSecondary,
        outline = palette.grayDivider,
        error = palette.signal,
        onError = palette.bg,
    )
}

/**
 * Material theme wired to one of the three generated Flora palettes
 * (`dark` default, `light`, `flora`). Provides [LocalFloraPalette] and
 * [LocalFloraThemeId] for core/ui primitives and screens.
 */
@Composable
fun FloraTheme(
    themeId: FloraThemeId = FloraThemeId.DARK,
    animatePalette: Boolean = true,
    content: @Composable () -> Unit,
) {
    val palette = if (animatePalette) {
        rememberAnimatedPalette(themeId)
    } else {
        remember(themeId) { FloraPalette.forTheme(themeId) }
    }
    val colorScheme = remember(palette) { floraColorScheme(palette) }
    CompositionLocalProvider(
        LocalFloraPalette provides palette,
        LocalFloraThemeId provides themeId,
    ) {
        MaterialTheme(colorScheme = colorScheme, content = content)
    }
}

/**
 * Theme switch crossfade: interpolates the token palette over
 * [FloraMotion.THEME_CROSSFADE_MS] with the shared [FloraEasing.Close] curve;
 * the resting palette is always the exact generated one. When
 * `shouldSkipFloraMotion` is true (reduce motion on or not yet resolved) the
 * palette switches directly with no interpolation, matching the RN
 * `shouldSkipFloraMotion` gate.
 */
@Composable
private fun rememberAnimatedPalette(themeId: FloraThemeId): FloraPalette {
    val skipMotion = shouldSkipFloraMotion(LocalFloraReduceMotion.current)
    val from = remember { mutableStateOf(themeId) }
    val to = remember { mutableStateOf(themeId) }
    val progress = remember { Animatable(1f) }
    LaunchedEffect(themeId, skipMotion) {
        if (skipMotion) {
            from.value = themeId
            to.value = themeId
            progress.snapTo(1f)
            return@LaunchedEffect
        }
        if (themeId != to.value) {
            from.value = to.value
            to.value = themeId
            progress.snapTo(0f)
            progress.animateTo(
                targetValue = 1f,
                animationSpec = tween(
                    durationMillis = FloraMotion.THEME_CROSSFADE_MS,
                    easing = FloraEasing.Close,
                ),
            )
        }
    }
    val fraction = if (skipMotion) 1f else progress.value
    val fromTheme = if (skipMotion) themeId else from.value
    val toTheme = if (skipMotion) themeId else to.value
    return remember(fromTheme, toTheme, fraction) {
        when {
            fraction >= 1f || fromTheme == toTheme -> FloraPalette.forTheme(toTheme)
            fraction <= 0f -> FloraPalette.forTheme(fromTheme)
            else -> blendFloraPalettes(
                from = FloraPalette.forTheme(fromTheme),
                to = FloraPalette.forTheme(toTheme),
                fraction = fraction,
            )
        }
    }
}

/** Localized theme label from the mobile i18n catalog. */
@Composable
fun FloraThemeId.localizedLabel(): String = LocalFloraStrings.current.get(labelKey)

/** Localized theme description from the mobile i18n catalog. */
@Composable
fun FloraThemeId.localizedDescription(): String = LocalFloraStrings.current.get(descriptionKey)
