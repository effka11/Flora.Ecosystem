package social.flora.mobile.shell.chrome

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.FloraSettingsScreenState
import social.flora.mobile.shell.settingsHeaderDiscardEnabled
import social.flora.mobile.shell.settingsHeaderSaveBusy
import social.flora.mobile.shell.settingsHeaderSaveEnabled

private const val SETTINGS_HEADER_DISABLED_ALPHA = 0.45f
private val SettingsHeaderDiscardIconSize = 28.dp
private val SettingsHeaderSaveIconSize = 26.dp
private val SettingsHeaderActionGap = 4.dp
private val SettingsHeaderTrailingStart = 5.dp
private val SettingsHeaderSpinnerSize = 20.dp
private val SettingsHeaderSpinnerStroke = 2.dp

/**
 * Source `TabScreenSearchHeader` in the settings configuration
 * (`apps/mobile/app/(tabs)/settings/index.tsx`): title `Настройки`, no search,
 * trailing discard (`close-outline` 28) and save (`checkmark` 26, accent, busy
 * spinner) actions. The caller places the row below the status bar inside the
 * 17-cell `top_bar` host; the row itself is 45 dp high with 15 dp horizontal
 * padding, the 45 dp menu slot and the 22/28 light title.
 *
 * Actions are enabled only when the draft is dirty and no save is running
 * (`state.dirty && !state.saving`); disabled slots render at 0.45 alpha and
 * pressed enabled slots at 0.72 without a Material ripple. The row uses no
 * Material app bar, button or tab components.
 */
@Composable
internal fun FloraSettingsHeader(
    state: FloraSettingsScreenState,
    onMenu: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val discardEnabled = settingsHeaderDiscardEnabled(state.dirty, state.saving)
    val saveEnabled = settingsHeaderSaveEnabled(state.dirty, state.saving)
    val saveBusy = settingsHeaderSaveBusy(state.saving)

    Box(modifier = modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraChrome.Metrics.TITLE_ROW_DP.dp)
                .padding(horizontal = 15.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FloraIconSlot(
                icon = FloraChromeIcons.Menu,
                contentDescription = stringResource(R.string.flora_shell_header_menu),
                onClick = onMenu,
            )
            Text(
                text = stringResource(R.string.flora_shell_settings_bar_title),
                modifier = Modifier
                    .weight(1f)
                    .padding(start = 15.dp),
                color = FloraChrome.Colors.WhiteTemplate,
                fontSize = FloraChrome.Type.TITLE_SP.sp,
                fontWeight = FontWeight.Light,
                letterSpacing = FloraChrome.Type.TITLE_TRACKING_SP.sp,
                lineHeight = FloraChrome.Type.TITLE_LINE_SP.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Row(
                modifier = Modifier.padding(start = SettingsHeaderTrailingStart),
                horizontalArrangement = Arrangement.spacedBy(SettingsHeaderActionGap),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                SettingsHeaderAction(
                    icon = FloraSettingsIcons.CloseOutline,
                    description = stringResource(R.string.flora_shell_settings_discard),
                    iconSize = SettingsHeaderDiscardIconSize,
                    tint = FloraChrome.Colors.Gray,
                    enabled = discardEnabled,
                    onClick = { state.onDiscard?.invoke() },
                )
                SettingsHeaderAction(
                    icon = FloraSettingsIcons.Checkmark,
                    description = stringResource(R.string.flora_shell_settings_save),
                    iconSize = SettingsHeaderSaveIconSize,
                    tint = FloraChrome.Colors.WhiteTemplate,
                    enabled = saveEnabled,
                    busy = saveBusy,
                    onClick = { state.onSave?.invoke() },
                )
            }
        }
    }
}

@Composable
private fun SettingsHeaderAction(
    icon: ImageVector,
    description: String,
    iconSize: Dp,
    tint: Color,
    enabled: Boolean,
    onClick: () -> Unit,
    busy: Boolean = false,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .size(FloraChrome.Metrics.ICON_SLOT_DP.dp)
            .graphicsLayer {
                alpha = when {
                    !enabled -> SETTINGS_HEADER_DISABLED_ALPHA
                    pressed -> FloraChrome.Motion.PRESSED_ALPHA
                    else -> 1f
                }
            }
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                enabled = enabled,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = description },
        contentAlignment = Alignment.Center,
    ) {
        if (busy) {
            SettingsHeaderSpinner(color = tint)
        } else {
            Icon(
                imageVector = icon,
                contentDescription = null,
                modifier = Modifier.size(iconSize),
                tint = tint,
            )
        }
    }
}

@Composable
private fun SettingsHeaderSpinner(color: Color) {
    val transition = rememberInfiniteTransition(label = "settingsSaveSpinner")
    val rotation by transition.animateFloat(
        initialValue = 0f,
        targetValue = 360f,
        animationSpec = infiniteRepeatable(
            animation = tween(durationMillis = 900, easing = LinearEasing),
            repeatMode = RepeatMode.Restart,
        ),
        label = "settingsSaveSpinnerRotation",
    )
    Canvas(modifier = Modifier.size(SettingsHeaderSpinnerSize)) {
        val strokeWidth = SettingsHeaderSpinnerStroke.toPx()
        val arcSize = Size(size.width - strokeWidth, size.height - strokeWidth)
        rotate(degrees = rotation) {
            drawArc(
                color = color,
                startAngle = 0f,
                sweepAngle = 270f,
                useCenter = false,
                topLeft = Offset(strokeWidth / 2f, strokeWidth / 2f),
                size = arcSize,
                style = Stroke(width = strokeWidth, cap = StrokeCap.Round),
            )
        }
    }
}
