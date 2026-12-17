package social.flora.mobile.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraAvatar
import social.flora.mobile.shell.chrome.FloraChipStrip
import social.flora.mobile.shell.chrome.FloraChrome
import social.flora.mobile.shell.chrome.floraAvatarInitials

/**
 * Hoisted header/save state of the `settings` hub (`FloraShellApp.kt` owns one
 * instance per screen). The source header enables discard and save only when
 * the draft is dirty and no save is running (`!dirty || saving` disables both);
 * save also renders a busy spinner while [saving] holds.
 */
@Stable
internal class FloraSettingsScreenState {
    var dirty: Boolean by mutableStateOf(false)
    var saving: Boolean by mutableStateOf(false)
    var onDiscard: (() -> Unit)? = null
    var onSave: (() -> Unit)? = null
}

/** Sections of the `settings` hub, in `SETTINGS_SECTIONS` order of `settings/index.tsx`. */
internal enum class FloraSettingsSection(
    val labelRes: Int,
    val descriptionRes: Int,
) {
    Account(
        R.string.flora_shell_settings_account_label,
        R.string.flora_shell_settings_account_description,
    ),
    Privacy(
        R.string.flora_shell_settings_privacy_label,
        R.string.flora_shell_settings_privacy_description,
    ),
    Security(
        R.string.flora_shell_settings_security_label,
        R.string.flora_shell_settings_security_description,
    ),
    Notifications(
        R.string.flora_shell_settings_notifications_label,
        R.string.flora_shell_settings_notifications_description,
    ),
    Updates(
        R.string.flora_shell_settings_updates_label,
        R.string.flora_shell_settings_updates_description,
    ),
    Feed(
        R.string.flora_shell_settings_feed_label,
        R.string.flora_shell_settings_feed_description,
    ),
    Customization(
        R.string.flora_shell_settings_customization_label,
        R.string.flora_shell_settings_customization_description,
    ),
}

/**
 * Static fixture of the account page fields (`account_settings_tab.tsx`). The
 * debug shell has no session data plane, so both values start empty.
 */
internal data class FloraSettingsAccountDraft(
    val displayName: String = "",
    val username: String = "",
)

internal val settingsAccountInitialDraft = FloraSettingsAccountDraft()

/** Pure state of the account page fixture: draft values, dirty flag and save busy flag. */
internal data class FloraSettingsAccountState(
    val initial: FloraSettingsAccountDraft = settingsAccountInitialDraft,
    val draft: FloraSettingsAccountDraft = settingsAccountInitialDraft,
    val dirty: Boolean = false,
    val saving: Boolean = false,
)

internal fun settingsInitialAccountState(): FloraSettingsAccountState = FloraSettingsAccountState()

private val SettingsUsernamePrefix = Regex("^@+")

/** Source `updateAccount({ username: value.replace(/^@+/, "").toLowerCase() })`. */
internal fun settingsUsernameValue(raw: String): String =
    raw.replace(SettingsUsernamePrefix, "").lowercase()

internal fun settingsEditDisplayName(
    state: FloraSettingsAccountState,
    value: String,
): FloraSettingsAccountState {
    val next = state.draft.copy(displayName = value)
    return state.copy(draft = next, dirty = next != state.initial)
}

internal fun settingsEditUsername(
    state: FloraSettingsAccountState,
    value: String,
): FloraSettingsAccountState {
    val next = state.draft.copy(username = settingsUsernameValue(value))
    return state.copy(draft = next, dirty = next != state.initial)
}

/** Discard restores the fixture values and clears both dirty and saving. */
internal fun settingsDiscardAccount(
    state: FloraSettingsAccountState,
): FloraSettingsAccountState = state.copy(
    draft = state.initial,
    dirty = false,
    saving = false,
)

/** Save accepts only a dirty idle draft: it commits the draft, clears dirty and raises the busy flag. */
internal fun settingsRequestSave(
    state: FloraSettingsAccountState,
): FloraSettingsAccountState {
    if (!settingsHeaderSaveEnabled(state.dirty, state.saving)) return state
    return state.copy(initial = state.draft, dirty = false, saving = true)
}

internal fun settingsFinishSave(
    state: FloraSettingsAccountState,
): FloraSettingsAccountState = state.copy(saving = false)

/** Source `discardAction.disabled = !settingsDirty || settingsSaving`. */
internal fun settingsHeaderDiscardEnabled(dirty: Boolean, saving: Boolean): Boolean =
    dirty && !saving

/** Source `saveAction.disabled = !settingsDirty || settingsSaving`. */
internal fun settingsHeaderSaveEnabled(dirty: Boolean, saving: Boolean): Boolean =
    dirty && !saving

/** Source `saveAction.busy = settingsSaving`. */
internal fun settingsHeaderSaveBusy(saving: Boolean): Boolean = saving

/** Source empty-search hint; search is disabled in the settings header, so this stays fixture-only. */
internal fun settingsEmptySearchMessageRes(): Int = R.string.flora_shell_settings_empty_search

/** Declared boxes of `design/layout/mobile/settings.json`, in fine cells. */
internal object FloraShellSettingsGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val SEARCH_TOP = 18
    const val SEARCH_HEIGHT = 7
    const val SEARCH_GAP = SEARCH_TOP - CONTENT_TOP

    const val SECTIONS_TOP = 25
    const val SECTIONS_HEIGHT = 124
    const val SECTIONS_GAP = SECTIONS_TOP - (SEARCH_TOP + SEARCH_HEIGHT)

    /** Number of source `SETTINGS_SECTIONS` pages (chips) in the hub. */
    const val SECTION_COUNT = 7
}

/** Box ids of `design/layout/mobile/settings.json` exposed as Compose test tags. */
internal object FloraShellSettingsTags {
    const val SEARCH = "search"
    const val SECTIONS = "sections"
}

private val SettingsPagePadding = 15.dp
private val SettingsPageGap = 30.dp
private val SettingsTabBodyTop = 15.dp
private val SettingsFieldsGap = 15.dp
private val SettingsSectionContentGap = 30.dp
private val SettingsSectionTitleBottom = 14.dp
private val SettingsTextActionGap = 5.dp
private val SettingsTextActionMinHeight = 40.dp
private val SettingsTextFieldHeight = 45.dp
private val SettingsTextFieldRadius = 10.dp
private val SettingsFieldLabelHeight = 30.dp
private val SettingsFieldLabelInset = 2.dp
private val SettingsFieldLabelBottom = 5.dp
private val SettingsInputHorizontalPadding = 15.dp
private val SettingsAvatarSize = 105.dp
private val SettingsAvatarGap = 30.dp
private val SettingsDangerRadius = 8.dp
private val SettingsDangerMinHeight = 45.dp
private val SettingsDangerHorizontalPadding = 30.dp
private val SettingsDangerColor = Color(0xFFF6A8A8)
private const val SETTINGS_SECTION_TITLE_TRACKING_SP = 0.54f
private const val SETTINGS_FIELD_LABEL_TRACKING_SP = 0.45f
private const val SETTINGS_DANGER_TRACKING_SP = 0.42f
private const val SETTINGS_DANGER_BORDER_ALPHA = 0.55f
private const val SETTINGS_DISABLED_ALPHA = 0.4f
private const val SETTINGS_INPUT_BORDER_ALPHA = 0.15f
private const val SETTINGS_HAIRLINE_ALPHA = 0.08f
private const val SETTINGS_SAVE_BUSY_MS = 350L

/**
 * Debug `settings` hub surface (source:
 * `apps/mobile/app/(tabs)/settings/index.tsx`, `components/settings/` and
 * `components/tab_screen_search_header.tsx`).
 *
 * The source header (`Настройки`, menu, discard/save actions) lives in the
 * chrome host and drives [FloraSettingsScreenState]; the screen renders the
 * seven-chip strip (`search` box) and the active section page inside the
 * `sections` viewport. The `Аккаунт` page mirrors `account_settings_tab.tsx`
 * with the static empty draft fixture: editing `Имя` / `Никнейм` marks the
 * header dirty, discard restores the fixture, save clears dirty and briefly
 * shows the header busy spinner. The other six pages render the section label
 * and description from the shared catalog; the shell has no settings data
 * plane, so the avatar actions, logout button and theme/feed/privacy/security
 * forms are residual.
 *
 * Geometry is the declared trellis surface `design/layout/mobile/settings.json`:
 * the screen starts at cell 17 (`fullFrameModifier`), the 1-cell spacer puts the
 * 35 dp chip strip at cell 18, and the `sections` viewport spans cells 25..148
 * (125..745 dp), leaving seven cells above the frame bottom. Both boxes carry
 * their layout id as a test tag, which is exposed to UIAutomator as the
 * resource id.
 */
@Composable
internal fun SettingsScreen(
    modifier: Modifier,
    state: FloraSettingsScreenState,
) {
    val boxes = FloraShellSettingsGrid
    val sections = FloraSettingsSection.entries
    var selectedIndex by rememberSaveable { mutableIntStateOf(0) }
    var accountState by remember { mutableStateOf(settingsInitialAccountState()) }
    val selected = sections[selectedIndex.coerceIn(sections.indices)]

    SideEffect {
        state.onDiscard = {
            if (settingsHeaderDiscardEnabled(state.dirty, state.saving)) {
                val next = settingsDiscardAccount(accountState)
                accountState = next
                state.dirty = next.dirty
                state.saving = next.saving
            }
        }
        state.onSave = {
            if (settingsHeaderSaveEnabled(state.dirty, state.saving)) {
                val next = settingsRequestSave(accountState)
                accountState = next
                state.dirty = next.dirty
                state.saving = next.saving
            }
        }
    }

    LaunchedEffect(state.saving) {
        if (state.saving) {
            delay(SETTINGS_SAVE_BUSY_MS)
            val next = settingsFinishSave(accountState)
            accountState = next
            state.saving = next.saving
        }
    }

    Column(modifier = modifier) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.SEARCH_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.SEARCH_HEIGHT))
                .testTag(FloraShellSettingsTags.SEARCH)
                .padding(horizontal = SettingsPagePadding),
        ) {
            FloraChipStrip(
                chips = sections.map { stringResource(it.labelRes) },
                selectedIndex = selectedIndex,
                onSelect = { selectedIndex = it },
            )
        }

        if (boxes.SECTIONS_GAP > 0) {
            Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.SECTIONS_GAP)))
        }

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.SECTIONS_HEIGHT))
                .testTag(FloraShellSettingsTags.SECTIONS),
        ) {
            key(selected) {
                Column(
                    modifier = Modifier
                        .fillMaxSize()
                        .verticalScroll(rememberScrollState())
                        .padding(SettingsPagePadding),
                ) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(top = SettingsTabBodyTop),
                        verticalArrangement = Arrangement.spacedBy(SettingsPageGap),
                    ) {
                        when (selected) {
                            FloraSettingsSection.Account -> AccountSettingsPage(
                                state = accountState,
                                onDisplayNameChange = { value ->
                                    val next = settingsEditDisplayName(accountState, value)
                                    accountState = next
                                    state.dirty = next.dirty
                                },
                                onUsernameChange = { value ->
                                    val next = settingsEditUsername(accountState, value)
                                    accountState = next
                                    state.dirty = next.dirty
                                },
                            )

                            else -> SettingsSectionPage(selected)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun AccountSettingsPage(
    state: FloraSettingsAccountState,
    onDisplayNameChange: (String) -> Unit,
    onUsernameChange: (String) -> Unit,
) {
    SettingsSectionBlock(titleRes = R.string.flora_shell_settings_avatar_title) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(SettingsAvatarGap),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FloraAvatar(
                initials = floraAvatarInitials(
                    state.draft.displayName.ifBlank { state.draft.username },
                ),
                size = SettingsAvatarSize,
            )
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(SettingsTextActionGap),
            ) {
                SettingsTextAction(
                    textRes = R.string.flora_shell_settings_avatar_change,
                    color = FloraChrome.Colors.WhiteTemplate,
                    enabled = true,
                    onClick = {},
                )
                SettingsTextAction(
                    textRes = R.string.flora_shell_settings_avatar_delete,
                    color = FloraChrome.Colors.Gray,
                    enabled = false,
                    onClick = {},
                )
            }
        }
    }

    SettingsSectionBlock(titleRes = R.string.flora_shell_settings_profile_title) {
        Column(
            modifier = Modifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(SettingsFieldsGap),
        ) {
            SettingsTextField(
                labelRes = R.string.flora_shell_settings_profile_name_label,
                value = state.draft.displayName,
                onValueChange = onDisplayNameChange,
            )
            SettingsTextField(
                labelRes = R.string.flora_shell_settings_profile_username_label,
                value = state.draft.username,
                onValueChange = onUsernameChange,
            )
        }
    }

    SettingsSectionBlock(titleRes = R.string.flora_shell_settings_session_title) {
        Column(
            modifier = Modifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(SettingsFieldsGap),
        ) {
            Text(
                text = stringResource(R.string.flora_shell_settings_session_hint),
                color = FloraChrome.Colors.Gray,
                fontSize = 13.sp,
                fontWeight = FontWeight.Light,
                lineHeight = 15.sp,
            )
            SettingsDangerOutlineButton(
                textRes = R.string.flora_shell_settings_session_logout,
                contentDescriptionRes = R.string.flora_shell_settings_session_logout_description,
                onClick = {},
            )
        }
    }
}

@Composable
private fun SettingsSectionPage(section: FloraSettingsSection) {
    SettingsSectionBlock(titleRes = section.labelRes) {
        Text(
            text = stringResource(section.descriptionRes),
            color = FloraChrome.Colors.Gray,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            lineHeight = 22.sp,
        )
    }
}

@Composable
private fun SettingsSectionBlock(
    titleRes: Int,
    content: @Composable () -> Unit,
) {
    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(SettingsSectionContentGap),
    ) {
        Column(modifier = Modifier.fillMaxWidth()) {
            Text(
                text = stringResource(titleRes),
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(bottom = SettingsSectionTitleBottom),
                color = FloraChrome.Colors.WhiteTemplate,
                fontSize = 18.sp,
                fontWeight = FontWeight.Light,
                letterSpacing = SETTINGS_SECTION_TITLE_TRACKING_SP.sp,
                lineHeight = 30.sp,
            )
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(FloraChrome.Metrics.HAIRLINE_DP.dp)
                    .background(FloraChrome.Colors.overlay(SETTINGS_HAIRLINE_ALPHA)),
            )
        }
        content()
    }
}

@Composable
private fun SettingsTextField(
    labelRes: Int,
    value: String,
    onValueChange: (String) -> Unit,
) {
    Column(modifier = Modifier.fillMaxWidth()) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(SettingsFieldLabelHeight)
                .padding(start = SettingsFieldLabelInset, bottom = SettingsFieldLabelBottom),
            contentAlignment = Alignment.BottomStart,
        ) {
            Text(
                text = stringResource(labelRes),
                color = FloraChrome.Colors.Gray,
                fontSize = 13.sp,
                fontWeight = FontWeight.Light,
                letterSpacing = SETTINGS_FIELD_LABEL_TRACKING_SP.sp,
                lineHeight = 20.sp,
                maxLines = 1,
            )
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(SettingsTextFieldHeight)
                .border(
                    width = 1.dp,
                    color = FloraChrome.Colors.overlay(SETTINGS_INPUT_BORDER_ALPHA),
                    shape = RoundedCornerShape(SettingsTextFieldRadius),
                )
                .padding(horizontal = SettingsInputHorizontalPadding),
            contentAlignment = Alignment.CenterStart,
        ) {
            BasicTextField(
                value = value,
                onValueChange = onValueChange,
                modifier = Modifier.fillMaxWidth(),
                textStyle = TextStyle(
                    color = FloraChrome.Colors.WhiteTemplate,
                    fontSize = FloraChrome.Type.BODY_SP.sp,
                    fontWeight = FontWeight.Light,
                ),
                cursorBrush = SolidColor(FloraChrome.Colors.WhiteTemplate),
                singleLine = true,
            )
        }
    }
}

@Composable
private fun SettingsTextAction(
    textRes: Int,
    color: Color,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .heightIn(min = SettingsTextActionMinHeight)
            .graphicsLayer {
                alpha = when {
                    !enabled -> SETTINGS_DISABLED_ALPHA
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
            .padding(vertical = SettingsTextActionGap),
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(
            text = stringResource(textRes),
            color = color,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            lineHeight = 20.sp,
        )
    }
}

@Composable
private fun SettingsDangerOutlineButton(
    textRes: Int,
    contentDescriptionRes: Int,
    onClick: () -> Unit,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    val description = stringResource(contentDescriptionRes)
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = SettingsDangerMinHeight)
            .graphicsLayer {
                alpha = if (pressed) FloraChrome.Motion.PRESSED_ALPHA else 1f
            }
            .border(
                width = 1.dp,
                color = SettingsDangerColor.copy(alpha = SETTINGS_DANGER_BORDER_ALPHA),
                shape = RoundedCornerShape(SettingsDangerRadius),
            )
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = description }
            .padding(horizontal = SettingsDangerHorizontalPadding),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = stringResource(textRes),
            color = SettingsDangerColor,
            fontSize = 14.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = SETTINGS_DANGER_TRACKING_SP.sp,
        )
    }
}
