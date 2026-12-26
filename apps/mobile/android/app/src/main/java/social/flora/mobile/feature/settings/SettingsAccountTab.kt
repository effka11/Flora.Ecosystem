package social.flora.mobile.feature.settings

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.Locale
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.LocalFloraStrings
import social.flora.mobile.feature.feed.FeedAvatar
import social.flora.mobile.feature.feed.feedProfileInitials
import social.flora.ui.rnTextStyle

/** RN `AccountSettingsTab`: avatar, profile fields and the session section. */
@Composable
internal fun SettingsAccountContent(
    strings: FloraStrings,
    draft: SettingsAccountDraft,
    me: SettingsMe,
    avatarPending: SettingsAvatarPendingKind?,
    avatarPreview: ImageBitmap?,
    listPaddingBottom: Dp,
    error: String?,
    success: String?,
    onChangeAvatar: () -> Unit,
    onDeleteAvatar: () -> Unit,
    onLogout: () -> Unit,
    onDraftChange: (SettingsAccountDraft) -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val scrollState = rememberScrollState()
    val serverHasAvatar = !me.avatarUuid.isNullOrBlank()
    val canDelete = canDeleteAvatar(serverHasAvatar, avatarPending)
    val previewBitmap = if (avatarPending == SettingsAvatarPendingKind.UPLOAD) avatarPreview else null
    val initials = remember(draft.displayName, draft.username, me.displayName, me.username) {
        feedProfileInitials(
            draft.displayName.ifBlank { me.displayName },
            draft.username.ifBlank { me.username },
        )
    }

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
            verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
        ) {
            Column(
                modifier = Modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
            ) {
                SettingsSectionTitle(strings.get("mobile.settings_account.avatar"))
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(sPx(105).dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(sPx(30).dp),
                ) {
                    Box(modifier = Modifier.size(sPx(105).dp)) {
                        if (previewBitmap != null) {
                            Image(
                                bitmap = previewBitmap,
                                contentDescription = null,
                                contentScale = ContentScale.Crop,
                                modifier = Modifier
                                    .fillMaxSize()
                                    .clip(CircleShape),
                            )
                        } else {
                            FeedAvatar(
                                initials = initials,
                                avatarSizeDp = sPx(105),
                            )
                        }
                    }
                    Column(
                        modifier = Modifier.weight(1f),
                        verticalArrangement = Arrangement.spacedBy(
                            sPx(5).dp,
                            Alignment.CenterVertically,
                        ),
                    ) {
                        AvatarTextAction(
                            label = strings.get("mobile.settings_account.change_avatar"),
                            primary = true,
                            enabled = true,
                            onClick = onChangeAvatar,
                        )
                        AvatarTextAction(
                            label = strings.get("mobile.settings_account.delete_avatar"),
                            primary = false,
                            enabled = canDelete,
                            onClick = onDeleteAvatar,
                        )
                    }
                }
                if (!error.isNullOrEmpty()) {
                    Text(
                        text = error,
                        style = rnTextStyle(
                            fontSize = 12,
                            weight = FontWeight.Light,
                            color = SettingsDangerText,
                            lineHeight = 17,
                        ),
                    )
                }
                if (!success.isNullOrEmpty()) {
                    Text(
                        text = success,
                        style = rnTextStyle(
                            fontSize = 12,
                            weight = FontWeight.Light,
                            color = palette.greenLight,
                            lineHeight = 17,
                        ),
                    )
                }
            }

            Column(
                modifier = Modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
            ) {
                SettingsSectionTitle(strings.get("mobile.settings_account.personal_info"))
                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                ) {
                    Column(modifier = Modifier.fillMaxWidth()) {
                        SettingsFieldLabel(strings.get("mobile.settings_account.name"))
                        SettingsTextField(
                            value = draft.displayName,
                            onValueChange = { value ->
                                onDraftChange(draft.copy(displayName = value))
                            },
                        )
                    }
                    Column(modifier = Modifier.fillMaxWidth()) {
                        SettingsFieldLabel(strings.get("mobile.settings_account.username"))
                        SettingsTextField(
                            value = draft.username,
                            onValueChange = { value ->
                                val normalized = value
                                    .replace(Regex("^@+"), "")
                                    .lowercase(Locale.ROOT)
                                onDraftChange(draft.copy(username = normalized))
                            },
                        )
                    }
                    BirthDateField(
                        label = strings.get("mobile.settings_account.birth_date"),
                        value = draft.birthDate,
                        onValueChange = { value ->
                            onDraftChange(draft.copy(birthDate = value))
                        },
                    )
                    StatusField(
                        label = strings.get("mobile.settings_account.description"),
                        value = draft.status,
                        onValueChange = { value ->
                            onDraftChange(draft.copy(status = value.take(150)))
                        },
                    )
                }
            }

            Column(
                modifier = Modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
            ) {
                SettingsSectionTitle(strings.get("mobile.settings_account.session"))
                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                ) {
                    Text(
                        text = strings.get("mobile.settings_account.session_hint"),
                        style = rnTextStyle(
                            fontSize = 13,
                            weight = FontWeight.Light,
                            color = palette.gray,
                            lineHeight = 15,
                        ),
                    )
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .heightIn(min = sPx(45).dp)
                            .clip(RoundedCornerShape(sPx(8).dp))
                            .border(
                                width = 1.dp,
                                color = SettingsDangerText.copy(alpha = 0.55f),
                                shape = RoundedCornerShape(sPx(8).dp),
                            )
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                role = Role.Button,
                                onClick = onLogout,
                            ),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = strings.get("mobile.settings_account.logout"),
                            style = rnTextStyle(
                                fontSize = 14,
                                weight = FontWeight.Light,
                                color = SettingsDangerText,
                                letterSpacing = 0.42,
                            ),
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun AvatarTextAction(
    label: String,
    primary: Boolean,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val color = if (primary) palette.greenLight else palette.gray
    val shiftPx = with(LocalDensity.current) { (-1f / 3f).dp.toPx() }
    Box(
        modifier = Modifier
            .graphicsLayer { alpha = if (enabled) 1f else 0.4f }
            .heightIn(min = sPx(40).dp)
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                enabled = enabled,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(vertical = sPx(5).dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(
            text = label,
            modifier = Modifier.graphicsLayer { translationY = shiftPx },
            style = rnTextStyle(
                fontSize = 15,
                weight = FontWeight.Light,
                color = color,
                letterSpacing = 0.45,
            ),
            maxLines = 1,
        )
    }
}

/** RN `BirthDateField`: DD.MM.YYYY mask over ISO `yyyy-MM-dd`. */
@Composable
private fun BirthDateField(
    label: String,
    value: String,
    onValueChange: (String) -> Unit,
) {
    val palette = LocalFloraPalette.current
    var digits by remember { mutableStateOf(isoToBirthDateDigits(value)) }
    var focused by remember { mutableStateOf(false) }
    LaunchedEffect(focused, value) {
        if (!focused) digits = isoToBirthDateDigits(value)
    }
    val displayValue = formatBirthDateDigits(digits)
    val shape = RoundedCornerShape(sPx(10).dp)
    val textShiftPx = with(LocalDensity.current) { (-2f / 3f).dp.toPx() }
    val textStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.whiteTemplate,
        letterSpacing = 0.6,
    ).copy(fontFeatureSettings = "tnum")

    fun commit(raw: String) {
        val next = raw.filter { it in '0'..'9' }.take(8)
        val normalized = filterBirthDateDigits(next, digits)
        digits = normalized
        if (normalized.isEmpty()) {
            onValueChange("")
            return
        }
        if (!isBirthDateDigitsComplete(normalized)) return
        val iso = birthDateDigitsToIso(normalized)
        onValueChange(iso ?: "")
    }

    Column(modifier = Modifier.fillMaxWidth()) {
        SettingsFieldLabel(label)
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(sPx(45).dp)
                .clip(shape)
                .border(1.dp, palette.overlay(0.15f), shape),
            contentAlignment = Alignment.CenterStart,
        ) {
            BasicTextField(
                value = displayValue,
                onValueChange = { raw -> commit(raw) },
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = sPx(16).dp)
                    .onFocusChanged { state ->
                        val wasFocused = focused
                        focused = state.isFocused
                        if (wasFocused && !state.isFocused) {
                            if (digits.isEmpty()) {
                                onValueChange("")
                            } else if (isBirthDateDigitsComplete(digits)) {
                                val iso = birthDateDigitsToIso(digits)
                                onValueChange(iso ?: "")
                                if (iso == null) digits = ""
                            }
                        }
                    },
                textStyle = textStyle,
                singleLine = true,
                cursorBrush = SolidColor(palette.greenLight),
                decorationBox = { innerTextField ->
                    Box(
                        modifier = Modifier.graphicsLayer { translationY = textShiftPx },
                        contentAlignment = Alignment.CenterStart,
                    ) {
                        if (displayValue.isEmpty()) {
                            Text(
                                text = "__.__.____",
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
}

private data class StatusLine(
    val leftPx: Int,
    val topPx: Int,
    val widthPx: Int,
)

/** RN `ProfileStatusField`: multiline textarea with a hairline under each line. */
@Composable
private fun StatusField(
    label: String,
    value: String,
    onValueChange: (String) -> Unit,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val lineHeightDp = sPx(15) * 1.5f
    val padPx = with(density) { sPx(15).dp.roundToPx() }
    val textStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.whiteTemplate,
        lineHeight = 22,
    ).copy(lineHeight = lineHeightDp.sp)
    var lines by remember { mutableStateOf<List<StatusLine>>(emptyList()) }
    val shape = RoundedCornerShape(sPx(10).dp)

    Column(modifier = Modifier.fillMaxWidth()) {
        SettingsFieldLabel(label)
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = sPx(90).dp)
                .clip(shape)
                .border(1.dp, palette.overlay(0.15f), shape),
        ) {
            Text(
                text = value.ifEmpty { " " },
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(sPx(15).dp)
                    .graphicsLayer { alpha = 0f },
                style = textStyle,
                onTextLayout = { result ->
                    val next = (0 until result.lineCount).map { index ->
                        val left = result.getLineLeft(index)
                        val right = result.getLineRight(index)
                        val top = result.getLineTop(index)
                        val bottom = result.getLineBottom(index)
                        StatusLine(
                            leftPx = padPx + left.toInt(),
                            topPx = padPx + bottom.toInt(),
                            widthPx = (right - left).toInt().coerceAtLeast(0),
                        ).also { _ -> top.toInt() }
                    }
                    lines = next
                },
            )
            BasicTextField(
                value = value,
                onValueChange = { raw -> onValueChange(raw.take(150)) },
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(sPx(16).dp),
                textStyle = textStyle,
                singleLine = false,
                cursorBrush = SolidColor(palette.greenLight),
            )
            lines.forEach { line ->
                Box(
                    modifier = Modifier
                        .offset { IntOffset(line.leftPx, line.topPx) }
                        .width(with(density) { line.widthPx.toDp() })
                        .height(1.dp)
                        .background(palette.overlay(0.08f)),
                )
            }
        }
    }
}
