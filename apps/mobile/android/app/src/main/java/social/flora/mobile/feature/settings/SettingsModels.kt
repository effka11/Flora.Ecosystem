package social.flora.mobile.feature.settings

/** Sections of the RN settings pager (`SETTINGS_SECTIONS` order). */
enum class SettingsSectionId(val key: String, val labelKey: String) {
    ACCOUNT("account", "mobile.settings.section.account"),
    PRIVACY("privacy", "mobile.settings.section.privacy"),
    SECURITY("security", "mobile.settings.section.security"),
    NOTIFICATIONS("notifications", "mobile.settings.section.notifications"),
    UPDATES("updates", "mobile.settings.section.updates"),
    FEED("feed", "mobile.settings.section.feed"),
    CUSTOMIZATION("customization", "mobile.settings.section.customization"),
    ;

    companion object {
        val ALL: List<SettingsSectionId> = entries

        fun fromKey(raw: String?): SettingsSectionId? =
            entries.firstOrNull { section -> section.key == raw }
    }
}

/** `GET /api/auth/me` fields used by the settings account/security sections. */
data class SettingsMe(
    val userUuid: String = "",
    val username: String = "",
    val displayName: String = "",
    val birthDate: String = "",
    val status: String = "",
    val avatarUuid: String? = null,
    val accountBlocked: Boolean = false,
    val email: String = "",
    val phone: String = "",
)

/** RN `SettingsAccountDraft` (`packages/flora_client_core/src/auth/account_settings.ts`). */
data class SettingsAccountDraft(
    val displayName: String = "",
    val username: String = "",
    val birthDate: String = "",
    val status: String = "",
)

/** Local avatar draft applied only on save (RN `SettingsAvatarPending`). */
enum class SettingsAvatarPendingKind {
    UPLOAD,
    REMOVE,
}

/** RN `SettingsConfirmKind`: save or discard confirmation modal. */
enum class SettingsConfirmKind {
    SAVE,
    DISCARD,
}

/** Native alert confirmations of the account section. */
enum class SettingsAlertKind {
    DELETE_AVATAR,
    LOGOUT,
}

/** Copy and accent of one [SettingsConfirmKind] (`settings_confirm_modal.tsx` COPY). */
data class SettingsConfirmCopy(
    val icon: String,
    val titleKey: String,
    val bodyKey: String,
    val actionKey: String,
    val busyKey: String,
    val danger: Boolean,
)

/** RN `FeedFreshness` option (`@flora/client-core/contracts`). */
enum class FeedFreshness(val value: String, val labelKey: String) {
    FRESH("fresh", "mobile.settings_feed.freshness_fresh"),
    BALANCED("balanced", "mobile.settings_feed.freshness_balanced"),
    POPULAR("popular", "mobile.settings_feed.freshness_popular"),
    ;

    companion object {
        fun fromValue(raw: String?): FeedFreshness =
            entries.firstOrNull { it.value == raw } ?: BALANCED
    }
}

/** RN `FeedExploration` option. */
enum class FeedExploration(val value: String, val labelKey: String) {
    OFF("off", "mobile.settings_feed.exploration_off"),
    LOW("low", "mobile.settings_feed.exploration_low"),
    STANDARD("standard", "mobile.settings_feed.exploration_standard"),
    HIGH("high", "mobile.settings_feed.exploration_high"),
    ;

    companion object {
        fun fromValue(raw: String?): FeedExploration =
            entries.firstOrNull { it.value == raw } ?: STANDARD
    }
}

/** RN `FeedAuthorDiversity` option. */
enum class FeedAuthorDiversity(val value: String, val labelKey: String) {
    STRICT("strict", "mobile.settings_feed.author_diversity_strict"),
    STANDARD("standard", "mobile.settings_feed.author_diversity_standard"),
    OFF("off", "mobile.settings_feed.author_diversity_off"),
    ;

    companion object {
        fun fromValue(raw: String?): FeedAuthorDiversity =
            entries.firstOrNull { it.value == raw } ?: STANDARD
    }
}

/** RN `FeedSeenPostsMode` option. */
enum class FeedSeenPostsMode(val value: String, val labelKey: String) {
    SHOW("show", "mobile.settings_feed.seen_posts_show"),
    DEMOTE("demote", "mobile.settings_feed.seen_posts_demote"),
    HIDE("hide", "mobile.settings_feed.seen_posts_hide"),
    ;

    companion object {
        fun fromValue(raw: String?): FeedSeenPostsMode =
            entries.firstOrNull { it.value == raw } ?: DEMOTE
    }
}

/** RN `SettingsFeedDraft` (`defaultFeedDraft` defaults). */
data class SettingsFeedDraft(
    val freshness: FeedFreshness = FeedFreshness.BALANCED,
    val exploration: FeedExploration = FeedExploration.STANDARD,
    val authorDiversity: FeedAuthorDiversity = FeedAuthorDiversity.STANDARD,
    val seenPosts: FeedSeenPostsMode = FeedSeenPostsMode.DEMOTE,
    val showReposts: Boolean = true,
    val communityPosts: Boolean = true,
)

/** RN `PrivacyVisibility`. */
enum class PrivacyVisibility(val value: String, val labelKey: String) {
    ALL("all", "mobile.settings_privacy.visibility_all"),
    FRIENDS("friends", "mobile.settings_privacy.visibility_friends"),
    NONE("none", "mobile.settings_privacy.visibility_none"),
    ;

    companion object {
        fun fromValue(raw: String?, fallback: PrivacyVisibility = ALL): PrivacyVisibility =
            entries.firstOrNull { it.value == raw } ?: fallback
    }
}

/** RN `MessagesFrom`. */
enum class MessagesFrom(val value: String, val labelKey: String) {
    ALL("all", "mobile.settings_privacy.visibility_all"),
    FRIENDS("friends", "mobile.settings_privacy.visibility_friends"),
    ;

    companion object {
        fun fromValue(raw: String?): MessagesFrom =
            entries.firstOrNull { it.value == raw } ?: ALL
    }
}

/** RN `OnlineVisibility`. */
enum class OnlineVisibility(val value: String, val labelKey: String) {
    VISIBLE("visible", "mobile.settings_privacy.online_visible"),
    HIDDEN("hidden", "mobile.settings_privacy.online_hidden"),
    ;

    companion object {
        fun fromValue(raw: String?, fallback: OnlineVisibility): OnlineVisibility =
            entries.firstOrNull { it.value == raw } ?: fallback
    }
}

/** RN `SettingsPrivacyDraft` (`DEFAULT_PRIVACY` defaults). */
data class SettingsPrivacyDraft(
    val friendsVisibility: PrivacyVisibility = PrivacyVisibility.ALL,
    val subscriptionsVisibility: PrivacyVisibility = PrivacyVisibility.ALL,
    val postsVisibility: PrivacyVisibility = PrivacyVisibility.ALL,
    val likesVisibility: PrivacyVisibility = PrivacyVisibility.FRIENDS,
    val repostsVisibility: PrivacyVisibility = PrivacyVisibility.ALL,
    val messagesFrom: MessagesFrom = MessagesFrom.ALL,
    val commentsFrom: PrivacyVisibility = PrivacyVisibility.ALL,
    val onlineFriends: OnlineVisibility = OnlineVisibility.VISIBLE,
    val onlineStrangers: OnlineVisibility = OnlineVisibility.HIDDEN,
)

/** RN `NotificationChannelKey` order of the event matrix columns. */
enum class NotificationChannelKey(val value: String, val labelKey: String) {
    IN_APP("inApp", "mobile.settings_notifications.channel_in_app"),
    PUSH("push", "mobile.settings_notifications.channel_push"),
    EMAIL("email", "mobile.settings_notifications.channel_email"),
}

/** RN `NotificationEventKey` order of the event matrix rows. */
enum class NotificationEventKey(val value: String, val labelKey: String) {
    MESSAGES("messages", "mobile.settings_notifications.event.messages"),
    MENTIONS("mentions", "mobile.settings_notifications.event.mentions"),
    FRIEND_REQUESTS("friendRequests", "mobile.settings_notifications.event.friend_requests"),
    LIKES("likes", "mobile.settings_notifications.event.likes"),
    FRIEND_POSTS("friendPosts", "mobile.settings_notifications.event.friend_posts"),
    COMMUNITY_INVITES("communityInvites", "mobile.settings_notifications.event.community_invites"),
}

/** One row of the notification event matrix. */
data class NotificationEventRow(
    val inApp: Boolean,
    val push: Boolean,
    val email: Boolean,
) {
    fun get(channel: NotificationChannelKey): Boolean = when (channel) {
        NotificationChannelKey.IN_APP -> inApp
        NotificationChannelKey.PUSH -> push
        NotificationChannelKey.EMAIL -> email
    }

    fun withChannel(channel: NotificationChannelKey, value: Boolean): NotificationEventRow = when (channel) {
        NotificationChannelKey.IN_APP -> copy(inApp = value)
        NotificationChannelKey.PUSH -> copy(push = value)
        NotificationChannelKey.EMAIL -> copy(email = value)
    }
}

/** RN `SettingsNotificationsDraft`. */
data class SettingsNotificationsDraft(
    val pushEnabled: Boolean = true,
    val emailEnabled: Boolean = true,
    val quietMode: Boolean = false,
    val quietFrom: String = "23:00",
    val quietTo: String = "08:00",
    val quietAllowImportant: Boolean = true,
    val events: Map<NotificationEventKey, NotificationEventRow> = defaultNotificationEvents(),
)

fun defaultNotificationEvents(): Map<NotificationEventKey, NotificationEventRow> = linkedMapOf(
    NotificationEventKey.MESSAGES to NotificationEventRow(inApp = true, push = true, email = true),
    NotificationEventKey.MENTIONS to NotificationEventRow(inApp = true, push = true, email = true),
    NotificationEventKey.FRIEND_REQUESTS to NotificationEventRow(inApp = true, push = true, email = true),
    NotificationEventKey.LIKES to NotificationEventRow(inApp = true, push = true, email = false),
    NotificationEventKey.FRIEND_POSTS to NotificationEventRow(inApp = true, push = false, email = false),
    NotificationEventKey.COMMUNITY_INVITES to NotificationEventRow(inApp = true, push = true, email = true),
)

/** `GET /api/auth/me/security` subset used by the security section. */
data class SettingsSecurityStatus(
    val emailVerified: Boolean = false,
    val phoneVerified: Boolean = false,
)

/** `POST /api/auth/me/email/change` result. */
data class SettingsEmailChange(
    val changeToken: String = "",
    val devVerificationCode: String? = null,
)

/** `GET /api/auth/me/blocks` row. */
data class SettingsBlocklistEntry(
    val userUuid: String,
    val username: String,
    val displayName: String,
)

/** `GET /api/auth/me/feed/hidden-authors` row. */
data class SettingsHiddenAuthor(
    val userUuid: String,
    val username: String,
    val displayName: String,
)

/** `GET /api/auth/me/feed/dismissed-communities` row. */
data class SettingsHiddenCommunity(
    val communityId: String,
    val name: String,
    val slug: String,
)

/** RN `InstalledBuildOfficiality`. */
enum class UpdateOfficiality(val value: String) {
    OFFICIAL("official"),
    UNOFFICIAL("unofficial"),
}

/** RN `FLORA_APK_UPDATE_CHANNELS` (one channel today). */
enum class UpdateChannel(val id: String, val labelKey: String) {
    OFFICIAL("official", "mobile.settings_updates.channel_official_value"),
    ;

    companion object {
        val ALL: List<UpdateChannel> = entries

        fun fromId(id: String?): UpdateChannel =
            entries.firstOrNull { it.id == id } ?: OFFICIAL
    }
}

/** RN `AndroidUpdateManifest` subset shown by the updates section. */
data class SettingsUpdateManifest(
    val version: String = "",
    val versionCode: Int? = null,
    val apkUrl: String? = null,
)

/** RN `ApkUpdatePhase`. */
enum class AppUpdatePhase(val value: String, val labelKey: String) {
    CHECKING("checking", "mobile.settings_updates.phase_checking"),
    PERMISSION("permission", "mobile.settings_updates.phase_permission"),
    DOWNLOADING("downloading", "mobile.settings_updates.phase_downloading"),
    VERIFYING("verifying", "mobile.settings_updates.phase_verifying"),
    INSTALLING("installing", "mobile.settings_updates.phase_installing"),
    DONE("done", "mobile.settings_updates.phase_done"),
    ERROR("error", "mobile.settings_updates.phase_error"),
}

/** RN `ApkUpdateProgress` (message already resolved for display). */
data class AppUpdateProgress(
    val phase: AppUpdatePhase,
    val fraction: Float? = null,
    val message: String? = null,
)
