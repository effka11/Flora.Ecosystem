package social.flora.mobile.feature.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.design.FloraPalette
import social.flora.design.FloraThemeId
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.LocalFloraStrings
import social.flora.i18n.format
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle

/** RN `CustomizationSettingsTab`: «Тема» section with the three theme cards. */
@Composable
internal fun SettingsCustomizationContent(
    strings: FloraStrings,
    selectedTheme: FloraThemeId,
    listPaddingBottom: Dp,
    onSelectTheme: (FloraThemeId) -> Unit,
    modifier: Modifier = Modifier,
) {
    val scrollState = rememberScrollState()
    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(scrollState)
            .padding(
                start = sPx(15).dp,
                end = sPx(15).dp,
                top = sPx(15).dp,
                bottom = listPaddingBottom,
            ),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = sPx(15).dp),
        ) {
            Column(
                modifier = Modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
            ) {
                SettingsSectionTitle(strings.get("mobile.settings_customization.theme"))
                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                ) {
                    FloraThemeId.ALL.forEach { themeId ->
                        ThemeOptionCard(
                            themeId = themeId,
                            selected = themeId == selectedTheme,
                            strings = strings,
                            onSelect = onSelectTheme,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun ThemeOptionCard(
    themeId: FloraThemeId,
    selected: Boolean,
    strings: FloraStrings,
    onSelect: (FloraThemeId) -> Unit,
) {
    val palette = LocalFloraPalette.current
    val optionPalette = remember(themeId) { FloraPalette.forTheme(themeId) }
    val density = LocalDensity.current
    val titleShiftPx = with(density) { (-4f / 3f).dp.toPx() }
    val descriptionShiftPx = with(density) { (1f / 3f).dp.toPx() }
    val title = strings.get(themeId.labelKey)
    val description = strings.get(themeId.descriptionKey)
    val shape = RoundedCornerShape(sPx(12).dp)
    val borderColor = if (selected) palette.accent else palette.overlay(0.15f)
    val backgroundColor = if (selected) palette.overlay(0.06f) else palette.overlay(0.02f)
    val themeDescription = strings.format(
        "mobile.settings_customization.theme_label",
        "theme" to title,
    )
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(backgroundColor)
            .border(1.dp, borderColor, shape)
            .selectable(
                selected = selected,
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                role = Role.RadioButton,
                onClick = { onSelect(themeId) },
            )
            .semantics { contentDescription = themeDescription }
            .padding(sPx(16).dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(30).dp),
    ) {
        ThemePreview(palette = optionPalette)
        Column(
            modifier = Modifier
                .weight(1f)
                .heightIn(min = sPx(50).dp),
            verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
        ) {
            // RN renders the 15 dp line box tighter than Compose's font metrics:
            // keep the fixed 15 dp slot and nudge the glyphs to the RN baseline.
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(sPx(15).dp)
                    .clipToBounds(),
            ) {
                Text(
                    text = title,
                    modifier = Modifier
                        .wrapContentHeight(
                            unbounded = true,
                            align = Alignment.Top,
                        )
                        .graphicsLayer { translationY = titleShiftPx },
                    style = rnTextStyle(
                        fontSize = 15,
                        weight = FontWeight.Normal,
                        color = palette.whiteTemplate,
                        letterSpacing = 0.45,
                        lineHeight = 15,
                        includeFontPadding = false,
                        subpixel = true,
                        lineHeightStyle = LineHeightStyle(
                            alignment = LineHeightStyle.Alignment.Center,
                            trim = LineHeightStyle.Trim.None,
                        ),
                    ),
                    maxLines = 1,
                )
            }
            Text(
                text = description,
                modifier = Modifier
                    .fillMaxWidth()
                    .graphicsLayer { translationY = descriptionShiftPx },
                style = rnTextStyle(
                    fontSize = 12,
                    weight = FontWeight.Light,
                    color = palette.gray,
                    letterSpacing = 0.3,
                    lineHeight = 15,
                    includeFontPadding = false,
                    lineHeightStyle = LineHeightStyle(
                        alignment = LineHeightStyle.Alignment.Center,
                        trim = LineHeightStyle.Trim.None,
                    ),
                ),
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Box(
            modifier = Modifier.width(sPx(20).dp),
            contentAlignment = Alignment.Center,
        ) {
            if (selected) {
                Ionicon(
                    name = "checkmark",
                    size = sPx(20).sp,
                    color = palette.accent,
                )
            }
        }
    }
}

@Composable
private fun ThemePreview(palette: FloraPalette) {
    val shape = RoundedCornerShape(sPx(6).dp)
    val border = palette.whiteTemplate.copy(alpha = 0.10f)
    val lineColor = palette.whiteTemplate.copy(alpha = 0.10f)
    val borderColor = palette.whiteTemplate.copy(alpha = 0.08f)
    // RN draws the 1 dp border inset with an anti-aliased outer edge:
    // the outer pixel is the preview bg at ~20% over the card, the next 2 px
    // are the full 8% border.
    val ringBase = borderColor.compositeOver(palette.bg)
    val outerRingBg = ringBase.copy(alpha = 0.196f)
    val borderShape = RoundedCornerShape(sPx(6).dp - (1f / 3f).dp)
    val contentShape = RoundedCornerShape(sPx(6).dp - sPx(1).dp)
    val strokeRadius = sPx(6).dp - (2f / 3f).dp
    Box(
        modifier = Modifier
            .size(width = sPx(76).dp, height = sPx(48).dp)
            .background(outerRingBg, shape)
            .border(width = (1f / 3f).dp, color = borderColor, shape = shape),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding((1f / 3f).dp)
                .clip(borderShape)
                .background(palette.bg)
                .drawBehind {
                    val stroke = (2f / 3f).dp.toPx()
                    drawRoundRect(
                        color = borderColor,
                        topLeft = Offset(stroke / 2f, stroke / 2f),
                        size = androidx.compose.ui.geometry.Size(
                            width = size.width - stroke,
                            height = size.height - stroke,
                        ),
                        cornerRadius = androidx.compose.ui.geometry.CornerRadius(
                            x = strokeRadius.toPx(),
                            y = strokeRadius.toPx(),
                        ),
                        style = androidx.compose.ui.graphics.drawscope.Stroke(width = stroke),
                    )
                },
        ) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .padding((2f / 3f).dp)
                    .clip(contentShape),
            ) {
            Row(
                modifier = Modifier
                    .fillMaxSize(),
            ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth(0.30f)
                    .fillMaxHeight()
                    .background(palette.reserveSurfaceThem)
                    .drawBehind {
                        val stroke = 1.dp.toPx()
                        drawLine(
                            color = border,
                            start = Offset(size.width - stroke / 2f, 0f),
                            end = Offset(size.width - stroke / 2f, size.height),
                            strokeWidth = stroke,
                        )
                    },
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(start = sPx(4).dp, top = sPx(4).dp, bottom = sPx(4).dp, end = sPx(5).dp),
                    verticalArrangement = Arrangement.spacedBy(sPx(3).dp),
                ) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(sPx(2).dp)
                            .clip(RoundedCornerShape(sPx(1).dp))
                            .background(lineColor),
                    )
                    Box(
                        modifier = Modifier
                            .fillMaxWidth(0.60f)
                            .height(sPx(2).dp)
                            .clip(RoundedCornerShape(sPx(1).dp))
                            .background(lineColor),
                    )
                }
            }
            Column(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .padding(sPx(4).dp),
                verticalArrangement = Arrangement.spacedBy(sPx(3).dp),
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(sPx(6).dp)
                        .clip(RoundedCornerShape(sPx(3).dp))
                        .background(palette.reserveSubstrateGrayMuted),
                )
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(sPx(6).dp),
                    contentAlignment = Alignment.CenterEnd,
                ) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth(0.55f)
                            .height(sPx(6).dp)
                            .clip(RoundedCornerShape(sPx(3).dp))
                            .background(palette.greenDark),
                    )
                }
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(sPx(6).dp),
                    contentAlignment = Alignment.CenterStart,
                ) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth(0.40f)
                            .height(sPx(6).dp)
                            .clip(RoundedCornerShape(sPx(3).dp))
                            .background(palette.reserveSubstrateGrayMuted),
                    )
                }
            }
            }
        }
    }
}
}
