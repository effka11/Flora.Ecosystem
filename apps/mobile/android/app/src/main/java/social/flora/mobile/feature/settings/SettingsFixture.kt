package social.flora.mobile.feature.settings

import social.flora.design.FloraThemeId
import social.flora.mobile.shell.FloraShellFixture

/**
 * Deterministic preview data for the settings surfaces of waves 14a/14b:
 * - `settings` / `settings_account` show the account section of Эфа
 *   (`displayName` «Эфа», `username` «effka», birth date 17.08.1984);
 * - `settings_customization` shows the three theme cards selected by the
 *   active shell theme;
 * - `settings_customization_save_confirm_modal` opens the save confirmation
 *   over the default customization screen;
 * - `settings_feed`, `settings_notifications`, `settings_privacy` show the
 *   RN default drafts (feed balanced/standard, privacy likes=friends,
 *   notifications default matrix);
 * - `settings_security` shows the RN baseline user (`e.ozerskikh@gmail.com`,
 *   `+019477490`, email verified, phone unverified);
 * - `settings_updates` shows `0.16.0-alpha` unofficial build, channel
 *   «Официальный», up-to-date badge and the sideload install section.
 *
 * Fixtures never touch the network; the real path loads and saves the same
 * DTOs through [SettingsApi].
 */
object SettingsFixture {
    const val DisplayName: String = "Эфа"
    const val Username: String = "effka"
    const val BirthDateIso: String = "1984-08-17"
    const val Status: String = "Безумию нет предела"
    const val AvatarUuid: String = "00000000-0000-4000-8000-0000000009a1"
    const val UserUuid: String = "00000000-0000-4000-8000-000000000221"
    const val SecurityEmail: String = "e.ozerskikh@gmail.com"
    const val SecurityPhone: String = "+019477490"
    const val InstalledVersion: String = "0.16.0-alpha"
    const val InstalledVersionCode: Int = 900014

    fun me(): SettingsMe = SettingsMe(
        userUuid = UserUuid,
        username = Username,
        displayName = DisplayName,
        birthDate = BirthDateIso,
        status = Status,
        avatarUuid = AvatarUuid,
        accountBlocked = false,
    )

    /** RN baseline `me` of the security section (email/phone of the test account). */
    fun securityMe(): SettingsMe = me().copy(
        email = SecurityEmail,
        phone = SecurityPhone,
    )

    fun securityStatus(): SettingsSecurityStatus = SettingsSecurityStatus(
        emailVerified = true,
        phoneVerified = false,
    )

    fun feed(): SettingsFeedDraft = SettingsFeedDraft()

    fun privacy(): SettingsPrivacyDraft = SettingsPrivacyDraft()

    fun notifications(): SettingsNotificationsDraft = SettingsNotificationsDraft()

    /** RN `areSecurePushPreviewsEnabled()` default in the baseline. */
    fun showMessageText(): Boolean = true

    fun blocklist(): List<SettingsBlocklistEntry> = listOf(
        SettingsBlocklistEntry(
            userUuid = "00000000-0000-4000-8000-000000000a01",
            username = "mira",
            displayName = "Мира",
        ),
        SettingsBlocklistEntry(
            userUuid = "00000000-0000-4000-8000-000000000a02",
            username = "nord",
            displayName = "Норд",
        ),
    )

    fun hiddenAuthors(): List<SettingsHiddenAuthor> = listOf(
        SettingsHiddenAuthor(
            userUuid = "00000000-0000-4000-8000-000000000b01",
            username = "les",
            displayName = "Лес",
        ),
    )

    fun hiddenCommunities(): List<SettingsHiddenCommunity> = listOf(
        SettingsHiddenCommunity(
            communityId = "00000000-0000-4000-8000-000000000c01",
            name = "Тихий двор",
            slug = "quiet-yard",
        ),
    )

    fun installedVersion(): String = InstalledVersion

    fun installedVersionCode(): Int = InstalledVersionCode

    fun officiality(): UpdateOfficiality = UpdateOfficiality.UNOFFICIAL

    fun latestManifest(): SettingsUpdateManifest = SettingsUpdateManifest(
        version = InstalledVersion,
        versionCode = InstalledVersionCode,
    )

    fun updateChannel(): UpdateChannel = UpdateChannel.OFFICIAL

    fun sideloadUpdates(): Boolean = true

    fun hasInstallPermission(): Boolean = false

    fun autoUpdate(): Boolean = false

    /** Any active debug fixture keeps settings offline and deterministic. */
    fun isFixtureMode(fixture: FloraShellFixture): Boolean = fixture != FloraShellFixture.None

    /** `save_confirm_modal` captures the save confirmation open on first frame. */
    fun initialConfirm(fixture: FloraShellFixture): SettingsConfirmKind? =
        if (fixture == FloraShellFixture.SettingsCustomizationSaveConfirm) {
            SettingsConfirmKind.SAVE
        } else {
            null
        }

    /**
     * `save_confirm_modal` mirrors the RN dirty state: a light preview on top
     * of the saved dark theme, so the header save action is enabled. The light
     * customization baseline (`default/light`, `light/light`) shows the same
     * light preview over the saved dark theme.
     */
    fun initialThemeDraft(
        fixture: FloraShellFixture,
        shellTheme: FloraThemeId,
    ): SettingsThemeDraft = when (fixture) {
        FloraShellFixture.SettingsCustomizationSaveConfirm ->
            SettingsThemeDraft(saved = FloraThemeId.DARK).select(shellTheme)

        FloraShellFixture.SettingsCustomization ->
            if (shellTheme == FloraThemeId.LIGHT) {
                SettingsThemeDraft(saved = FloraThemeId.DARK).select(FloraThemeId.LIGHT)
            } else {
                SettingsThemeDraft(saved = shellTheme)
            }

        else -> SettingsThemeDraft(saved = shellTheme)
    }
}
