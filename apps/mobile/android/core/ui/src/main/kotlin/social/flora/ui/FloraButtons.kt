package social.flora.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings

/** Primary filled action button (accent container). Fills the available box. */
@Composable
fun FloraPrimaryButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    loading: Boolean = false,
    icon: ImageVector? = null,
    containerColor: Color = LocalFloraPalette.current.accent,
    contentColor: Color = LocalFloraPalette.current.bg,
    testTag: String? = null,
) {
    val palette = LocalFloraPalette.current
    FloraButtonFrame(
        text = text,
        onClick = onClick,
        modifier = modifier,
        enabled = enabled,
        loading = loading,
        icon = icon,
        containerColor = if (enabled) containerColor else palette.accentFillSubtle,
        contentColor = contentColor,
        disabledContentColor = palette.textMuted,
        borderColor = null,
        testTag = testTag,
    )
}

/** Secondary outlined button (subtle fill + hairline border). */
@Composable
fun FloraSecondaryButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    loading: Boolean = false,
    icon: ImageVector? = null,
    containerColor: Color = LocalFloraPalette.current.accentFillSubtle,
    contentColor: Color = LocalFloraPalette.current.textPrimary,
    testTag: String? = null,
) {
    val palette = LocalFloraPalette.current
    FloraButtonFrame(
        text = text,
        onClick = onClick,
        modifier = modifier,
        enabled = enabled,
        loading = loading,
        icon = icon,
        containerColor = containerColor,
        contentColor = contentColor,
        disabledContentColor = palette.textMuted,
        borderColor = palette.grayDivider,
        testTag = testTag,
    )
}

/** Ghost button: no container or border, secondary text color. */
@Composable
fun FloraGhostButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    loading: Boolean = false,
    icon: ImageVector? = null,
    contentColor: Color = LocalFloraPalette.current.textSecondary,
    testTag: String? = null,
) {
    val palette = LocalFloraPalette.current
    FloraButtonFrame(
        text = text,
        onClick = onClick,
        modifier = modifier,
        enabled = enabled,
        loading = loading,
        icon = icon,
        containerColor = Color.Transparent,
        contentColor = contentColor,
        disabledContentColor = palette.textMuted,
        borderColor = null,
        testTag = testTag,
    )
}

/** Text-only link button (accent text). */
@Composable
fun FloraTextButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    loading: Boolean = false,
    icon: ImageVector? = null,
    contentColor: Color = LocalFloraPalette.current.accent,
    testTag: String? = null,
) {
    val palette = LocalFloraPalette.current
    FloraButtonFrame(
        text = text,
        onClick = onClick,
        modifier = modifier,
        enabled = enabled,
        loading = loading,
        icon = icon,
        containerColor = Color.Transparent,
        contentColor = contentColor,
        disabledContentColor = palette.textMuted,
        borderColor = null,
        testTag = testTag,
    )
}

/** Square-ish icon button; fills the available box unless given a size modifier. */
@Composable
fun FloraIconButton(
    icon: ImageVector,
    contentDescription: String?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    tint: Color = LocalFloraPalette.current.textPrimary,
    containerColor: Color = Color.Transparent,
    iconSize: Dp? = null,
    autoMirror: Boolean = false,
    testTag: String? = null,
) {
    val palette = LocalFloraPalette.current
    Box(
        modifier = modifier
            .fillMaxSize()
            .clip(RoundedCornerShape(sPx(10).dp))
            .background(containerColor)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier),
        contentAlignment = Alignment.Center,
    ) {
        FloraIcon(
            icon = icon,
            contentDescription = contentDescription,
            tint = if (enabled) tint else palette.textMuted,
            size = iconSize ?: sPx(24).dp,
            autoMirror = autoMirror,
        )
    }
}

@Composable
private fun FloraButtonFrame(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier,
    enabled: Boolean,
    loading: Boolean,
    icon: ImageVector?,
    containerColor: Color,
    contentColor: Color,
    disabledContentColor: Color,
    borderColor: Color?,
    testTag: String?,
) {
    val palette = LocalFloraPalette.current
    val active = enabled && !loading
    val fg = if (enabled) contentColor else disabledContentColor
    val shape = RoundedCornerShape(sPx(10).dp)
    val loadingDescription = LocalFloraStrings.current.get("mobile.common.loading")
    Row(
        modifier = modifier
            .fillMaxSize()
            .clip(shape)
            .background(containerColor)
            .then(
                if (borderColor != null) {
                    Modifier.border(1.dp, borderColor, shape)
                } else {
                    Modifier
                },
            )
            .clickable(enabled = active, role = Role.Button, onClick = onClick)
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (loading) {
            Box(
                modifier = Modifier
                    .size(sPx(18).dp)
                    .semantics { contentDescription = loadingDescription },
                contentAlignment = Alignment.Center,
            ) {
                CircularProgressIndicator(
                    modifier = Modifier.fillMaxSize(),
                    color = fg,
                    trackColor = palette.grayDivider,
                    strokeWidth = sPx(2).dp,
                )
            }
        } else {
            if (icon != null) {
                FloraIcon(
                    icon = icon,
                    contentDescription = null,
                    tint = fg,
                    size = sPx(18).dp,
                )
                Spacer(Modifier.width(sPx(8).dp))
            }
            FloraText(
                text = text,
                style = FloraTextStyles.button(),
                color = fg,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                textAlign = TextAlign.Center,
            )
        }
    }
}
