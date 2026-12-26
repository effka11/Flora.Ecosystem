package social.flora.mobile.feature.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.floor
import kotlin.math.roundToInt
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.LocalFloraStrings
import social.flora.ui.Ionicon
import social.flora.ui.RnTabScreenHeader
import social.flora.ui.rnTextStyle
import social.flora.ui.rnTrimTrailingTrackingPx

/** RN `rgba(246, 168, 168, …)` danger tint used by the account/settings chrome. */
internal val SettingsDangerText: Color = Color(0xFFF6A8A8)

/** RN `FLORA_TAB_INDICATOR_BASE_W`: the indicator is scaled from this width. */
private const val TAB_INDICATOR_BASE_WIDTH_DP: Int = 120

/**
 * RN `TabScreenHeader` of the settings screen: no search field, 5 dp bottom
 * padding and the trailing discard (`close-outline`) / save (`checkmark`)
 * buttons with the 0.45 disabled alpha.
 */
@Composable
internal fun SettingsHeader(
    strings: FloraStrings,
    canInteract: Boolean,
    saving: Boolean,
    onMenu: (() -> Unit)?,
    onDiscard: () -> Unit,
    onSave: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    RnTabScreenHeader(
        title = strings.get("mobile.settings.title"),
        onMenu = onMenu,
        showHairline = false,
        bottomPadding = sPx(5).dp,
        trailing = {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(sPx(4).dp),
            ) {
                SettingsHeaderAction(
                    icon = "close-outline",
                    iconSize = 28,
                    color = palette.gray,
                    label = strings.get("mobile.settings.discard"),
                    enabled = canInteract && !saving,
                    busy = false,
                    onClick = onDiscard,
                )
                SettingsHeaderAction(
                    icon = "checkmark",
                    iconSize = 26,
                    color = palette.greenLight,
                    label = strings.get("mobile.settings.save"),
                    enabled = canInteract && !saving,
                    busy = saving,
                    onClick = onSave,
                )
            }
        },
    )
}

@Composable
private fun SettingsHeaderAction(
    icon: String,
    iconSize: Int,
    color: Color,
    label: String,
    enabled: Boolean,
    busy: Boolean,
    onClick: () -> Unit,
) {
    val density = LocalDensity.current
    val shiftX = with(density) { (-1f / 3f).dp.toPx() }
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val alpha = when {
        !enabled -> 0.45f
        pressed -> 0.72f
        else -> 1f
    }
    Box(
        modifier = Modifier
            .size(sPx(45).dp)
            .graphicsLayer { this.alpha = alpha }
            .clickable(
                interactionSource = interaction,
                indication = null,
                enabled = enabled && !busy,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        if (busy) {
            CircularProgressIndicator(
                color = color,
                strokeWidth = 2.dp,
                modifier = Modifier.size(sPx(20).dp),
            )
        } else {
            Ionicon(
                name = icon,
                size = sPx(iconSize).sp,
                color = color,
                modifier = Modifier.graphicsLayer {
                    translationX = shiftX
                    translationY = 0f
                },
            )
        }
    }
}

/**
 * RN settings section chips strip: 35 dp pills with 24 dp horizontal padding,
 * 15/15 light labels with gray → greenLight cross state, a 2 dp capsule
 * indicator and the `overlay(0.08)` 1 dp bottom divider. The track follows the
 * selected chip (centered and clamped, as `buildTabsChromeMotion`).
 */
@Composable
internal fun SettingsSectionStrip(
    strings: FloraStrings,
    selected: SettingsSectionId,
    onSelect: (SettingsSectionId) -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val scrollState = rememberScrollState()
    val chipRects = remember { mutableStateMapOf<SettingsSectionId, IntRect>() }
    var stripWidthPx by remember { mutableIntStateOf(0) }
    val padPx = with(density) { sPx(15).dp.roundToPx() }

    fun targetScrollRaw(section: SettingsSectionId): Float? {
        val rect = chipRects[section] ?: return null
        val focus = padPx + rect.left + rect.width / 2f
        return focus - stripWidthPx / 2f
    }
    var stripFractionPx by remember { mutableStateOf(0f) }

    LaunchedEffect(selected, chipRects[selected], stripWidthPx, scrollState.maxValue) {
        if (stripWidthPx <= 0) return@LaunchedEffect
        val raw = targetScrollRaw(selected) ?: return@LaunchedEffect
        val clamped = raw.coerceIn(0f, scrollState.maxValue.toFloat())
        val base = floor(clamped).toInt()
        stripFractionPx = clamped - base
        scrollState.scrollTo(base)
    }

    Column(modifier = modifier.fillMaxWidth().background(palette.bg)) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(sPx(35).dp)
                .clipToBounds()
                .onSizeChanged { stripWidthPx = it.width },
        ) {
            Row(
                modifier = Modifier
                    .horizontalScroll(scrollState)
                    .height(sPx(35).dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Spacer(Modifier.width(sPx(15).dp))
                Box(
                    modifier = Modifier
                        .height(sPx(35).dp)
                        .graphicsLayer { translationX = -stripFractionPx },
                ) {
                    Row(
                        modifier = Modifier.height(sPx(35).dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        SettingsSectionId.ALL.forEach { section ->
                            val selectedChip = section == selected
                            Box(
                                modifier = Modifier
                                    .height(sPx(35).dp)
                                    .onGloballyPositioned { coordinates ->
                                        val position = coordinates.positionInParent()
                                        val left = position.x.roundToInt()
                                        val width = coordinates.size.width
                                        val previous = chipRects[section]
                                        if (previous == null ||
                                            previous.left != left ||
                                            previous.width != width
                                        ) {
                                            chipRects[section] = IntRect(
                                                left = left,
                                                top = 0,
                                                right = left + width,
                                                bottom = coordinates.size.height,
                                            )
                                        }
                                    }
                                    .selectable(
                                        selected = selectedChip,
                                        interactionSource = remember { MutableInteractionSource() },
                                        indication = null,
                                        role = Role.Tab,
                                        onClick = { onSelect(section) },
                                    ),
                                contentAlignment = Alignment.Center,
                            ) {
                                Box(
                                    modifier = Modifier
                                        .padding(horizontal = sPx(24).dp),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Box(
                                        modifier = Modifier
                                            .height(sPx(15).dp)
                                            .clipToBounds(),
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        val label = strings.get(section.labelKey)
                                        val labelModifier = Modifier
                                            .wrapContentHeight(
                                                unbounded = true,
                                                align = Alignment.CenterVertically,
                                            )
                                            .rnTrimTrailingTrackingPx()
                                        Text(
                                            text = label,
                                            modifier = labelModifier,
                                            style = rnTextStyle(
                                                fontSize = 15,
                                                weight = FontWeight.Light,
                                                color = palette.gray,
                                                letterSpacing = 0.45,
                                                lineHeight = 15,
                                                includeFontPadding = false,
                                            ),
                                            maxLines = 1,
                                        )
                                        if (selectedChip) {
                                            Text(
                                                text = label,
                                                modifier = labelModifier,
                                                style = rnTextStyle(
                                                    fontSize = 15,
                                                    weight = FontWeight.Light,
                                                    color = palette.greenLight,
                                                    letterSpacing = 0.45,
                                                    lineHeight = 15,
                                                    includeFontPadding = false,
                                                ),
                                                maxLines = 1,
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    }
                    val rect = chipRects[selected]
                    if (rect != null) {
                        val basePx = with(density) { TAB_INDICATOR_BASE_WIDTH_DP.dp.toPx() }
                        Box(
                            modifier = Modifier
                                .align(Alignment.BottomStart)
                                .width(TAB_INDICATOR_BASE_WIDTH_DP.dp)
                                .height(sPx(2).dp)
                                .graphicsLayer {
                                    translationX = rect.left + rect.width / 2f - basePx / 2f
                                    scaleX = rect.width / basePx
                                }
                                .clip(RoundedCornerShape(999.dp))
                                .background(palette.greenLight),
                        )
                    }
                }
                Spacer(Modifier.width(sPx(15).dp))
            }
            if (scrollState.maxValue > 1 && scrollState.value > 1) {
                Box(
                    modifier = Modifier
                        .align(Alignment.CenterStart)
                        .width(sPx(15).dp)
                        .fillMaxHeight()
                        .background(
                            Brush.horizontalGradient(
                                listOf(palette.bg, palette.bg.copy(alpha = 0f)),
                            ),
                        ),
                )
            }
            if (scrollState.maxValue > 1 && scrollState.value < scrollState.maxValue - 1) {
                Box(
                    modifier = Modifier
                        .align(Alignment.CenterEnd)
                        .width(sPx(15).dp)
                        .fillMaxHeight()
                        .background(
                            Brush.horizontalGradient(
                                listOf(palette.bg.copy(alpha = 0f), palette.bg),
                            ),
                        ),
                )
            }
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(1.dp)
                .background(palette.overlay(0.08f)),
        )
    }
}

/**
 * RN `SettingsConfirmModal` (`components/settings/settings_confirm_modal.tsx`):
 * full-screen `rgba(0,0,0,0.55)` backdrop, centered 300 dp card with 45 dp
 * icon circle, 17/22 title, 14/20 body, 43 dp capsule confirm and 39 dp cancel.
 */
@Composable
internal fun SettingsConfirmDialog(
    kind: SettingsConfirmKind,
    busy: Boolean,
    error: String?,
    onDismiss: () -> Unit,
    onConfirm: () -> Unit,
) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val copy = settingsConfirmCopy(kind)
    val title = strings.get(copy.titleKey)
    val body = strings.get(copy.bodyKey)
    val actionLabel = strings.get(copy.actionKey)
    val busyLabel = strings.get(copy.busyKey)
    val cancelLabel = strings.get("mobile.common.cancel")
    val closeLabel = strings.get("mobile.common.close")
    val iconColor = if (copy.danger) SettingsDangerText else palette.greenLight
    val iconBg = if (copy.danger) {
        SettingsDangerText.copy(alpha = 0.15f)
    } else {
        palette.overlay(0.15f)
    }
    val confirmBg = if (copy.danger) {
        SettingsDangerText.copy(alpha = 0.18f)
    } else {
        palette.greenLight
    }
    val confirmTextColor = if (copy.danger) SettingsDangerText else palette.bg
    val iconShiftPx = with(density) { (-1f / 3f).dp.toPx() }
    val titleShiftX = with(density) { (-1f / 3f).dp.toPx() }
    val titleShiftY = with(density) { (-1).dp.toPx() }
    val bodyShiftY = with(density) { (-2f / 3f).dp.toPx() }
    val shape = RoundedCornerShape(sPx(15).dp)

    Box(
        modifier = Modifier.fillMaxSize(),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = Modifier
                .matchParentSize()
                .background(Color.Black.copy(alpha = 0.55f))
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    enabled = !busy,
                    onClickLabel = closeLabel,
                    role = Role.Button,
                    onClick = onDismiss,
                )
                .semantics { contentDescription = closeLabel },
        )
        Column(
            modifier = Modifier
                .padding(horizontal = sPx(30).dp)
                .fillMaxWidth()
                .widthIn(max = sPx(320).dp)
                .background(palette.surfaceElevated, shape)
                .border(1.dp, palette.border, shape)
                .pointerInput(Unit) { detectTapGestures { } }
                .padding(
                    start = sPx(31).dp,
                    end = sPx(31).dp,
                    top = sPx(31).dp,
                    bottom = sPx(26).dp,
                ),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
        ) {
            Box(
                modifier = Modifier
                    .size(sPx(45).dp)
                    .clip(CircleShape)
                    .background(iconBg),
                contentAlignment = Alignment.Center,
            ) {
                if (busy) {
                    CircularProgressIndicator(
                        color = iconColor,
                        strokeWidth = 2.dp,
                        modifier = Modifier.size(sPx(20).dp),
                    )
                } else {
                    Ionicon(
                        name = copy.icon,
                        size = sPx(28).sp,
                        color = iconColor,
                        modifier = Modifier.graphicsLayer {
                            translationX = iconShiftPx
                            translationY = 0f
                        },
                    )
                }
            }
            Text(
                text = title,
                modifier = Modifier
                    .fillMaxWidth()
                    .graphicsLayer {
                        translationX = titleShiftX
                        translationY = titleShiftY
                    },
                style = rnTextStyle(
                    fontSize = 17,
                    weight = FontWeight.Medium,
                    color = palette.whiteTemplate,
                    letterSpacing = 0.34,
                    lineHeight = 22,
                    textAlign = TextAlign.Center,
                ),
                textAlign = TextAlign.Center,
            )
            Text(
                text = body,
                modifier = Modifier
                    .fillMaxWidth()
                    .graphicsLayer { translationY = bodyShiftY },
                style = rnTextStyle(
                    fontSize = 14,
                    weight = FontWeight.Light,
                    color = palette.gray,
                    letterSpacing = 0.42,
                    lineHeight = 20,
                    textAlign = TextAlign.Center,
                ),
                textAlign = TextAlign.Center,
            )
            if (!error.isNullOrEmpty()) {
                Text(
                    text = error,
                    modifier = Modifier.fillMaxWidth(),
                    style = rnTextStyle(
                        fontSize = 12,
                        weight = FontWeight.Light,
                        color = SettingsDangerText,
                        textAlign = TextAlign.Center,
                        lineHeight = 17,
                    ),
                    textAlign = TextAlign.Center,
                )
            }
            Box(
                modifier = Modifier
                    .padding(top = sPx(5).dp)
                    .fillMaxWidth()
                    .height(sPx(43).dp)
                    .clip(RoundedCornerShape(999.dp))
                    .background(confirmBg)
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        enabled = !busy,
                        role = Role.Button,
                        onClick = onConfirm,
                    )
                    .semantics { contentDescription = actionLabel },
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = if (busy) busyLabel else actionLabel,
                    style = rnTextStyle(
                        fontSize = 14,
                        weight = FontWeight.Normal,
                        color = confirmTextColor,
                        letterSpacing = 0.42,
                        subpixel = true,
                    ),
                    maxLines = 1,
                )
            }
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(sPx(39).dp)
                    .clip(RoundedCornerShape(999.dp))
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        enabled = !busy,
                        role = Role.Button,
                        onClick = onDismiss,
                    )
                    .semantics { contentDescription = cancelLabel },
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = cancelLabel,
                    style = rnTextStyle(
                        fontSize = 14,
                        weight = FontWeight.Light,
                        color = palette.gray,
                        letterSpacing = 0.42,
                    ),
                    maxLines = 1,
                )
            }
        }
    }
}

/** Native Alert confirmation used for avatar removal and logout. */
@Composable
internal fun SettingsAlertDialog(
    title: String,
    message: String,
    confirmLabel: String,
    danger: Boolean,
    onDismiss: () -> Unit,
    onConfirm: () -> Unit,
) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val cancelLabel = strings.get("mobile.common.cancel")
    val shape = RoundedCornerShape(sPx(15).dp)
    Box(
        modifier = Modifier.fillMaxSize(),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = Modifier
                .matchParentSize()
                .background(Color.Black.copy(alpha = 0.55f))
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = onDismiss,
                ),
        )
        Column(
            modifier = Modifier
                .padding(horizontal = sPx(30).dp)
                .fillMaxWidth()
                .widthIn(max = sPx(320).dp)
                .clip(shape)
                .background(palette.surfaceElevated)
                .border(1.dp, palette.border, shape)
                .pointerInput(Unit) { detectTapGestures { } }
                .padding(sPx(21).dp),
            verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
        ) {
            Text(
                text = title,
                style = rnTextStyle(
                    fontSize = 17,
                    weight = FontWeight.Medium,
                    color = palette.whiteTemplate,
                    letterSpacing = 0.34,
                    lineHeight = 22,
                    textAlign = TextAlign.Center,
                ),
                modifier = Modifier.fillMaxWidth(),
                textAlign = TextAlign.Center,
            )
            Text(
                text = message,
                style = rnTextStyle(
                    fontSize = 14,
                    weight = FontWeight.Light,
                    color = palette.gray,
                    letterSpacing = 0.42,
                    lineHeight = 20,
                    textAlign = TextAlign.Center,
                ),
                modifier = Modifier.fillMaxWidth(),
                textAlign = TextAlign.Center,
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
            ) {
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .height(sPx(43).dp)
                        .clip(RoundedCornerShape(999.dp))
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = onDismiss,
                        ),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = cancelLabel,
                        style = rnTextStyle(
                            fontSize = 14,
                            weight = FontWeight.Light,
                            color = palette.gray,
                            letterSpacing = 0.42,
                        ),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .height(sPx(43).dp)
                        .clip(RoundedCornerShape(999.dp))
                        .background(
                            if (danger) SettingsDangerText.copy(alpha = 0.18f) else palette.greenLight,
                        )
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = onConfirm,
                        ),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = confirmLabel,
                        style = rnTextStyle(
                            fontSize = 14,
                            weight = FontWeight.Normal,
                            color = if (danger) SettingsDangerText else palette.bg,
                            letterSpacing = 0.42,
                        ),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

/** RN `settings_ui.sectionTitle`: 18/30 light title, 14 dp pad and hairline. */
@Composable
internal fun SettingsSectionTitle(text: String, modifier: Modifier = Modifier) {
    val palette = LocalFloraPalette.current
    val shiftPx = with(LocalDensity.current) { (1f / 3f).dp.toPx() }
    Column(modifier = modifier.fillMaxWidth()) {
        Text(
            text = text,
            modifier = Modifier
                .fillMaxWidth()
                .graphicsLayer { translationY = shiftPx }
                .padding(bottom = sPx(14).dp),
            style = rnTextStyle(
                fontSize = 18,
                weight = FontWeight.Light,
                color = palette.whiteTemplate,
                letterSpacing = 0.54,
                lineHeight = 30,
                includeFontPadding = false,
                lineHeightStyle = LineHeightStyle(
                    alignment = LineHeightStyle.Alignment.Center,
                    trim = LineHeightStyle.Trim.None,
                ),
            ),
        )
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(1.dp)
                .background(palette.overlay(0.08f)),
        )
    }
}

/** RN `settings_ui.fieldLabel`: 13/20 light gray label in a 30 dp box. */
@Composable
internal fun SettingsFieldLabel(text: String, modifier: Modifier = Modifier) {
    val palette = LocalFloraPalette.current
    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(sPx(30).dp),
        contentAlignment = Alignment.BottomStart,
    ) {
        Text(
            text = text,
            modifier = Modifier.padding(start = sPx(2).dp, bottom = sPx(5).dp),
            style = rnTextStyle(
                fontSize = 13,
                weight = FontWeight.Light,
                color = palette.gray,
                letterSpacing = 0.45,
                lineHeight = 20,
                includeFontPadding = false,
                lineHeightStyle = LineHeightStyle(
                    alignment = LineHeightStyle.Alignment.Center,
                    trim = LineHeightStyle.Trim.None,
                ),
            ),
            maxLines = 1,
        )
    }
}

/** Simple single-line RN `TextInput` replica used by the settings fields. */
@Composable
internal fun SettingsTextField(
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    placeholder: String = "",
    letterSpacing: Double = 0.0,
    tabularNums: Boolean = false,
    secure: Boolean = false,
    numeric: Boolean = false,
    maxLength: Int? = null,
    enabled: Boolean = true,
    transform: ((String) -> String)? = null,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(10).dp)
    val textShiftPx = with(LocalDensity.current) { (-2f / 3f).dp.toPx() }
    val valueState = remember { mutableStateOf(TextFieldValue(value, TextRange(value.length))) }
    if (valueState.value.text != value) {
        valueState.value = TextFieldValue(value, TextRange(value.length))
    }
    val textStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.whiteTemplate,
        letterSpacing = letterSpacing,
    ).let { style ->
        if (tabularNums) style.copy(fontFeatureSettings = "tnum") else style
    }
    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(sPx(45).dp)
            .clip(shape)
            .background(Color.Transparent)
            .border(1.dp, palette.overlay(0.15f), shape),
        contentAlignment = Alignment.CenterStart,
    ) {
        BasicTextField(
            value = valueState.value,
            onValueChange = { raw ->
                val limited = if (maxLength != null) {
                    raw.text.take(maxLength)
                } else {
                    raw.text
                }
                val out = transform?.invoke(limited) ?: limited
                val caret = if (out == limited) {
                    raw.selection.end.coerceIn(0, out.length)
                } else {
                    mapMaskedSelection(limited, raw.selection.end, out)
                }
                valueState.value = TextFieldValue(out, TextRange(caret))
                if (out != value) onValueChange(out)
            },
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = sPx(16).dp),
            enabled = enabled,
            textStyle = textStyle,
            singleLine = true,
            keyboardOptions = KeyboardOptions(
                keyboardType = when {
                    numeric -> KeyboardType.Number
                    secure -> KeyboardType.Password
                    else -> KeyboardType.Text
                },
            ),
            visualTransformation = if (secure) {
                PasswordVisualTransformation()
            } else {
                VisualTransformation.None
            },
            cursorBrush = SolidColor(palette.greenLight),
            decorationBox = { innerTextField ->
                Box(
                    modifier = Modifier.graphicsLayer { translationY = textShiftPx },
                    contentAlignment = Alignment.CenterStart,
                ) {
                    if (value.isEmpty() && placeholder.isNotEmpty()) {
                        Text(
                            text = placeholder,
                            style = textStyle.copy(color = palette.overlay(0.3f)),
                            maxLines = 1,
                        )
                    }
                    innerTextField()
                }
            },
        )
    }
}
