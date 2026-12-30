package social.flora.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role

/**
 * RN-style pressable without the Material ripple. A null interaction source
 * skips allocating press-state tracking for call sites that never read it.
 */
fun Modifier.floraClickable(
    enabled: Boolean = true,
    onClickLabel: String? = null,
    role: Role? = null,
    onClick: () -> Unit,
): Modifier = clickable(
    interactionSource = null,
    indication = null,
    enabled = enabled,
    onClickLabel = onClickLabel,
    role = role,
    onClick = onClick,
)

/**
 * RN-style pressable over a caller-owned interaction source, for surfaces that
 * inspect the press state (pressed alpha/background) instead of remembering one.
 */
fun Modifier.floraClickable(
    interaction: MutableInteractionSource,
    enabled: Boolean = true,
    onClickLabel: String? = null,
    role: Role? = null,
    onClick: () -> Unit,
): Modifier = clickable(
    interactionSource = interaction,
    indication = null,
    enabled = enabled,
    onClickLabel = onClickLabel,
    role = role,
    onClick = onClick,
)

/**
 * RN-style pressable that dims itself while pressed, over a caller-owned
 * interaction source used by surfaces that observe the press state.
 */
@Composable
fun Modifier.floraPressable(
    interaction: MutableInteractionSource,
    enabled: Boolean = true,
    pressedAlpha: Float = 0.72f,
    role: Role? = Role.Button,
    onClick: () -> Unit,
): Modifier {
    val pressed by interaction.collectIsPressedAsState()
    return graphicsLayer { alpha = if (pressed && enabled) pressedAlpha else 1f }
        .floraClickable(
            interaction = interaction,
            enabled = enabled,
            role = role,
            onClick = onClick,
        )
}
