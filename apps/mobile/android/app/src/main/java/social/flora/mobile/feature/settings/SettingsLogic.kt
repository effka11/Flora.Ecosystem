package social.flora.mobile.feature.settings

import java.util.Calendar
import java.util.Locale
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.intOrNull
import social.flora.design.FloraThemeId
import social.flora.navigation.FloraSurface

private val USERNAME_AT_PREFIX = Regex("^@+")
private val USERNAME_PATTERN = Regex("^[a-z0-9_]{3,50}$")

/** RN `parseSectionId`: unknown section ids fall back to [fallback] (`account`). */
fun parseSettingsSectionId(
    raw: String?,
    fallback: SettingsSectionId = SettingsSectionId.ACCOUNT,
): SettingsSectionId = SettingsSectionId.fromKey(raw) ?: fallback

/** Initial section of a split settings surface. */
fun initialSettingsSection(surface: FloraSurface): SettingsSectionId = when (surface) {
    FloraSurface.SETTINGS_PRIVACY -> SettingsSectionId.PRIVACY
    FloraSurface.SETTINGS_SECURITY -> SettingsSectionId.SECURITY
    FloraSurface.SETTINGS_NOTIFICATIONS -> SettingsSectionId.NOTIFICATIONS
    FloraSurface.SETTINGS_UPDATES -> SettingsSectionId.UPDATES
    FloraSurface.SETTINGS_FEED -> SettingsSectionId.FEED
    FloraSurface.SETTINGS_CUSTOMIZATION -> SettingsSectionId.CUSTOMIZATION
    else -> SettingsSectionId.ACCOUNT
}

/** RN `updateAccount` username normalization: strip leading `@`, lowercase. */
fun normalizeSettingsUsername(raw: String): String =
    raw.trim().replace(USERNAME_AT_PREFIX, "").lowercase(Locale.ROOT)

fun emptyAccountDraft(): SettingsAccountDraft = SettingsAccountDraft()

/** RN `accountDraftFromMe`. */
fun accountDraftFromMe(me: SettingsMe?): SettingsAccountDraft {
    if (me == null) return emptyAccountDraft()
    return SettingsAccountDraft(
        displayName = me.displayName.trim(),
        username = normalizeSettingsUsername(me.username),
        birthDate = me.birthDate.trim(),
        status = me.status.trim(),
    )
}

/** RN `accountDraftEqual`: compares trimmed/normalized fields. */
fun accountDraftEqual(a: SettingsAccountDraft, b: SettingsAccountDraft): Boolean =
    a.displayName.trim() == b.displayName.trim() &&
        normalizeSettingsUsername(a.username) == normalizeSettingsUsername(b.username) &&
        a.birthDate.trim() == b.birthDate.trim() &&
        a.status.trim() == b.status.trim()

/** RN `validateAccountDraft`; returns the i18n error key or null when valid. */
fun validateAccountDraft(draft: SettingsAccountDraft): String? {
    val name = draft.displayName.trim()
    val nick = normalizeSettingsUsername(draft.username)
    val status = draft.status.trim()
    if (name.isEmpty()) return "mobile.settings.error.name_required"
    if (!USERNAME_PATTERN.matches(nick)) return "mobile.settings.error.username_invalid"
    if (status.length > 150) return "mobile.settings.error.status_too_long"
    return null
}

/** RN `computeDirty`: account draft diff or a pending avatar change. */
fun settingsDirty(
    draft: SettingsAccountDraft,
    baseline: SettingsAccountDraft,
    avatarPending: SettingsAvatarPendingKind?,
): Boolean = !accountDraftEqual(draft, baseline) || avatarPending != null

/** RN `canDeleteAvatar` of `account_settings_tab.tsx`. */
fun canDeleteAvatar(
    serverHasAvatar: Boolean,
    avatarPending: SettingsAvatarPendingKind?,
): Boolean = avatarPending == SettingsAvatarPendingKind.UPLOAD ||
    (serverHasAvatar && avatarPending != SettingsAvatarPendingKind.REMOVE)

/** RN `onRequestSaveSettings` guard: null when nothing to confirm. */
fun settingsConfirmForSave(dirty: Boolean, saving: Boolean): SettingsConfirmKind? =
    if (dirty && !saving) SettingsConfirmKind.SAVE else null

/** RN `onRequestDiscardSettings` guard: null when nothing to confirm. */
fun settingsConfirmForDiscard(dirty: Boolean, saving: Boolean): SettingsConfirmKind? =
    if (dirty && !saving) SettingsConfirmKind.DISCARD else null

/** RN `onDismissConfirm`: saving keeps the modal open. */
fun settingsConfirmForDismiss(current: SettingsConfirmKind?, saving: Boolean): SettingsConfirmKind? =
    if (saving) current else null

fun settingsConfirmCopy(kind: SettingsConfirmKind): SettingsConfirmCopy = when (kind) {
    SettingsConfirmKind.SAVE -> SettingsConfirmCopy(
        icon = "checkmark-circle-outline",
        titleKey = "mobile.settings.confirm.save_title",
        bodyKey = "mobile.settings.confirm.save_body",
        actionKey = "mobile.settings.confirm.save_action",
        busyKey = "mobile.settings.confirm.busy_save",
        danger = false,
    )

    SettingsConfirmKind.DISCARD -> SettingsConfirmCopy(
        icon = "close-circle-outline",
        titleKey = "mobile.settings.confirm.reset_title",
        bodyKey = "mobile.settings.confirm.reset_body",
        actionKey = "mobile.settings.confirm.reset_action",
        busyKey = "mobile.settings.confirm.busy_reset",
        danger = true,
    )
}

/**
 * RN `useFloraThemeDraft` state: selecting applies a preview immediately,
 * commit persists it, discard/leave restores the saved theme.
 */
data class SettingsThemeDraft(
    val saved: FloraThemeId,
    val preview: FloraThemeId? = null,
) {
    val effective: FloraThemeId get() = preview ?: saved
    val dirty: Boolean get() = preview != null

    fun select(themeId: FloraThemeId): SettingsThemeDraft {
        val nextPreview = if (themeId == saved) null else themeId
        return if (nextPreview == preview) this else copy(preview = nextPreview)
    }

    fun commit(): SettingsThemeDraft =
        if (preview == null) this else SettingsThemeDraft(saved = preview, preview = null)

    fun discard(): SettingsThemeDraft =
        if (preview == null) this else copy(preview = null)
}

/** Local calendar day used by the birth-date mask validation. */
data class BirthDateToday(val year: Int, val month: Int, val day: Int)

fun currentBirthDateToday(): BirthDateToday {
    val calendar = Calendar.getInstance()
    return BirthDateToday(
        year = calendar.get(Calendar.YEAR),
        month = calendar.get(Calendar.MONTH) + 1,
        day = calendar.get(Calendar.DAY_OF_MONTH),
    )
}

private val ISO_DATE_PATTERN = Regex("^(\\d{4})-(\\d{2})-(\\d{2})$")
private val DAYS_IN_MONTH = intArrayOf(31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31)
private const val BIRTH_YEAR_MIN = 1900
private const val BIRTH_YEAR_MAX = 2100

private fun isLeapYear(year: Int): Boolean =
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0

private fun isDateNotAfterToday(
    day: Int,
    month: Int,
    year: Int,
    today: BirthDateToday,
): Boolean {
    if (year > today.year) return false
    if (year < today.year) return true
    if (month > today.month) return false
    if (month < today.month) return true
    return day <= today.day
}

private fun isYearPrefixAllowed(prefix: String, today: BirthDateToday): Boolean {
    if (prefix.isEmpty()) return true
    for (year in BIRTH_YEAR_MIN..today.year) {
        if (year.toString().startsWith(prefix)) return true
    }
    return false
}

private fun isPartialBirthDateNotInFuture(
    digits: String,
    today: BirthDateToday,
): Boolean {
    if (digits.length < 4) return true
    val day = digits.substring(0, 2).toInt()
    val month = digits.substring(2, 4).toInt()
    val yearDigits = digits.substring(4)
    if (yearDigits.length == 4) {
        val year = yearDigits.toInt()
        if (year > today.year) return false
        return isDateNotAfterToday(day, month, year, today)
    }
    if (yearDigits.isEmpty()) return true
    for (year in BIRTH_YEAR_MIN..today.year) {
        if (!year.toString().startsWith(yearDigits)) continue
        if (isDateNotAfterToday(day, month, year, today)) return true
    }
    return false
}

private fun maxDayForMonth(month: Int, yearDigits: String, today: BirthDateToday): Int {
    if (month < 1 || month > 12) return 0
    var maxDay: Int = if (month == 2) {
        if (yearDigits.length == 4) {
            val year = yearDigits.toInt()
            if (year in BIRTH_YEAR_MIN..BIRTH_YEAR_MAX) {
                if (isLeapYear(year)) 29 else 28
            } else {
                28
            }
        } else {
            28
        }
    } else {
        DAYS_IN_MONTH[month - 1]
    }
    if (yearDigits.length == 4) {
        val year = yearDigits.toInt()
        if (year == today.year && month == today.month) {
            maxDay = minOf(maxDay, today.day)
        }
    }
    return maxDay
}

private fun isPartialBirthDateValid(digits: String, today: BirthDateToday): Boolean {
    if (digits.length < 4) return true
    val day = digits.substring(0, 2).toInt()
    val month = digits.substring(2, 4).toInt()
    val yearDigits = digits.substring(4)
    if (month < 1 || month > 12 || day < 1) return false
    if (day > maxDayForMonth(month, yearDigits, today)) return false
    if (yearDigits.isNotEmpty() && !isYearPrefixAllowed(yearDigits, today)) return false
    if (!isPartialBirthDateNotInFuture(digits, today)) return false
    if (digits.length == 8) return birthDateDigitsToIso(digits, today) != null
    return true
}

/** RN `isBirthDateDigitAllowed`: can [digit] be appended to [partialDigits]. */
fun isBirthDateDigitAllowed(
    partialDigits: String,
    digit: String,
    today: BirthDateToday = currentBirthDateToday(),
): Boolean {
    if (!Regex("^\\d$").matches(digit)) return false
    val pos = partialDigits.length
    if (pos >= 8) return false
    when (pos) {
        0 -> if (digit !in "0123") return false
        1 -> {
            val dayTens = partialDigits[0]
            if (dayTens == '0' && digit == "0") return false
            if (dayTens == '3' && digit !in "01") return false
        }

        2 -> if (digit !in "01") return false
        3 -> {
            val monthTens = partialDigits[2]
            if (monthTens == '0' && digit !in "123456789") return false
            if (monthTens == '1' && digit !in "012") return false
        }
    }
    val next = partialDigits + digit
    return isPartialBirthDateValid(next, today)
}

private fun filterBirthDateDigitsForward(raw: String, today: BirthDateToday): String {
    var result = ""
    for (ch in raw) {
        if (!isBirthDateDigitAllowed(result, ch.toString(), today)) break
        result += ch
        if (result.length >= 8) break
    }
    return result
}

/** RN `filterBirthDateDigits`: keeps only a valid DDMMYYYY prefix. */
fun filterBirthDateDigits(
    attempted: String,
    previousDigits: String = "",
    today: BirthDateToday = currentBirthDateToday(),
): String {
    val raw = attempted.filter { it in '0'..'9' }.take(8)
    if (raw.isEmpty()) return ""
    if (raw.length == 8 && birthDateDigitsToIso(raw, today) != null) return raw
    val previous = previousDigits.filter { it in '0'..'9' }
    if (previous.isNotEmpty() && raw.length < previous.length) {
        return filterBirthDateDigitsForward(raw, today)
    }
    if (previous.isNotEmpty() && raw.startsWith(previous)) {
        var result = previous
        for (ch in raw.substring(previous.length)) {
            if (!isBirthDateDigitAllowed(result, ch.toString(), today)) break
            result += ch
        }
        return result
    }
    return filterBirthDateDigitsForward(raw, today)
}

/** RN `isoToBirthDateDigits`: `yyyy-MM-dd` → `ddMMyyyy`. */
fun isoToBirthDateDigits(iso: String): String {
    val match = ISO_DATE_PATTERN.matchEntire(iso.trim()) ?: return ""
    return "${match.groupValues[3]}${match.groupValues[2]}${match.groupValues[1]}"
}

/** RN `formatBirthDateDigits`: `ddMMyyyy` → `dd.MM.yyyy` (partial allowed). */
fun formatBirthDateDigits(digits: String): String {
    val clean = digits.filter { it in '0'..'9' }.take(8)
    if (clean.isEmpty()) return ""
    val out = StringBuilder(clean.substring(0, minOf(2, clean.length)))
    if (clean.length > 2) out.append(".").append(clean.substring(2, minOf(4, clean.length)))
    if (clean.length > 4) out.append(".").append(clean.substring(4, minOf(8, clean.length)))
    return out.toString()
}

/** RN `isoToBirthDateDisplay`. */
fun isoToBirthDateDisplay(iso: String): String {
    val digits = isoToBirthDateDigits(iso)
    return if (digits.isEmpty()) "" else formatBirthDateDigits(digits)
}

/** RN `birthDateDigitsToIso`: complete valid `ddMMyyyy` → `yyyy-MM-dd` or null. */
fun birthDateDigitsToIso(
    digits: String,
    today: BirthDateToday = currentBirthDateToday(),
): String? {
    val clean = digits.filter { it in '0'..'9' }
    if (clean.length != 8) return null
    val day = clean.substring(0, 2).toInt()
    val month = clean.substring(2, 4).toInt()
    val year = clean.substring(4, 8).toInt()
    if (day < 1 || day > 31 || month < 1 || month > 12) return null
    if (year < BIRTH_YEAR_MIN || year > today.year) return null
    if (!isDateNotAfterToday(day, month, year, today)) return null
    val maxDay = if (month == 2) {
        if (isLeapYear(year)) 29 else 28
    } else {
        DAYS_IN_MONTH[month - 1]
    }
    if (day > maxDay) return null
    return "${year.toString().padStart(4, '0')}-" +
        "${month.toString().padStart(2, '0')}-" +
        day.toString().padStart(2, '0')
}

fun isBirthDateDigitsComplete(digits: String): Boolean =
    digits.filter { it in '0'..'9' }.length == 8

/** Parses `GET /api/auth/me` into the settings subset (camel/Pascal/snake keys). */
internal fun parseSettingsMe(body: JsonElement?): SettingsMe? {
    val obj = body as? JsonObject ?: return null
    return SettingsMe(
        userUuid = obj.readString("userUuid", "UserUuid", "user_uuid").orEmpty(),
        username = obj.readString("username", "Username")
            .orEmpty()
            .replace(USERNAME_AT_PREFIX, ""),
        displayName = obj.readString("displayName", "DisplayName", "display_name").orEmpty(),
        birthDate = obj.readString("birthDate", "BirthDate", "birth_date").orEmpty(),
        status = obj.readString("status", "Status").orEmpty(),
        avatarUuid = obj.readString("avatarUuid", "AvatarUuid", "avatar_uuid")?.takeIf { it.isNotEmpty() },
        accountBlocked = obj.readBoolean("accountBlocked", "AccountBlocked") ?: false,
        email = obj.readString("email", "Email").orEmpty(),
        phone = obj.readString("phone", "Phone").orEmpty(),
    )
}

// --- Feed / privacy / notifications drafts ---

fun defaultFeedSettings(): SettingsFeedDraft = SettingsFeedDraft()

fun defaultPrivacySettings(): SettingsPrivacyDraft = SettingsPrivacyDraft()

fun defaultNotificationsSettings(): SettingsNotificationsDraft = SettingsNotificationsDraft()

fun settingsFeedDraftEqual(a: SettingsFeedDraft, b: SettingsFeedDraft): Boolean = a == b

fun settingsPrivacyDraftEqual(a: SettingsPrivacyDraft, b: SettingsPrivacyDraft): Boolean = a == b

fun settingsNotificationsDraftEqual(
    a: SettingsNotificationsDraft,
    b: SettingsNotificationsDraft,
): Boolean = a == b

/** RN `maskQuietTimeInput`: normalize quiet-hours typing to `HH:MM`. */
fun maskQuietTimeInput(raw: String): String {
    val digits = raw.filter { it in '0'..'9' }.take(4)
    if (digits.length <= 2) return digits
    return "${digits.substring(0, 2)}:${digits.substring(2)}"
}

/**
 * Keeps the caret on the same ordinal digit after a mask rewrites the text
 * (e.g. `235` -> `23:5`, `194` -> `+194`), so appending digits stays at the end.
 */
fun mapMaskedSelection(raw: String, rawOffset: Int, masked: String): Int {
    val digitsBefore = raw.take(rawOffset.coerceIn(0, raw.length)).count { it in '0'..'9' }
    if (digitsBefore == 0) {
        var i = 0
        while (i < masked.length && masked[i] !in '0'..'9') i++
        return i
    }
    var seen = 0
    for (i in masked.indices) {
        if (masked[i] in '0'..'9') {
            seen++
            if (seen == digitsBefore) return i + 1
        }
    }
    return masked.length
}

private val QUIET_TIME_PATTERN = Regex("^\\d{2}:\\d{2}$")

/** RN `parseTime`: accepts only valid `HH:MM`, otherwise keeps [fallback]. */
fun normalizeQuietTime(raw: String?, fallback: String): String {
    val trimmed = raw?.trim() ?: return fallback
    if (!QUIET_TIME_PATTERN.matches(trimmed)) return fallback
    val parts = trimmed.split(":")
    val hours = parts[0].toIntOrNull() ?: return fallback
    val minutes = parts[1].toIntOrNull() ?: return fallback
    if (hours !in 0..23 || minutes !in 0..59) return fallback
    return "${hours.toString().padStart(2, '0')}:${minutes.toString().padStart(2, '0')}"
}

/** RN `normalizeNotificationsDraft`: time clamping and fallback rows. */
fun normalizeNotificationsDraft(draft: SettingsNotificationsDraft): SettingsNotificationsDraft {
    val base = SettingsNotificationsDraft()
    val events = defaultNotificationEvents().mapValues { (key, fallback) ->
        draft.events[key] ?: fallback
    }
    return draft.copy(
        quietFrom = normalizeQuietTime(draft.quietFrom, base.quietFrom),
        quietTo = normalizeQuietTime(draft.quietTo, base.quietTo),
        events = events,
    )
}

/** Parses `GET /api/auth/me/feed-settings` (camel/Pascal keys). */
internal fun parseSettingsFeed(body: JsonElement?): SettingsFeedDraft? {
    val obj = body as? JsonObject ?: return null
    val defaults = SettingsFeedDraft()
    return SettingsFeedDraft(
        freshness = FeedFreshness.fromValue(obj.readString("freshness", "Freshness")),
        exploration = FeedExploration.fromValue(obj.readString("exploration", "Exploration")),
        authorDiversity = FeedAuthorDiversity.fromValue(
            obj.readString("authorDiversity", "AuthorDiversity"),
        ),
        seenPosts = FeedSeenPostsMode.fromValue(obj.readString("seenPosts", "SeenPosts")),
        showReposts = obj.readBoolean("showReposts", "ShowReposts") ?: defaults.showReposts,
        communityPosts = obj.readBoolean("communityPosts", "CommunityPosts") ?: defaults.communityPosts,
    )
}

/** Parses `GET /api/auth/me/privacy` (camel/Pascal keys). */
internal fun parseSettingsPrivacy(body: JsonElement?): SettingsPrivacyDraft? {
    val obj = body as? JsonObject ?: return null
    val defaults = SettingsPrivacyDraft()
    return SettingsPrivacyDraft(
        friendsVisibility = PrivacyVisibility.fromValue(
            obj.readString("friendsVisibility", "FriendsVisibility"),
            defaults.friendsVisibility,
        ),
        subscriptionsVisibility = PrivacyVisibility.fromValue(
            obj.readString("subscriptionsVisibility", "SubscriptionsVisibility"),
            defaults.subscriptionsVisibility,
        ),
        postsVisibility = PrivacyVisibility.fromValue(
            obj.readString("postsVisibility", "PostsVisibility"),
            defaults.postsVisibility,
        ),
        likesVisibility = PrivacyVisibility.fromValue(
            obj.readString("likesVisibility", "LikesVisibility"),
            defaults.likesVisibility,
        ),
        repostsVisibility = PrivacyVisibility.fromValue(
            obj.readString("repostsVisibility", "RepostsVisibility"),
            defaults.repostsVisibility,
        ),
        messagesFrom = MessagesFrom.fromValue(
            obj.readString("messagesFrom", "MessagesFrom"),
        ),
        commentsFrom = PrivacyVisibility.fromValue(
            obj.readString("commentsFrom", "CommentsFrom"),
            defaults.commentsFrom,
        ),
        onlineFriends = OnlineVisibility.fromValue(
            obj.readString("onlineFriends", "OnlineFriends"),
            defaults.onlineFriends,
        ),
        onlineStrangers = OnlineVisibility.fromValue(
            obj.readString("onlineStrangers", "OnlineStrangers"),
            defaults.onlineStrangers,
        ),
    )
}

/** Parses `GET /api/auth/me/security`. */
internal fun parseSettingsSecurityStatus(body: JsonElement?): SettingsSecurityStatus? {
    val obj = body as? JsonObject ?: return null
    return SettingsSecurityStatus(
        emailVerified = obj.readBoolean("emailVerified", "EmailVerified") ?: false,
        phoneVerified = obj.readBoolean("phoneVerified", "PhoneVerified") ?: false,
    )
}

/** Parses `POST /api/auth/me/email/change`. */
internal fun parseSettingsEmailChange(body: JsonElement?): SettingsEmailChange? {
    val obj = body as? JsonObject ?: return null
    return SettingsEmailChange(
        changeToken = obj.readString("changeToken", "ChangeToken").orEmpty(),
        devVerificationCode = obj.readString("devVerificationCode", "DevVerificationCode")
            ?.takeIf { it.isNotEmpty() },
    )
}

private fun parseArrayItems(body: JsonElement?): List<JsonObject> {
    val raw: JsonElement? = when (body) {
        is JsonArray -> body
        is JsonObject -> body["items"] ?: body["Items"]
        else -> null
    }
    val array = raw as? JsonArray ?: return emptyList()
    return array.mapNotNull { it as? JsonObject }
}

/** Parses `GET /api/auth/me/blocks` (bare array or `items`). */
internal fun parseSettingsBlocklist(body: JsonElement?): List<SettingsBlocklistEntry> =
    parseArrayItems(body).mapNotNull { row ->
        val userUuid = row.readString("userUuid", "UserUuid").orEmpty()
        if (userUuid.isEmpty()) return@mapNotNull null
        SettingsBlocklistEntry(
            userUuid = userUuid,
            username = row.readString("username", "Username").orEmpty(),
            displayName = row.readString("displayName", "DisplayName").orEmpty(),
        )
    }

/** Parses `GET /api/auth/me/feed/hidden-authors`. */
internal fun parseSettingsHiddenAuthors(body: JsonElement?): List<SettingsHiddenAuthor> =
    parseArrayItems(body).mapNotNull { row ->
        val userUuid = row.readString("userUuid", "UserUuid").orEmpty()
        if (userUuid.isEmpty()) return@mapNotNull null
        SettingsHiddenAuthor(
            userUuid = userUuid,
            username = row.readString("username", "Username").orEmpty(),
            displayName = row.readString("displayName", "DisplayName").orEmpty(),
        )
    }

/** Parses `GET /api/auth/me/feed/dismissed-communities`. */
internal fun parseSettingsHiddenCommunities(body: JsonElement?): List<SettingsHiddenCommunity> =
    parseArrayItems(body).mapNotNull { row ->
        val communityId = row.readString("communityId", "CommunityId").orEmpty()
        if (communityId.isEmpty()) return@mapNotNull null
        SettingsHiddenCommunity(
            communityId = communityId,
            name = row.readString("name", "Name").orEmpty(),
            slug = row.readString("slug", "Slug").orEmpty(),
        )
    }

// --- Security form validation ---

fun validateEmailBegin(email: String, password: String): String? = when {
    email.trim().isEmpty() -> "mobile.settings_security.error_email_required"
    password.trim().isEmpty() -> "mobile.settings_security.error_password_required"
    else -> null
}

fun validateEmailConfirm(code: String): String? =
    if (code.trim().isEmpty()) "mobile.settings_security.error_code_required" else null

fun validatePhoneChange(phone: String, password: String): String? = when {
    phoneApiValue(phone).isEmpty() -> "mobile.settings_security.error_phone_required"
    password.trim().isEmpty() -> "mobile.settings_security.error_password_required"
    else -> null
}

fun validatePasswordChange(current: String, new: String, confirm: String): String? = when {
    current.trim().isEmpty() -> "mobile.settings_security.error_current_password_required"
    new.length < 8 -> "mobile.settings_security.password_too_short"
    new != confirm -> "mobile.settings_security.password_mismatch"
    else -> null
}

fun validateDeleteAccount(password: String, confirmed: Boolean): String? = when {
    password.trim().isEmpty() -> "mobile.settings_security.error_delete_password_required"
    !confirmed -> "mobile.settings_security.confirm_understand"
    else -> null
}

// --- Phone number helpers (RN `lib/phone_number` subset used by the field) ---

/** Normalized stored/edited phone: `+` plus digits only. */
fun phoneDigits(value: String): String {
    val digits = value.filter { it in '0'..'9' }
    return if (digits.isEmpty()) "" else "+$digits"
}

/** RN `phoneDisplayFromStored` for the stored strings the security tab receives. */
fun phoneDisplayFromStored(stored: String): String {
    val trimmed = stored.trim()
    if (trimmed.isEmpty()) return ""
    val digits = trimmed.filter { it in '0'..'9' }
    if (digits.isEmpty()) return ""
    return if (trimmed.startsWith("+")) "+$digits" else trimmed
}

/** As-you-type sanitize: keeps the leading `+` and digits (max 15 digits). */
fun formatPhoneInput(raw: String): String {
    val digits = raw.filter { it in '0'..'9' }.take(15)
    if (digits.isEmpty()) return ""
    return "+$digits"
}

fun phoneDraftEqualsStored(draft: String, stored: String): Boolean =
    phoneDigits(draft) == phoneDigits(phoneDisplayFromStored(stored)) ||
        (phoneDigits(draft).isEmpty() && phoneDigits(phoneDisplayFromStored(stored)).isEmpty())

fun phoneApiValue(draft: String): String {
    val digits = draft.filter { it in '0'..'9' }
    if (digits.isEmpty()) return ""
    return "+$digits"
}

// --- Updates helpers ---

fun updateChannelLabelKey(id: String): String = UpdateChannel.fromId(id).labelKey

fun hasUpdateAvailable(latest: SettingsUpdateManifest?, installedCode: Int): Boolean =
    latest?.versionCode != null && latest.versionCode > installedCode

/** RN `primaryMode`: falls back to a plain check when the APK URL is absent. */
fun updatesPrimaryMode(
    hasInstallPerm: Boolean,
    updateAvailable: Boolean,
    hasApkUrl: Boolean,
): String = if (!hasInstallPerm && updateAvailable && hasApkUrl) "download" else "check"

fun updatesPrimaryLabelKey(
    hasInstallPerm: Boolean,
    updateAvailable: Boolean,
    hasApkUrl: Boolean,
): String = when {
    hasInstallPerm -> "mobile.settings_updates.update"
    updatesPrimaryMode(hasInstallPerm, updateAvailable, hasApkUrl) == "download" ->
        "mobile.settings_updates.download"
    else -> "mobile.settings_updates.check"
}

fun officialityLabelKey(officiality: UpdateOfficiality?): String = when (officiality) {
    null -> "mobile.settings_updates.officiality_checking"
    UpdateOfficiality.OFFICIAL -> "mobile.settings_updates.officiality_official"
    UpdateOfficiality.UNOFFICIAL -> "mobile.settings_updates.officiality_unofficial"
}

fun parseSettingsUpdateManifest(body: JsonElement?): SettingsUpdateManifest? {
    val obj = body as? JsonObject ?: return null
    return SettingsUpdateManifest(
        version = obj.readString("version", "Version").orEmpty(),
        versionCode = obj.readInt("versionCode", "VersionCode"),
        apkUrl = obj.readString("apkUrl", "ApkUrl")?.takeIf { it.isNotEmpty() },
    )
}

private fun JsonObject.readString(vararg names: String): String? {
    for (name in names) {
        val value = this[name] ?: continue
        if (value is JsonNull) continue
        val primitive = value as? JsonPrimitive ?: continue
        if (primitive.isString) return primitive.content
    }
    return null
}

private fun JsonObject.readBoolean(vararg names: String): Boolean? {
    for (name in names) {
        val value = this[name] ?: continue
        if (value is JsonNull) continue
        val primitive = value as? JsonPrimitive ?: continue
        primitive.booleanOrNull?.let { return it }
    }
    return null
}

private fun JsonObject.readInt(vararg names: String): Int? {
    for (name in names) {
        val value = this[name] ?: continue
        if (value is JsonNull) continue
        val primitive = value as? JsonPrimitive ?: continue
        if (primitive.isString) continue
        primitive.intOrNull?.let { return it }
    }
    return null
}
