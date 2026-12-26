package social.flora.mobile.feature.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlin.math.roundToInt
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.mobile.feature.communities.RnSwitch
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle

/** RN `settings_ui.listCardTitle`: 15/15 normal white, exact 15 dp line box. */
@Composable
internal fun SettingsCardTitle(text: String, modifier: Modifier = Modifier) {
    val palette = LocalFloraPalette.current
    val shiftPx = with(LocalDensity.current) { (-4f / 3f).dp.toPx() }
    SettingsCompactLineText(
        text = text,
        modifier = modifier,
        shiftPx = shiftPx,
        style = rnTextStyle(
            fontSize = 15,
            weight = FontWeight.Normal,
            color = palette.whiteTemplate,
            lineHeight = 15,
            includeFontPadding = false,
            subpixel = true,
            lineHeightStyle = LineHeightStyle(
                alignment = LineHeightStyle.Alignment.Center,
                trim = LineHeightStyle.Trim.None,
            ),
        ),
    )
}

/** RN `settings_ui.listCardDesc`: 13/15 light gray, exact 15 dp line box. */
@Composable
internal fun SettingsCardDescription(text: String, modifier: Modifier = Modifier) {
    val palette = LocalFloraPalette.current
    SettingsCompactLineText(
        text = text,
        modifier = modifier,
        shiftPx = 0f,
        style = rnTextStyle(
            fontSize = 13,
            weight = FontWeight.Light,
            color = palette.gray,
            lineHeight = 15,
            includeFontPadding = false,
            lineHeightStyle = LineHeightStyle(
                alignment = LineHeightStyle.Alignment.Center,
                trim = LineHeightStyle.Trim.None,
            ),
        ),
    )
}

/** RN `settings_ui.sectionHint`: 13/15 light gray, exact 15 dp line box. */
@Composable
internal fun SettingsSectionHint(text: String, modifier: Modifier = Modifier) {
    val palette = LocalFloraPalette.current
    SettingsCompactLineText(
        text = text,
        modifier = modifier,
        shiftPx = 0f,
        style = rnTextStyle(
            fontSize = 13,
            weight = FontWeight.Light,
            color = palette.gray,
            lineHeight = 15,
            includeFontPadding = false,
            lineHeightStyle = LineHeightStyle(
                alignment = LineHeightStyle.Alignment.Center,
                trim = LineHeightStyle.Trim.None,
            ),
        ),
    )
}

/**
 * RN compact `lineHeight` line box: Compose keeps the natural font height
 * (~17.6 sp for 15 sp) when lineHeight is smaller, so the measured slot is
 * forced to `lineCount * 15 dp` and clipped like the RN Android TextView.
 */
@Composable
private fun SettingsCompactLineText(
    text: String,
    style: TextStyle,
    shiftPx: Float,
    modifier: Modifier = Modifier,
) {
    val density = LocalDensity.current
    val lineHeightPx = with(density) { sPx(15).sp.toPx() }
    var lineCount by remember(text) { mutableIntStateOf(1) }
    Text(
        text = text,
        modifier = modifier
            .clipToBounds()
            .layout { measurable, constraints ->
                val placeable = measurable.measure(constraints)
                val exactHeight = (lineCount * lineHeightPx).roundToInt()
                layout(placeable.width, exactHeight) { placeable.place(0, 0) }
            }
            .graphicsLayer { translationY = shiftPx },
        style = style,
        onTextLayout = { result -> lineCount = result.lineCount },
    )
}

/** RN `settings_ui.feedbackError` / `feedbackSuccess`. */
@Composable
internal fun SettingsFeedbackText(
    text: String,
    modifier: Modifier = Modifier,
    error: Boolean = true,
    success: Boolean = false,
) {
    val palette = LocalFloraPalette.current
    val color = when {
        error -> SettingsDangerText
        success -> palette.greenLight
        else -> palette.gray
    }
    Text(
        text = text,
        modifier = modifier,
        style = rnTextStyle(
            fontSize = 12,
            weight = FontWeight.Light,
            color = color,
            lineHeight = 17,
        ),
    )
}

/** RN `settings_ui.listCard` with a trailing `Switch` and optional error footer. */
@Composable
internal fun SettingsToggleCard(
    title: String,
    description: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    disabled: Boolean = false,
    footer: String? = null,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(12).dp)
    Row(
        modifier = modifier
            .fillMaxWidth()
            .graphicsLayer { alpha = if (disabled) 0.4f else 1f }
            .heightIn(min = sPx(75).dp)
            .clip(shape)
            .background(palette.overlay(0.02f))
            .border(1.dp, palette.overlay(0.08f), shape)
            .padding(
                start = sPx(15).dp * 1.5f + 1.dp,
                end = sPx(15).dp * 1.5f + 1.dp,
                top = sPx(15).dp + 1.dp,
                bottom = sPx(15).dp + 1.dp,
            ),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(30).dp),
    ) {
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
        ) {
            SettingsCardTitle(title)
            SettingsCardDescription(description)
            if (!footer.isNullOrEmpty()) {
                SettingsFeedbackText(footer, error = true)
            }
        }
        RnSwitch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            trackChecked = palette.greenDark,
            trackUnchecked = palette.surface,
            thumbChecked = palette.whiteTemplate,
            thumbUnchecked = palette.whiteTemplate,
            enabled = !disabled,
            modifier = Modifier.graphicsLayer {
                val nudge = (1f / 3f).dp.toPx()
                translationX = nudge
                translationY = nudge
            },
        )
    }
}

/** One option of [SettingsSelectField]. */
data class SettingsSelectOption(val value: String, val label: String)

/**
 * RN `SettingsSelectField`: 30 dp label + 45 dp bordered field with the
 * `chevron-down` glyph and a centered selection sheet modal.
 */
@Composable
internal fun SettingsSelectField(
    label: String,
    value: String,
    options: List<SettingsSelectOption>,
    onSelect: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(10).dp)
    val current = options.firstOrNull { it.value == value }?.label ?: value
    var open by remember { mutableStateOf(false) }
    Column(modifier = modifier.fillMaxWidth()) {
        SettingsFieldLabel(label)
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(sPx(45).dp)
                .clip(shape)
                .border(1.dp, palette.overlay(0.15f), shape)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = { open = true },
                )
                .semantics { contentDescription = label }
                .padding(horizontal = sPx(15).dp + 1.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(sPx(5).dp),
        ) {
            Text(
                text = current,
                modifier = Modifier.weight(1f),
                style = rnTextStyle(
                    fontSize = 15,
                    weight = FontWeight.Light,
                    color = palette.whiteTemplate,
                ),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            val chevronShiftPx = with(LocalDensity.current) { (-1f / 3f).dp.toPx() }
            Ionicon(
                name = "chevron-down",
                size = sPx(18).sp,
                color = palette.gray,
                modifier = Modifier.graphicsLayer { translationY = chevronShiftPx },
            )
        }
    }
    if (open) {
        SettingsSelectModal(
            title = label,
            options = options,
            value = value,
            onDismiss = { open = false },
            onSelect = { next ->
                open = false
                onSelect(next)
            },
        )
    }
}

/** RN `SettingsSelectField` modal sheet (also reused by the updates channel picker). */
@Composable
internal fun SettingsSelectModal(
    title: String,
    options: List<SettingsSelectOption>,
    value: String,
    onDismiss: () -> Unit,
    onSelect: (String) -> Unit,
    scrollable: Boolean = false,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(12).dp)
    SettingsModal(onDismiss = onDismiss) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = sPx(30).dp),
            contentAlignment = Alignment.Center,
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .widthIn(max = sPx(320).dp)
                    .clip(shape)
                    .background(palette.surfaceElevated)
                    .border(1.dp, palette.overlay(0.08f), shape)
                    .padding(vertical = sPx(5).dp, horizontal = sPx(15).dp),
                verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
            ) {
                Text(
                    text = title,
                    modifier = Modifier.padding(
                        horizontal = sPx(5).dp,
                        vertical = sPx(10).dp,
                    ),
                    style = rnTextStyle(
                        fontSize = 13,
                        weight = FontWeight.Light,
                        color = palette.gray,
                        letterSpacing = 0.45,
                    ),
                    maxLines = 1,
                )
                val optionColumnModifier = if (scrollable) {
                    Modifier.verticalScroll(rememberScrollState())
                } else {
                    Modifier
                }
                Column(
                    modifier = optionColumnModifier,
                    verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
                ) {
                    options.forEach { option ->
                        val selected = option.value == value
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .heightIn(min = sPx(45).dp)
                                .clickable(
                                    interactionSource = remember { MutableInteractionSource() },
                                    indication = null,
                                    role = Role.Button,
                                    onClick = { onSelect(option.value) },
                                )
                                .padding(
                                    horizontal = sPx(5).dp,
                                    vertical = sPx(5).dp,
                                ),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
                        ) {
                            Text(
                                text = option.label,
                                modifier = Modifier.weight(1f),
                                style = rnTextStyle(
                                    fontSize = 15,
                                    weight = FontWeight.Light,
                                    color = if (selected) palette.greenLight else palette.whiteTemplate,
                                    letterSpacing = 0.45,
                                ),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            if (selected) {
                                Ionicon(
                                    name = "checkmark",
                                    size = sPx(20).sp,
                                    color = palette.greenLight,
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

/** Full-screen RN `Modal` host with the shared `rgba(0,0,0,0.55)` backdrop. */
@Composable
internal fun SettingsModal(
    onDismiss: () -> Unit,
    dimmed: Boolean = true,
    content: @Composable BoxScope.() -> Unit,
) {
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(
            usePlatformDefaultWidth = false,
            decorFitsSystemWindows = false,
        ),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(if (dimmed) Color.Black.copy(alpha = 0.55f) else Color.Transparent),
            content = content,
        )
    }
}

/** RN `settings_ui.softMutedButton` / `softPrimaryButton`. */
@Composable
internal fun SettingsSoftButton(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    primary: Boolean = false,
    enabled: Boolean = true,
    busy: Boolean = false,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(10).dp)
    val minWidth = if (primary) sPx(120).dp else sPx(90).dp
    Box(
        modifier = modifier
            .graphicsLayer { alpha = if (enabled) 1f else 0.4f }
            .height(sPx(45).dp)
            .widthIn(min = minWidth)
            .clip(shape)
            .background(if (primary) palette.overlay(0.12f) else palette.overlay(0.06f))
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                enabled = enabled && !busy,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = sPx(30).dp),
        contentAlignment = Alignment.Center,
    ) {
        if (busy) {
            CircularProgressIndicator(
                color = if (primary) palette.greenLight else palette.gray,
                strokeWidth = 2.dp,
                modifier = Modifier.size(sPx(20).dp),
            )
        } else {
            Text(
                text = label,
                style = rnTextStyle(
                    fontSize = 14,
                    weight = FontWeight.Light,
                    color = if (primary) palette.greenLight else palette.gray,
                    letterSpacing = 0.42,
                ),
                maxLines = 1,
            )
        }
    }
}

/** RN `settings_ui.confirmCheckRow` with the 22 dp checkbox and `checkmark` glyph. */
@Composable
internal fun SettingsConfirmCheck(
    checked: Boolean,
    label: String,
    onChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    disabled: Boolean = false,
) {
    val palette = LocalFloraPalette.current
    val boxShape = RoundedCornerShape(sPx(6).dp)
    val shiftPx = with(LocalDensity.current) { (1f / 3f).dp.toPx() }
    Row(
        modifier = modifier
            .fillMaxWidth()
            .toggleable(
                value = checked,
                enabled = !disabled,
                role = Role.Checkbox,
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onValueChange = onChange,
            )
            .padding(vertical = sPx(5).dp),
        horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        Box(
            modifier = Modifier
                .padding(top = 1.dp)
                .size(sPx(22).dp)
                .clip(boxShape)
                .background(if (checked) palette.overlay(0.15f) else Color.Transparent)
                .border(
                    1.dp,
                    if (checked) palette.overlay(0.55f) else palette.overlay(0.15f),
                    boxShape,
                ),
            contentAlignment = Alignment.Center,
        ) {
            if (checked) {
                Ionicon(
                    name = "checkmark",
                    size = sPx(14).sp,
                    color = palette.greenLight,
                )
            }
        }
        Text(
            text = label,
            modifier = Modifier
                .weight(1f)
                .graphicsLayer { translationY = shiftPx },
            style = rnTextStyle(
                fontSize = 13,
                weight = FontWeight.Light,
                color = palette.gray,
                lineHeight = 18,
                includeFontPadding = false,
                lineHeightStyle = LineHeightStyle(
                    alignment = LineHeightStyle.Alignment.Center,
                    trim = LineHeightStyle.Trim.None,
                ),
            ),
        )
    }
}
