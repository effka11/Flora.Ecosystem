package social.flora.ui

import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx

/**
 * Header icon slot shared by the shell surfaces: 45 dp hit box, an optional
 * custom glyph, and a centred Ionicon with the RN pixel nudge. [pressedAlpha]
 * adds the RN press-dim layer only where the source screen had one.
 */
@Composable
fun FloraHeaderIconButton(
    icon: String?,
    iconSize: Int,
    color: Color,
    label: String,
    shiftXDp: Float,
    shiftYDp: Float,
    onClick: () -> Unit,
    pressedAlpha: Float? = null,
    glyph: (@Composable () -> Unit)? = null,
) {
    val density = LocalDensity.current
    val shiftX = with(density) { shiftXDp.dp.toPx() }
    val shiftY = with(density) { shiftYDp.dp.toPx() }
    val interaction = remember { MutableInteractionSource() }
    val pressLayer = if (pressedAlpha != null) {
        val pressed by interaction.collectIsPressedAsState()
        Modifier.graphicsLayer { alpha = if (pressed) pressedAlpha else 1f }
    } else {
        Modifier
    }
    Box(
        modifier = Modifier
            .size(sPx(45).dp)
            .then(pressLayer)
            .floraClickable(
                interaction = interaction,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        if (glyph != null) {
            glyph()
        } else if (icon != null) {
            Ionicon(
                name = icon,
                size = sPx(iconSize).sp,
                color = color,
                modifier = Modifier.graphicsLayer {
                    translationX = shiftX
                    translationY = shiftY
                },
            )
        }
    }
}

/** Header search slot: the shared 22 sp Ionicon with the RN pixel nudge. */
@Composable
fun FloraHeaderSearchButton(label: String, onClick: () -> Unit) {
    val palette = LocalFloraPalette.current
    FloraHeaderIconButton(
        icon = "search-outline",
        iconSize = 22,
        color = palette.gray,
        label = label,
        shiftXDp = -1f / 3f,
        shiftYDp = 0f,
        onClick = onClick,
    )
}

/** Material3 pull-to-refresh with the shell's accent indicator. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FloraPullToRefresh(
    refreshing: Boolean,
    onRefresh: () -> Unit,
    modifier: Modifier = Modifier.fillMaxSize(),
    content: @Composable () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val state = rememberPullToRefreshState()
    PullToRefreshBox(
        isRefreshing = refreshing,
        onRefresh = onRefresh,
        modifier = modifier,
        state = state,
        indicator = {
            PullToRefreshDefaults.Indicator(
                state = state,
                isRefreshing = refreshing,
                modifier = Modifier.align(Alignment.TopCenter),
                color = palette.greenLight,
            )
        },
    ) {
        content()
    }
}
