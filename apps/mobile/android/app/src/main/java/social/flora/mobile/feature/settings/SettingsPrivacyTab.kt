package social.flora.mobile.feature.settings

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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle

/** RN `PrivacySettingsTab`: profile visibility, interaction, online and blocklist. */
@Composable
internal fun SettingsPrivacyContent(
    strings: FloraStrings,
    draft: SettingsPrivacyDraft,
    listPaddingBottom: Dp,
    saveError: String?,
    saveSuccess: String?,
    fixtureMode: Boolean,
    api: SettingsApi,
    onDraftChange: (SettingsPrivacyDraft) -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val scrollState = rememberScrollState()
    var blocklistOpen by remember { mutableStateOf(false) }
    val visibilityOptions = PrivacyVisibility.entries.map {
        SettingsSelectOption(it.value, strings.get(it.labelKey))
    }
    val messagesOptions = MessagesFrom.entries.map {
        SettingsSelectOption(it.value, strings.get(it.labelKey))
    }
    val onlineOptions = OnlineVisibility.entries.map {
        SettingsSelectOption(it.value, strings.get(it.labelKey))
    }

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
                    SettingsSectionTitle(strings.get("mobile.settings_privacy.profile_visibility"))
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                    ) {
                        SettingsSelectField(
                            label = strings.get("mobile.settings_privacy.who_sees_friends"),
                            value = draft.friendsVisibility.value,
                            options = visibilityOptions,
                            onSelect = { value ->
                                onDraftChange(
                                    draft.copy(
                                        friendsVisibility = PrivacyVisibility.fromValue(
                                            value,
                                            draft.friendsVisibility,
                                        ),
                                    ),
                                )
                            },
                        )
                        SettingsSelectField(
                            label = strings.get("mobile.settings_privacy.who_sees_subscriptions"),
                            value = draft.subscriptionsVisibility.value,
                            options = visibilityOptions,
                            onSelect = { value ->
                                onDraftChange(
                                    draft.copy(
                                        subscriptionsVisibility = PrivacyVisibility.fromValue(
                                            value,
                                            draft.subscriptionsVisibility,
                                        ),
                                    ),
                                )
                            },
                        )
                        SettingsSelectField(
                            label = strings.get("mobile.settings_privacy.who_sees_posts"),
                            value = draft.postsVisibility.value,
                            options = visibilityOptions,
                            onSelect = { value ->
                                onDraftChange(
                                    draft.copy(
                                        postsVisibility = PrivacyVisibility.fromValue(
                                            value,
                                            draft.postsVisibility,
                                        ),
                                    ),
                                )
                            },
                        )
                        SettingsSelectField(
                            label = strings.get("mobile.settings_privacy.who_sees_likes"),
                            value = draft.likesVisibility.value,
                            options = visibilityOptions,
                            onSelect = { value ->
                                onDraftChange(
                                    draft.copy(
                                        likesVisibility = PrivacyVisibility.fromValue(
                                            value,
                                            draft.likesVisibility,
                                        ),
                                    ),
                                )
                            },
                        )
                        SettingsSelectField(
                            label = strings.get("mobile.settings_privacy.who_sees_reposts"),
                            value = draft.repostsVisibility.value,
                            options = visibilityOptions,
                            onSelect = { value ->
                                onDraftChange(
                                    draft.copy(
                                        repostsVisibility = PrivacyVisibility.fromValue(
                                            value,
                                            draft.repostsVisibility,
                                        ),
                                    ),
                                )
                            },
                        )
                    }
                }

                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
                ) {
                    SettingsSectionTitle(strings.get("mobile.settings_privacy.interaction"))
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                    ) {
                        SettingsSelectField(
                            label = strings.get("mobile.settings_privacy.who_can_message"),
                            value = draft.messagesFrom.value,
                            options = messagesOptions,
                            onSelect = { value ->
                                onDraftChange(draft.copy(messagesFrom = MessagesFrom.fromValue(value)))
                            },
                        )
                        SettingsSelectField(
                            label = strings.get("mobile.settings_privacy.who_can_comment"),
                            value = draft.commentsFrom.value,
                            options = visibilityOptions,
                            onSelect = { value ->
                                onDraftChange(
                                    draft.copy(
                                        commentsFrom = PrivacyVisibility.fromValue(
                                            value,
                                            draft.commentsFrom,
                                        ),
                                    ),
                                )
                            },
                        )
                    }
                }

                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
                ) {
                    SettingsSectionTitle(strings.get("mobile.settings_privacy.online_visibility"))
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                    ) {
                        SettingsSelectField(
                            label = strings.get("mobile.settings_privacy.online_for_friends"),
                            value = draft.onlineFriends.value,
                            options = onlineOptions,
                            onSelect = { value ->
                                onDraftChange(
                                    draft.copy(
                                        onlineFriends = OnlineVisibility.fromValue(
                                            value,
                                            draft.onlineFriends,
                                        ),
                                    ),
                                )
                            },
                        )
                        SettingsSelectField(
                            label = strings.get("mobile.settings_privacy.online_for_strangers"),
                            value = draft.onlineStrangers.value,
                            options = onlineOptions,
                            onSelect = { value ->
                                onDraftChange(
                                    draft.copy(
                                        onlineStrangers = OnlineVisibility.fromValue(
                                            value,
                                            draft.onlineStrangers,
                                        ),
                                    ),
                                )
                            },
                        )
                    }
                }

                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
                ) {
                    SettingsSectionTitle(strings.get("mobile.settings_privacy.blocklist"))
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                    ) {
                        SettingsCardDescription(
                            strings.get("mobile.settings_privacy.blocklist_description"),
                        )
                        Text(
                            text = strings.get("mobile.settings_privacy.blocklist_manage"),
                            modifier = Modifier
                                .heightIn(min = sPx(40).dp)
                                .clickable(
                                    interactionSource = remember { MutableInteractionSource() },
                                    indication = null,
                                    role = Role.Button,
                                    onClick = { blocklistOpen = true },
                                )
                                .padding(vertical = sPx(5).dp),
                            style = rnTextStyle(
                                fontSize = 15,
                                weight = FontWeight.Light,
                                color = palette.greenLight,
                                letterSpacing = 0.45,
                            ),
                        )
                    }
                }
            }
        }

        if (blocklistOpen) {
            SettingsBlocklistModal(
                strings = strings,
                fixtureMode = fixtureMode,
                api = api,
                onClose = { blocklistOpen = false },
            )
        }
    }
}

/** RN `SettingsBlocklistModal`: add/remove blocked users by username. */
@Composable
private fun SettingsBlocklistModal(
    strings: FloraStrings,
    fixtureMode: Boolean,
    api: SettingsApi,
    onClose: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val scope = rememberCoroutineScope()
    var entries by remember { mutableStateOf<List<SettingsBlocklistEntry>>(emptyList()) }
    var loading by remember { mutableStateOf(true) }
    var usernameInput by remember { mutableStateOf("") }
    var busyUsername by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    val cardShape = RoundedCornerShape(sPx(15).dp)
    val rowShape = RoundedCornerShape(sPx(8).dp)
    val addShape = RoundedCornerShape(sPx(8).dp)
    val danger = SettingsDangerText

    LaunchedEffect(Unit) {
        if (fixtureMode) {
            entries = SettingsFixture.blocklist()
            loading = false
        } else {
            loading = true
            error = null
            val loaded = api.getBlocklist()
            if (loaded == null) {
                entries = emptyList()
                error = strings.get("mobile.settings_privacy.blocklist_load_error")
            } else {
                entries = loaded
            }
            loading = false
        }
    }

    fun block() {
        val username = usernameInput.trim().replace(Regex("^@+"), "")
        if (username.isEmpty()) {
            error = strings.get("mobile.settings_privacy.blocklist_username_required")
            return
        }
        busyUsername = username
        error = null
        scope.launch {
            val ok = if (fixtureMode) {
                val already = entries.any { it.username == username }
                if (!already) {
                    entries = entries + SettingsBlocklistEntry(
                        userUuid = "local-$username",
                        username = username,
                        displayName = username,
                    )
                }
                true
            } else {
                api.blockUser(username)
            }
            if (ok) {
                usernameInput = ""
                if (!fixtureMode) {
                    val loaded = api.getBlocklist()
                    if (loaded != null) entries = loaded
                }
            } else {
                error = strings.get("mobile.settings_privacy.blocklist_block_error")
            }
            busyUsername = null
        }
    }

    fun unblock(username: String) {
        val nick = username.trim().replace(Regex("^@+"), "")
        if (nick.isEmpty()) return
        busyUsername = nick
        error = null
        scope.launch {
            val ok = if (fixtureMode) {
                entries = entries.filterNot { it.username == nick }
                true
            } else {
                api.unblockUser(nick)
            }
            if (ok) {
                if (!fixtureMode) {
                    val loaded = api.getBlocklist()
                    if (loaded != null) entries = loaded
                }
            } else {
                error = strings.get("mobile.settings_privacy.blocklist_unblock_error")
            }
            busyUsername = null
        }
    }

    SettingsModal(onDismiss = onClose) {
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
                    .clip(cardShape)
                    .background(palette.surfaceElevated)
                    .border(1.dp, palette.border, cardShape)
                    .padding(sPx(30).dp),
                verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
                ) {
                    Text(
                        text = strings.get("mobile.settings_privacy.blocklist"),
                        modifier = Modifier.weight(1f),
                        style = rnTextStyle(
                            fontSize = 18,
                            weight = FontWeight.Light,
                            color = palette.whiteTemplate,
                            letterSpacing = 0.54,
                        ),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Box(
                        modifier = Modifier
                            .size(sPx(36).dp)
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                role = Role.Button,
                                onClick = onClose,
                            )
                            .semantics { contentDescription = strings.get("mobile.common.close") },
                        contentAlignment = Alignment.Center,
                    ) {
                        Ionicon(name = "close", size = sPx(22).sp, color = palette.gray)
                    }
                }
                Text(
                    text = strings.get("mobile.settings_privacy.blocklist_modal_body"),
                    style = rnTextStyle(
                        fontSize = 14,
                        weight = FontWeight.Light,
                        color = palette.gray,
                        lineHeight = 20,
                    ),
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
                ) {
                    SettingsTextField(
                        value = usernameInput,
                        onValueChange = {
                            usernameInput = it
                            error = null
                        },
                        modifier = Modifier.weight(1f),
                        placeholder = strings.get("mobile.settings_privacy.blocklist_username_placeholder"),
                    )
                    Box(
                        modifier = Modifier
                            .heightIn(min = sPx(45).dp)
                            .widthIn(min = sPx(72).dp)
                            .clip(addShape)
                            .background(palette.greenLight)
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                enabled = busyUsername == null,
                                role = Role.Button,
                                onClick = { block() },
                            )
                            .padding(horizontal = sPx(15).dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        val busyAdd = busyUsername != null &&
                            busyUsername == usernameInput.trim().replace(Regex("^@+"), "")
                        if (busyAdd) {
                            CircularProgressIndicator(
                                color = palette.bg,
                                strokeWidth = 2.dp,
                                modifier = Modifier.size(sPx(18).dp),
                            )
                        } else {
                            Text(
                                text = strings.get("mobile.settings_privacy.blocklist_block"),
                                style = rnTextStyle(
                                    fontSize = 14,
                                    weight = FontWeight.Normal,
                                    color = palette.bg,
                                    subpixel = true,
                                ),
                            )
                        }
                    }
                }
                val modalError = error
                if (!modalError.isNullOrEmpty()) {
                    SettingsFeedbackText(modalError, error = true)
                }
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(max = sPx(280).dp)
                        .verticalScroll(rememberScrollState()),
                ) {
                    if (loading) {
                        Box(
                            modifier = Modifier.fillMaxWidth().padding(vertical = sPx(30).dp),
                            contentAlignment = Alignment.Center,
                        ) {
                            CircularProgressIndicator(
                                color = palette.greenLight,
                                strokeWidth = 2.dp,
                                modifier = Modifier.size(sPx(22).dp),
                            )
                        }
                    } else if (entries.isEmpty()) {
                        Text(
                            text = strings.get("mobile.settings_privacy.blocklist_empty"),
                            modifier = Modifier.padding(vertical = sPx(15).dp),
                            style = rnTextStyle(
                                fontSize = 14,
                                weight = FontWeight.Light,
                                color = palette.gray,
                            ),
                        )
                    } else {
                        entries.forEach { entry ->
                            val nick = entry.username.replace(Regex("^@+"), "")
                            val label = entry.displayName.ifBlank { nick }.ifBlank { "Пользователь" }
                            val busy = busyUsername == nick
                            Column(modifier = Modifier.fillMaxWidth()) {
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(vertical = sPx(10).dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
                                ) {
                                    Column(
                                        modifier = Modifier.weight(1f),
                                        verticalArrangement = Arrangement.spacedBy(sPx(2).dp),
                                    ) {
                                        Text(
                                            text = label,
                                            style = rnTextStyle(
                                                fontSize = 15,
                                                weight = FontWeight.Light,
                                                color = palette.whiteTemplate,
                                            ),
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                        if (nick.isNotEmpty()) {
                                            Text(
                                                text = "@$nick",
                                                style = rnTextStyle(
                                                    fontSize = 13,
                                                    weight = FontWeight.Light,
                                                    color = palette.gray,
                                                ),
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                        }
                                    }
                                    Box(
                                        modifier = Modifier
                                            .heightIn(min = sPx(36).dp)
                                            .widthIn(min = sPx(88).dp)
                                            .clip(rowShape)
                                            .background(danger.copy(alpha = 0.15f))
                                            .clickable(
                                                interactionSource = remember { MutableInteractionSource() },
                                                indication = null,
                                                enabled = busy || nick.isNotEmpty(),
                                                role = Role.Button,
                                                onClick = { unblock(nick) },
                                            )
                                            .padding(horizontal = sPx(15).dp),
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        if (busy) {
                                            CircularProgressIndicator(
                                                color = danger,
                                                strokeWidth = 2.dp,
                                                modifier = Modifier.size(sPx(18).dp),
                                            )
                                        } else {
                                            Text(
                                                text = strings.get("mobile.settings_privacy.blocklist_unblock"),
                                                style = rnTextStyle(
                                                    fontSize = 13,
                                                    weight = FontWeight.Light,
                                                    color = danger,
                                                ),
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
                            }
                        }
                    }
                }
            }
        }
    }
}
