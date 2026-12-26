package social.flora.mobile.feature.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.mobile.feature.communities.RnSwitch
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle

/** RN `NotificationsSettingsTab`: channels, quiet mode and the event matrix. */
@Composable
internal fun SettingsNotificationsContent(
    strings: FloraStrings,
    draft: SettingsNotificationsDraft,
    listPaddingBottom: Dp,
    saveError: String?,
    saveSuccess: String?,
    fixtureMode: Boolean,
    onDraftChange: (SettingsNotificationsDraft) -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val scrollState = rememberScrollState()
    var showMessageText by remember { mutableStateOf(SettingsFixture.showMessageText()) }
    var pushDeniedMeta by remember { mutableStateOf(false) }

    val pushValue = if (fixtureMode) draft.pushEnabled else draft.pushEnabled

    Box(modifier = modifier.fillMaxSize()) {
        Column(
            modifier = Modifier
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
                if (!saveError.isNullOrEmpty()) SettingsFeedbackText(saveError, error = true)
                if (!saveSuccess.isNullOrEmpty()) {
                    SettingsFeedbackText(saveSuccess, error = false, success = true)
                }

                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
                ) {
                    SettingsSectionTitle(strings.get("mobile.settings_notifications.channels"))
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                    ) {
                        SettingsToggleCard(
                            title = strings.get("mobile.settings_notifications.push"),
                            description = strings.get("mobile.settings_notifications.push_description"),
                            checked = pushValue,
                            onCheckedChange = { value ->
                                pushDeniedMeta = false
                                onDraftChange(draft.copy(pushEnabled = value))
                            },
                            footer = if (pushDeniedMeta) {
                                strings.get("mobile.settings_notifications.permission_denied")
                            } else {
                                null
                            },
                        )
                        SettingsToggleCard(
                            title = strings.get("mobile.settings_notifications.email"),
                            description = strings.get("mobile.settings_notifications.email_description"),
                            checked = draft.emailEnabled,
                            onCheckedChange = { value ->
                                onDraftChange(draft.copy(emailEnabled = value))
                            },
                        )
                        SettingsToggleCard(
                            title = strings.get("mobile.settings_notifications.show_message_text"),
                            description = strings.get("mobile.settings_notifications.show_message_text_hint"),
                            checked = showMessageText,
                            onCheckedChange = { value -> showMessageText = value },
                        )
                    }
                }

                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
                ) {
                    SettingsSectionTitle(strings.get("mobile.settings_notifications.quiet_mode"))
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                    ) {
                        QuietModeCard(
                            strings = strings,
                            draft = draft,
                            onDraftChange = onDraftChange,
                        )
                    }
                }

                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
                ) {
                    SettingsSectionTitle(strings.get("mobile.settings_notifications.matrix"))
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                    ) {
                        NotificationMatrix(
                            strings = strings,
                            draft = draft,
                            onDraftChange = onDraftChange,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun QuietModeCard(
    strings: FloraStrings,
    draft: SettingsNotificationsDraft,
    onDraftChange: (SettingsNotificationsDraft) -> Unit,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(12).dp)
    Column(
        modifier = Modifier
            .fillMaxWidth()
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
        verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
        ) {
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
            ) {
                SettingsCardTitle(strings.get("mobile.settings_notifications.quiet_schedule"))
                SettingsCardDescription(strings.get("mobile.settings_notifications.quiet_schedule_hint"))
            }
            RnSwitch(
                checked = draft.quietMode,
                onCheckedChange = { value -> onDraftChange(draft.copy(quietMode = value)) },
                trackChecked = palette.greenDark,
                trackUnchecked = palette.surface,
                thumbChecked = palette.whiteTemplate,
                thumbUnchecked = palette.whiteTemplate,
            )
        }
        if (draft.quietMode) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = sPx(5).dp),
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(1.dp)
                        .background(palette.overlay(0.08f)),
                )
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(top = sPx(5).dp),
                    verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            SettingsFieldLabel(strings.get("mobile.settings_notifications.quiet_from"))
                            SettingsTextField(
                                value = draft.quietFrom,
                                onValueChange = { raw ->
                                    onDraftChange(draft.copy(quietFrom = raw))
                                },
                                placeholder = "23:00",
                                transform = ::maskQuietTimeInput,
                            )
                        }
                        Column(modifier = Modifier.weight(1f)) {
                            SettingsFieldLabel(strings.get("mobile.settings_notifications.quiet_to"))
                            SettingsTextField(
                                value = draft.quietTo,
                                onValueChange = { raw ->
                                    onDraftChange(draft.copy(quietTo = raw))
                                },
                                placeholder = "08:00",
                                transform = ::maskQuietTimeInput,
                            )
                        }
                    }
                    SettingsConfirmCheck(
                        checked = draft.quietAllowImportant,
                        label = strings.get("mobile.settings_notifications.quiet_important"),
                        onChange = { value ->
                            onDraftChange(draft.copy(quietAllowImportant = value))
                        },
                    )
                }
            }
        }
    }
}

@Composable
private fun NotificationMatrix(
    strings: FloraStrings,
    draft: SettingsNotificationsDraft,
    onDraftChange: (SettingsNotificationsDraft) -> Unit,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(12).dp)
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(palette.overlay(0.02f))
            .border(1.dp, palette.overlay(0.08f), shape)
            .padding(1.dp),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = sPx(15).dp, vertical = sPx(10).dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(sPx(5).dp),
        ) {
            Box(modifier = Modifier.weight(1.4f)) {
                Text(
                    text = strings.get("mobile.settings_notifications.event"),
                    style = rnTextStyle(
                        fontSize = 11,
                        weight = FontWeight.Light,
                        color = palette.gray,
                        lineHeight = 14,
                        includeFontPadding = false,
                        textAlign = TextAlign.Center,
                    ),
                    textAlign = TextAlign.Center,
                    maxLines = 1,
                )
            }
            NotificationChannelKey.entries.forEach { channel ->
                Box(
                    modifier = Modifier.weight(1f),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = strings.get(channel.labelKey),
                        style = rnTextStyle(
                            fontSize = 11,
                            weight = FontWeight.Light,
                            color = palette.gray,
                            lineHeight = 14,
                            includeFontPadding = false,
                            textAlign = TextAlign.Center,
                        ),
                        textAlign = TextAlign.Center,
                        maxLines = 1,
                    )
                }
            }
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(1.dp)
                .background(palette.overlay(0.08f)),
        )
        NotificationEventKey.entries.forEachIndexed { index, event ->
            val row = draft.events[event] ?: NotificationEventRow(true, true, false)
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = sPx(15).dp, vertical = sPx(10).dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(sPx(5).dp),
            ) {
                Box(modifier = Modifier.weight(1.4f)) {
                    Text(
                        text = strings.get(event.labelKey),
                        style = rnTextStyle(
                            fontSize = 13,
                            weight = FontWeight.Light,
                            color = palette.whiteTemplate,
                            lineHeight = 18,
                            includeFontPadding = false,
                        ),
                    )
                }
                NotificationChannelKey.entries.forEach { channel ->
                    Box(
                        modifier = Modifier.weight(1f),
                        contentAlignment = Alignment.Center,
                    ) {
                        MatrixCheck(
                            checked = row.get(channel),
                            onToggle = {
                                val nextEvents = draft.events.toMutableMap()
                                nextEvents[event] = row.withChannel(channel, !row.get(channel))
                                onDraftChange(draft.copy(events = nextEvents))
                            },
                        )
                    }
                }
            }
            if (index < NotificationEventKey.entries.lastIndex) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(1.dp)
                        .background(palette.overlay(0.08f)),
                )
            }
        }
    }
}

@Composable
private fun MatrixCheck(checked: Boolean, onToggle: () -> Unit) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(6).dp)
    Box(
        modifier = Modifier
            .size(sPx(22).dp)
            .clip(shape)
            .background(if (checked) palette.overlay(0.15f) else androidx.compose.ui.graphics.Color.Transparent)
            .border(
                1.dp,
                if (checked) palette.overlay(0.55f) else palette.overlay(0.15f),
                shape,
            )
            .toggleable(
                value = checked,
                enabled = true,
                role = Role.Checkbox,
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onValueChange = { onToggle() },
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
}
