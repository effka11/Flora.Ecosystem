package social.flora.mobile.feature.settings

import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.design.FloraThemeId
import social.flora.i18n.FloraI18nKeys
import social.flora.mobile.shell.FloraShellFixture
import social.flora.navigation.FloraSurface

class SettingsLogicTest {

    private val today = BirthDateToday(year = 2026, month = 12, day = 26)

    @Test
    fun `section ids parse from route params and map split surfaces`() {
        assertEquals(SettingsSectionId.ACCOUNT, parseSettingsSectionId(null))
        assertEquals(SettingsSectionId.ACCOUNT, parseSettingsSectionId(""))
        assertEquals(SettingsSectionId.CUSTOMIZATION, parseSettingsSectionId("customization"))
        assertEquals(SettingsSectionId.FEED, parseSettingsSectionId("feed"))
        assertEquals(SettingsSectionId.ACCOUNT, parseSettingsSectionId("unknown"))
        assertEquals(
            SettingsSectionId.CUSTOMIZATION,
            parseSettingsSectionId("unknown", fallback = SettingsSectionId.CUSTOMIZATION),
        )
        assertEquals(
            listOf(
                SettingsSectionId.ACCOUNT,
                SettingsSectionId.PRIVACY,
                SettingsSectionId.SECURITY,
                SettingsSectionId.NOTIFICATIONS,
                SettingsSectionId.UPDATES,
                SettingsSectionId.FEED,
                SettingsSectionId.CUSTOMIZATION,
            ),
            SettingsSectionId.ALL,
        )

        assertEquals(SettingsSectionId.ACCOUNT, initialSettingsSection(FloraSurface.SETTINGS))
        assertEquals(SettingsSectionId.ACCOUNT, initialSettingsSection(FloraSurface.SETTINGS_ACCOUNT))
        assertEquals(
            SettingsSectionId.CUSTOMIZATION,
            initialSettingsSection(FloraSurface.SETTINGS_CUSTOMIZATION),
        )
        assertEquals(SettingsSectionId.PRIVACY, initialSettingsSection(FloraSurface.SETTINGS_PRIVACY))
        assertEquals(SettingsSectionId.SECURITY, initialSettingsSection(FloraSurface.SETTINGS_SECURITY))
        assertEquals(
            SettingsSectionId.NOTIFICATIONS,
            initialSettingsSection(FloraSurface.SETTINGS_NOTIFICATIONS),
        )
        assertEquals(SettingsSectionId.UPDATES, initialSettingsSection(FloraSurface.SETTINGS_UPDATES))
        assertEquals(SettingsSectionId.FEED, initialSettingsSection(FloraSurface.SETTINGS_FEED))
    }

    @Test
    fun `account draft mirrors me normalizes username and tracks dirty state`() {
        val me = SettingsFixture.me()
        val draft = accountDraftFromMe(me)
        assertEquals("Эфа", draft.displayName)
        assertEquals("effka", draft.username)
        assertEquals("1984-08-17", draft.birthDate)
        assertEquals("Безумию нет предела", draft.status)
        assertEquals(emptyAccountDraft(), accountDraftFromMe(null))

        assertEquals("effka", normalizeSettingsUsername("  @@EFFka "))
        val same = draft.copy(displayName = " Эфа ", username = "@effka", birthDate = "1984-08-17 ")
        assertTrue(accountDraftEqual(draft, same))
        assertFalse(accountDraftEqual(draft, draft.copy(displayName = "Ева")))

        assertFalse(settingsDirty(draft, draft, null))
        assertTrue(settingsDirty(draft.copy(displayName = "Ева"), draft, null))
        assertTrue(settingsDirty(draft, draft, SettingsAvatarPendingKind.UPLOAD))
        assertTrue(settingsDirty(draft, draft, SettingsAvatarPendingKind.REMOVE))
        assertFalse(
            settingsDirty(
                draft.copy(displayName = "  Эфа "),
                draft,
                null,
            ),
        )

        assertTrue(canDeleteAvatar(serverHasAvatar = true, avatarPending = null))
        assertTrue(canDeleteAvatar(serverHasAvatar = false, avatarPending = SettingsAvatarPendingKind.UPLOAD))
        assertTrue(canDeleteAvatar(serverHasAvatar = true, avatarPending = SettingsAvatarPendingKind.UPLOAD))
        assertFalse(canDeleteAvatar(serverHasAvatar = false, avatarPending = null))
        assertFalse(canDeleteAvatar(serverHasAvatar = true, avatarPending = SettingsAvatarPendingKind.REMOVE))
    }

    @Test
    fun `account validation returns the RN catalog keys`() {
        val valid = SettingsAccountDraft(
            displayName = "Эфа",
            username = "effka",
            birthDate = "1984-08-17",
            status = "Безумию нет предела",
        )
        assertNull(validateAccountDraft(valid))
        assertEquals(
            "mobile.settings.error.name_required",
            validateAccountDraft(valid.copy(displayName = "   ")),
        )
        assertEquals(
            "mobile.settings.error.username_invalid",
            validateAccountDraft(valid.copy(username = "ab")),
        )
        assertEquals(
            "mobile.settings.error.username_invalid",
            validateAccountDraft(valid.copy(username = "Bad-Name")),
        )
        assertEquals(
            "mobile.settings.error.username_invalid",
            validateAccountDraft(valid.copy(username = "a".repeat(51))),
        )
        assertNull(validateAccountDraft(valid.copy(username = "@@Eff_ka2")))
        assertEquals(
            "mobile.settings.error.status_too_long",
            validateAccountDraft(valid.copy(status = "x".repeat(151))),
        )
        assertNull(validateAccountDraft(valid.copy(status = "x".repeat(150))))
    }

    @Test
    fun `confirm dialog copy and guards mirror the RN settings modal`() {
        assertNull(settingsConfirmForSave(dirty = false, saving = false))
        assertNull(settingsConfirmForSave(dirty = true, saving = true))
        assertEquals(SettingsConfirmKind.SAVE, settingsConfirmForSave(dirty = true, saving = false))
        assertNull(settingsConfirmForDiscard(dirty = false, saving = false))
        assertNull(settingsConfirmForDiscard(dirty = true, saving = true))
        assertEquals(
            SettingsConfirmKind.DISCARD,
            settingsConfirmForDiscard(dirty = true, saving = false),
        )
        assertEquals(
            SettingsConfirmKind.SAVE,
            settingsConfirmForDismiss(SettingsConfirmKind.SAVE, saving = true),
        )
        assertNull(settingsConfirmForDismiss(SettingsConfirmKind.SAVE, saving = false))

        val save = settingsConfirmCopy(SettingsConfirmKind.SAVE)
        assertEquals("checkmark-circle-outline", save.icon)
        assertEquals("mobile.settings.confirm.save_title", save.titleKey)
        assertEquals("mobile.settings.confirm.save_body", save.bodyKey)
        assertEquals("mobile.settings.confirm.save_action", save.actionKey)
        assertEquals("mobile.settings.confirm.busy_save", save.busyKey)
        assertFalse(save.danger)

        val discard = settingsConfirmCopy(SettingsConfirmKind.DISCARD)
        assertEquals("close-circle-outline", discard.icon)
        assertEquals("mobile.settings.confirm.reset_title", discard.titleKey)
        assertEquals("mobile.settings.confirm.reset_body", discard.bodyKey)
        assertEquals("mobile.settings.confirm.reset_action", discard.actionKey)
        assertEquals("mobile.settings.confirm.busy_reset", discard.busyKey)
        assertTrue(discard.danger)
    }

    @Test
    fun `theme draft previews commits and discards like the RN theme store`() {
        val initial = SettingsThemeDraft(saved = FloraThemeId.DARK)
        assertEquals(FloraThemeId.DARK, initial.effective)
        assertFalse(initial.dirty)
        assertTrue(initial.commit() == initial)
        assertTrue(initial.discard() == initial)

        val preview = initial.select(FloraThemeId.LIGHT)
        assertEquals(FloraThemeId.DARK, preview.saved)
        assertEquals(FloraThemeId.LIGHT, preview.preview)
        assertEquals(FloraThemeId.LIGHT, preview.effective)
        assertTrue(preview.dirty)
        assertTrue(preview.select(FloraThemeId.LIGHT) == preview)

        val backToSaved = preview.select(FloraThemeId.DARK)
        assertNull(backToSaved.preview)
        assertFalse(backToSaved.dirty)
        assertEquals(FloraThemeId.DARK, backToSaved.effective)

        val flora = preview.select(FloraThemeId.FLORA)
        assertEquals(FloraThemeId.FLORA, flora.effective)
        val committed = flora.commit()
        assertEquals(FloraThemeId.FLORA, committed.saved)
        assertNull(committed.preview)
        assertFalse(committed.dirty)
        assertEquals(FloraThemeId.FLORA, committed.effective)

        val discarded = flora.discard()
        assertEquals(FloraThemeId.DARK, discarded.saved)
        assertNull(discarded.preview)
        assertEquals(FloraThemeId.DARK, discarded.effective)
    }

    @Test
    fun `birth date mask formats parses and rejects invalid dates`() {
        assertEquals("17081984", isoToBirthDateDigits("1984-08-17"))
        assertEquals("", isoToBirthDateDigits("not-a-date"))
        assertEquals("17.08.1984", formatBirthDateDigits("17081984"))
        assertEquals("17.08", formatBirthDateDigits("1708"))
        assertEquals("17.08.19", formatBirthDateDigits("170819"))
        assertEquals("17.08.1984", isoToBirthDateDisplay("1984-08-17"))
        assertEquals("", isoToBirthDateDisplay(""))
        assertTrue(isBirthDateDigitsComplete("17081984"))
        assertFalse(isBirthDateDigitsComplete("1708"))

        assertEquals("1984-08-17", birthDateDigitsToIso("17081984", today))
        assertNull(birthDateDigitsToIso("31022026", today))
        assertNull(birthDateDigitsToIso("29022001", today))
        assertEquals("2000-02-29", birthDateDigitsToIso("29022000", today))
        assertNull(birthDateDigitsToIso("29021900", today))
        assertNull(birthDateDigitsToIso("00000000", today))
        assertNull(birthDateDigitsToIso("1708198", today))
        assertNull(birthDateDigitsToIso("27082027", today))
        assertNull(birthDateDigitsToIso("01011899", today))

        assertEquals("17081984", filterBirthDateDigits("17081984", "", today))
        assertEquals("", filterBirthDateDigits("99999999", "", today))
        assertEquals("3", filterBirthDateDigits("32", "", today))
        assertEquals("29", filterBirthDateDigits("29", "", today))
        assertEquals("1708", filterBirthDateDigits("1708", "1708", today))
        assertEquals("17081984", filterBirthDateDigits("17.08.1984", "1708198", today))
        assertTrue(isBirthDateDigitAllowed("", "3", today))
        assertFalse(isBirthDateDigitAllowed("", "4", today))
        assertFalse(isBirthDateDigitAllowed("0", "0", today))
        assertFalse(isBirthDateDigitAllowed("31", "2", today))
        assertTrue(isBirthDateDigitAllowed("31", "1", today))
        assertFalse(isBirthDateDigitAllowed("1708", "9", today))
        assertTrue(isBirthDateDigitAllowed("1708", "1", today))
        assertFalse(isBirthDateDigitAllowed("1708", "3", today))
    }

    @Test
    fun `parse settings me reads camel pascal and snake payloads`() {
        val camel = parseSettingsMe(
            Json.parseToJsonElement(
                """
                {
                  "userUuid": "u1",
                  "username": "@@Effka",
                  "displayName": "Эфа",
                  "birthDate": "1984-08-17",
                  "status": "Безумию нет предела",
                  "avatarUuid": "av1",
                  "accountBlocked": false
                }
                """.trimIndent(),
            ),
        )!!
        assertEquals("u1", camel.userUuid)
        assertEquals("Effka", camel.username)
        assertEquals("Эфа", camel.displayName)
        assertEquals("1984-08-17", camel.birthDate)
        assertEquals("Безумию нет предела", camel.status)
        assertEquals("av1", camel.avatarUuid)
        assertFalse(camel.accountBlocked)

        val pascal = parseSettingsMe(
            Json.parseToJsonElement(
                """{"UserUuid":"u2","Username":"Alice","DisplayName":"Алиса","BirthDate":"1990-01-02","Status":"","AvatarUuid":"","AccountBlocked":true}""",
            ),
        )!!
        assertEquals("u2", pascal.userUuid)
        assertEquals("Alice", pascal.username)
        assertEquals("Алиса", pascal.displayName)
        assertEquals("1990-01-02", pascal.birthDate)
        assertNull(pascal.avatarUuid)
        assertTrue(pascal.accountBlocked)

        val snake = parseSettingsMe(
            Json.parseToJsonElement(
                """{"user_uuid":"u3","username":"bob","display_name":"Bob","birth_date":"2000-02-29","avatar_uuid":"a3","status":null}""",
            ),
        )!!
        assertEquals("u3", snake.userUuid)
        assertEquals("Bob", snake.displayName)
        assertEquals("2000-02-29", snake.birthDate)
        assertEquals("a3", snake.avatarUuid)
        assertEquals("", snake.status)

        assertNull(parseSettingsMe(null))
        assertNull(parseSettingsMe(Json.parseToJsonElement("[]")))
    }

    @Test
    fun `fixtures cover the three surfaces and start the confirm modal`() {
        val me = SettingsFixture.me()
        assertEquals("Эфа", me.displayName)
        assertEquals("effka", me.username)
        assertEquals("1984-08-17", me.birthDate)
        assertEquals("Безумию нет предела", me.status)
        assertNotNull(me.avatarUuid)
        assertFalse(SettingsFixture.isFixtureMode(FloraShellFixture.None))
        assertTrue(SettingsFixture.isFixtureMode(FloraShellFixture.Settings))
        assertTrue(SettingsFixture.isFixtureMode(FloraShellFixture.SettingsAccount))
        assertTrue(SettingsFixture.isFixtureMode(FloraShellFixture.SettingsCustomization))
        assertTrue(SettingsFixture.isFixtureMode(FloraShellFixture.SettingsCustomizationSaveConfirm))
        assertNull(SettingsFixture.initialConfirm(FloraShellFixture.Settings))
        assertNull(SettingsFixture.initialConfirm(FloraShellFixture.SettingsAccount))
        assertNull(SettingsFixture.initialConfirm(FloraShellFixture.SettingsCustomization))
        assertEquals(
            SettingsConfirmKind.SAVE,
            SettingsFixture.initialConfirm(FloraShellFixture.SettingsCustomizationSaveConfirm),
        )
        val dark = SettingsFixture.initialThemeDraft(FloraShellFixture.SettingsCustomization, FloraThemeId.DARK)
        assertEquals(SettingsThemeDraft(saved = FloraThemeId.DARK), dark)
        assertFalse(dark.dirty)
        val modal = SettingsFixture.initialThemeDraft(
            FloraShellFixture.SettingsCustomizationSaveConfirm,
            FloraThemeId.LIGHT,
        )
        assertEquals(FloraThemeId.DARK, modal.saved)
        assertEquals(FloraThemeId.LIGHT, modal.effective)
        assertTrue(modal.dirty)
        val lightCust = SettingsFixture.initialThemeDraft(
            FloraShellFixture.SettingsCustomization,
            FloraThemeId.LIGHT,
        )
        assertEquals(FloraThemeId.DARK, lightCust.saved)
        assertEquals(FloraThemeId.LIGHT, lightCust.effective)
        assertTrue(lightCust.dirty)
    }

    @Test
    fun `settings strings are part of the generated catalog`() {
        val keys = listOf(
            "mobile.settings.title",
            "mobile.settings.save",
            "mobile.settings.discard",
            "mobile.settings.saved",
            "mobile.settings.save_error",
            "mobile.settings.section.account",
            "mobile.settings.section.privacy",
            "mobile.settings.section.security",
            "mobile.settings.section.notifications",
            "mobile.settings.section.updates",
            "mobile.settings.section.feed",
            "mobile.settings.section.customization",
            "mobile.settings.confirm.save_title",
            "mobile.settings.confirm.save_body",
            "mobile.settings.confirm.save_action",
            "mobile.settings.confirm.busy_save",
            "mobile.settings.confirm.reset_title",
            "mobile.settings.confirm.reset_body",
            "mobile.settings.confirm.reset_action",
            "mobile.settings.confirm.busy_reset",
            "mobile.settings.error.name_required",
            "mobile.settings.error.username_invalid",
            "mobile.settings.error.status_too_long",
            "mobile.settings_account.avatar",
            "mobile.settings_account.change_avatar",
            "mobile.settings_account.delete_avatar",
            "mobile.settings_account.delete_avatar_title",
            "mobile.settings_account.delete_avatar_body",
            "mobile.settings_account.personal_info",
            "mobile.settings_account.name",
            "mobile.settings_account.username",
            "mobile.settings_account.birth_date",
            "mobile.settings_account.description",
            "mobile.settings_account.session",
            "mobile.settings_account.session_hint",
            "mobile.settings_account.logout",
            "mobile.settings_account.logout_title",
            "mobile.settings_account.logout_confirm",
            "mobile.settings_customization.theme",
            "mobile.settings_customization.theme_label",
            "mobile.settings_customization.theme_dark",
            "mobile.settings_customization.theme_dark_description",
            "mobile.settings_customization.theme_light",
            "mobile.settings_customization.theme_light_description",
            "mobile.settings_customization.theme_flora",
            "mobile.settings_customization.theme_flora_description",
            "mobile.settings_feed.freshness_balanced",
            "mobile.settings_feed.hidden_restore",
            "mobile.settings_notifications.channel_in_app",
            "mobile.settings_privacy.visibility_none",
            "mobile.settings_security.phone_updated",
            "mobile.settings_security.email_code_sent",
            "mobile.settings_updates.up_to_date_badge",
            "mobile.settings_updates.phase_done",
        )
        for (key in keys) {
            assertTrue("$key missing from generated keys", key in FloraI18nKeys.ALL_KEYS)
        }
        assertEquals(1087, FloraI18nKeys.ALL_KEYS.size)
    }

    @Test
    fun `wave 14b parsers normalize feed privacy and notifications drafts`() {
        assertEquals(defaultFeedSettings(), SettingsFixture.feed())
        assertEquals(FeedFreshness.BALANCED, FeedFreshness.fromValue("unknown"))
        assertEquals(FeedFreshness.POPULAR, FeedFreshness.fromValue("popular"))
        assertEquals(FeedExploration.STANDARD, FeedExploration.fromValue(null))
        assertEquals(FeedAuthorDiversity.STRICT, FeedAuthorDiversity.fromValue("strict"))
        assertEquals(FeedSeenPostsMode.DEMOTE, FeedSeenPostsMode.fromValue(""))
        assertEquals(FeedSeenPostsMode.HIDE, FeedSeenPostsMode.fromValue("hide"))

        val feed = parseSettingsFeed(
            Json.parseToJsonElement(
                """{"freshness":"fresh","exploration":"high","authorDiversity":"off","seenPosts":"show","showReposts":false,"communityPosts":false}""",
            ),
        )!!
        assertEquals(FeedFreshness.FRESH, feed.freshness)
        assertEquals(FeedExploration.HIGH, feed.exploration)
        assertEquals(FeedAuthorDiversity.OFF, feed.authorDiversity)
        assertEquals(FeedSeenPostsMode.SHOW, feed.seenPosts)
        assertFalse(feed.showReposts)
        assertFalse(feed.communityPosts)
        val pascalFeed = parseSettingsFeed(
            Json.parseToJsonElement("""{"Freshness":"popular","ShowReposts":false}"""),
        )!!
        assertEquals(FeedFreshness.POPULAR, pascalFeed.freshness)
        assertFalse(pascalFeed.showReposts)
        assertEquals(defaultFeedSettings(), parseSettingsFeed(Json.parseToJsonElement("{}")))
        assertNull(parseSettingsFeed(null))
        assertFalse(settingsFeedDraftEqual(feed, defaultFeedSettings()))

        val privacy = SettingsFixture.privacy()
        assertEquals(defaultPrivacySettings(), privacy)
        assertEquals(PrivacyVisibility.FRIENDS, privacy.likesVisibility)
        assertEquals(MessagesFrom.ALL, privacy.messagesFrom)
        assertEquals(OnlineVisibility.VISIBLE, privacy.onlineFriends)
        assertEquals(OnlineVisibility.HIDDEN, privacy.onlineStrangers)
        assertEquals(PrivacyVisibility.ALL, PrivacyVisibility.fromValue("bogus"))
        assertEquals(OnlineVisibility.HIDDEN, OnlineVisibility.fromValue("bogus", OnlineVisibility.HIDDEN))
        val parsedPrivacy = parseSettingsPrivacy(
            Json.parseToJsonElement(
                """{"friendsVisibility":"friends","subscriptionsVisibility":"none","postsVisibility":"friends","likesVisibility":"all","repostsVisibility":"none","messagesFrom":"friends","commentsFrom":"friends","onlineFriends":"hidden","onlineStrangers":"visible"}""",
            ),
        )!!
        assertEquals(PrivacyVisibility.FRIENDS, parsedPrivacy.friendsVisibility)
        assertEquals(PrivacyVisibility.NONE, parsedPrivacy.subscriptionsVisibility)
        assertEquals(PrivacyVisibility.NONE, parsedPrivacy.repostsVisibility)
        assertEquals(MessagesFrom.FRIENDS, parsedPrivacy.messagesFrom)
        assertEquals(OnlineVisibility.HIDDEN, parsedPrivacy.onlineFriends)
        assertEquals(OnlineVisibility.VISIBLE, parsedPrivacy.onlineStrangers)
        assertFalse(settingsPrivacyDraftEqual(parsedPrivacy, privacy))
        assertNull(parseSettingsPrivacy(null))

        val defaults = defaultNotificationsSettings()
        assertEquals(6, defaults.events.size)
        assertEquals(NotificationEventRow(inApp = true, push = true, email = false), defaults.events[NotificationEventKey.LIKES])
        assertEquals(NotificationEventRow(inApp = true, push = false, email = false), defaults.events[NotificationEventKey.FRIEND_POSTS])
        assertEquals("23:00", defaults.quietFrom)
        assertEquals("08:00", defaults.quietTo)
        assertTrue(defaults.quietAllowImportant)
        val row = defaults.events[NotificationEventKey.MESSAGES]!!
        assertTrue(row.get(NotificationChannelKey.IN_APP))
        assertEquals(false, row.withChannel(NotificationChannelKey.EMAIL, false).email)

        val normalized = normalizeNotificationsDraft(
            defaults.copy(
                quietFrom = "25:99",
                quietTo = "7:5",
                events = mapOf(NotificationEventKey.MESSAGES to NotificationEventRow(true, false, false)),
            ),
        )
        assertEquals("23:00", normalized.quietFrom)
        assertEquals("08:00", normalized.quietTo)
        assertEquals(6, normalized.events.size)
        assertEquals(NotificationEventRow(true, false, false), normalized.events[NotificationEventKey.MESSAGES])
        assertFalse(settingsNotificationsDraftEqual(normalized, defaults))
        assertEquals("08:00", normalizeQuietTime("6:30", "08:00"))
        assertEquals("23:59", normalizeQuietTime("23:59", defaults.quietFrom))
        assertEquals(defaults.quietFrom, normalizeQuietTime(null, defaults.quietFrom))
        assertEquals("23:59", maskQuietTimeInput("2359"))
        assertEquals("23", maskQuietTimeInput("23"))
        assertEquals("23:4", maskQuietTimeInput("2a3b4"))
        assertEquals("12:00", maskQuietTimeInput("12:00"))
        assertEquals(4, mapMaskedSelection("235", 3, "23:5"))
        assertEquals(2, mapMaskedSelection("235", 2, "23:5"))
        assertEquals(2, mapMaskedSelection("23", 2, "23:"))
        assertEquals(4, mapMaskedSelection("194", 3, "+194"))
        assertEquals(1, mapMaskedSelection("ab", 2, "+12"))
        assertEquals(0, mapMaskedSelection("", 0, ""))
    }

    @Test
    fun `wave 14b security helpers validate contacts passwords and payloads`() {
        val me = SettingsFixture.securityMe()
        assertEquals("e.ozerskikh@gmail.com", me.email)
        assertEquals("+019477490", me.phone)
        val status = SettingsFixture.securityStatus()
        assertTrue(status.emailVerified)
        assertFalse(status.phoneVerified)
        assertEquals(
            SettingsSecurityStatus(emailVerified = true, phoneVerified = false),
            parseSettingsSecurityStatus(
                Json.parseToJsonElement("""{"emailVerified":true,"phoneVerified":false}"""),
            ),
        )
        assertEquals(
            SettingsSecurityStatus(emailVerified = false, phoneVerified = true),
            parseSettingsSecurityStatus(
                Json.parseToJsonElement("""{"EmailVerified":false,"PhoneVerified":true}"""),
            ),
        )
        assertNull(parseSettingsSecurityStatus(null))
        val emailChange = parseSettingsEmailChange(
            Json.parseToJsonElement("""{"changeToken":"tok","devVerificationCode":"123456"}"""),
        )!!
        assertEquals(SettingsEmailChange(changeToken = "tok", devVerificationCode = "123456"), emailChange)
        assertEquals(
            SettingsEmailChange(changeToken = "tok2", devVerificationCode = null),
            parseSettingsEmailChange(
                Json.parseToJsonElement("""{"ChangeToken":"tok2","DevVerificationCode":""}"""),
            ),
        )

        assertEquals(
            "mobile.settings_security.error_email_required",
            validateEmailBegin(" ", "pw"),
        )
        assertEquals(
            "mobile.settings_security.error_password_required",
            validateEmailBegin("a@b.c", ""),
        )
        assertNull(validateEmailBegin("a@b.c", "pw"))
        assertEquals("mobile.settings_security.error_code_required", validateEmailConfirm(""))
        assertNull(validateEmailConfirm("123456"))
        assertEquals(
            "mobile.settings_security.error_phone_required",
            validatePhoneChange("", "pw"),
        )
        assertEquals(
            "mobile.settings_security.error_password_required",
            validatePhoneChange("+019477490", ""),
        )
        assertNull(validatePhoneChange("+019477490", "pw"))
        assertEquals(
            "mobile.settings_security.error_current_password_required",
            validatePasswordChange("", "newpass1", "newpass1"),
        )
        assertEquals(
            "mobile.settings_security.password_too_short",
            validatePasswordChange("old", "short", "short"),
        )
        assertEquals(
            "mobile.settings_security.password_mismatch",
            validatePasswordChange("old", "newpass1", "newpass2"),
        )
        assertNull(validatePasswordChange("old", "newpass1", "newpass1"))
        assertEquals(
            "mobile.settings_security.error_delete_password_required",
            validateDeleteAccount("", true),
        )
        assertEquals(
            "mobile.settings_security.confirm_understand",
            validateDeleteAccount("pw", false),
        )
        assertNull(validateDeleteAccount("pw", true))

        assertEquals("+019477490", phoneDisplayFromStored("+019477490"))
        assertEquals("+019477490", phoneDisplayFromStored(" +0 194 774 90 "))
        assertEquals("", phoneDisplayFromStored(""))
        assertEquals("+019477490", formatPhoneInput("+0 (194) 774-90"))
        assertEquals("", formatPhoneInput("abc"))
        assertEquals("+019477490", phoneApiValue("+0 194 774 90"))
        assertEquals("", phoneApiValue(""))
        assertTrue(phoneDraftEqualsStored("+019477490", "+019477490"))
        assertTrue(phoneDraftEqualsStored("", ""))
        assertFalse(phoneDraftEqualsStored("+019477491", "+019477490"))
        assertFalse(phoneDraftEqualsStored("+019477490", ""))
    }

    @Test
    fun `wave 14b hidden lists blocklist and updates helpers`() {
        val blocklist = parseSettingsBlocklist(
            Json.parseToJsonElement(
                """[{"userUuid":"u1","username":"mira","displayName":"Мира"},{"username":"ghost"},{"UserUuid":"u2","Username":"nord"}]""",
            ),
        )
        assertEquals(2, blocklist.size)
        assertEquals("mira", blocklist[0].username)
        assertEquals("Мира", blocklist[0].displayName)
        assertEquals("u2", blocklist[1].userUuid)
        assertEquals(2, SettingsFixture.blocklist().size)
        assertEquals(1, parseSettingsHiddenAuthors(Json.parseToJsonElement("""{"items":[{"userUuid":"a1","username":"les","displayName":"Лес"}]}""")).size)
        assertEquals(1, parseSettingsHiddenCommunities(Json.parseToJsonElement("""[{"communityId":"c1","name":"Тихий двор","slug":"quiet-yard"}]""")).size)
        assertEquals(1, SettingsFixture.hiddenAuthors().size)
        assertEquals(1, SettingsFixture.hiddenCommunities().size)

        assertEquals("mobile.settings_updates.officiality_checking", officialityLabelKey(null))
        assertEquals("mobile.settings_updates.officiality_official", officialityLabelKey(UpdateOfficiality.OFFICIAL))
        assertEquals("mobile.settings_updates.officiality_unofficial", officialityLabelKey(UpdateOfficiality.UNOFFICIAL))
        assertEquals("mobile.settings_updates.channel_official_value", updateChannelLabelKey("official"))
        assertEquals("mobile.settings_updates.channel_official_value", updateChannelLabelKey("unknown"))
        assertEquals(UpdateChannel.OFFICIAL, UpdateChannel.fromId(null))
        assertEquals(listOf(UpdateChannel.OFFICIAL), UpdateChannel.ALL)

        val installedCode = SettingsFixture.installedVersionCode()
        val installed = SettingsFixture.latestManifest()
        assertEquals(installedCode, installed.versionCode)
        assertFalse(hasUpdateAvailable(installed, installedCode))
        val newer = parseSettingsUpdateManifest(
            Json.parseToJsonElement("""{"version":"0.17.0","versionCode":900015,"apkUrl":"https://example.test/a.apk"}"""),
        )!!
        assertTrue(hasUpdateAvailable(newer, installedCode))
        assertFalse(hasUpdateAvailable(null, installedCode))
        assertFalse(hasUpdateAvailable(newer.copy(versionCode = null), installedCode))
        assertEquals("check", updatesPrimaryMode(false, false, false))
        assertEquals("check", updatesPrimaryMode(false, true, false))
        assertEquals("download", updatesPrimaryMode(false, true, true))
        assertEquals("check", updatesPrimaryMode(true, true, true))
        assertEquals("mobile.settings_updates.update", updatesPrimaryLabelKey(true, true, true))
        assertEquals("mobile.settings_updates.download", updatesPrimaryLabelKey(false, true, true))
        assertEquals("mobile.settings_updates.check", updatesPrimaryLabelKey(false, false, false))
        assertNull(parseSettingsUpdateManifest(null))
        assertEquals(
            "mobile.settings_updates.channel_official_value",
            UpdateChannel.OFFICIAL.labelKey,
        )

        assertEquals("0.16.0-alpha", SettingsFixture.installedVersion())
        assertEquals(UpdateOfficiality.UNOFFICIAL, SettingsFixture.officiality())
        assertEquals(UpdateChannel.OFFICIAL, SettingsFixture.updateChannel())
        assertTrue(SettingsFixture.sideloadUpdates())
        assertFalse(SettingsFixture.hasInstallPermission())
        assertFalse(SettingsFixture.autoUpdate())
        assertTrue(SettingsFixture.showMessageText())
        assertTrue(SettingsFixture.isFixtureMode(FloraShellFixture.SettingsFeed))
        assertTrue(SettingsFixture.isFixtureMode(FloraShellFixture.SettingsNotifications))
        assertTrue(SettingsFixture.isFixtureMode(FloraShellFixture.SettingsPrivacy))
        assertTrue(SettingsFixture.isFixtureMode(FloraShellFixture.SettingsSecurity))
        assertTrue(SettingsFixture.isFixtureMode(FloraShellFixture.SettingsUpdates))
        assertEquals("mobile.settings_updates.phase_checking", AppUpdatePhase.CHECKING.labelKey)
        assertEquals("mobile.settings_updates.phase_installing", AppUpdatePhase.INSTALLING.labelKey)
    }
}
