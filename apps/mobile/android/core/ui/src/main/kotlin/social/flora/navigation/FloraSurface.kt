package social.flora.navigation

import social.flora.ui.FloraTab

/**
 * Navigable destinations of the native shell.
 *
 * Ids match the mobile `surface` entries of `design/layout/surfaces.json`
 * (30 surfaces after decision D3, plan §5). `tab` is set only for surfaces
 * that belong to one of the five bottom-tab stacks; drawer stacks (communities,
 * settings, people, contribute), auth and root destinations keep it null.
 */
enum class FloraSurface(
    val id: String,
    val tab: FloraTab?,
    val requiresAuth: Boolean,
    val isTabRoot: Boolean = false,
) {
    LOGIN("login", null, false),
    REGISTER("register", null, false),
    COMPLETE_PROFILE("complete_profile", null, false),
    FEED("feed", FloraTab.FEED, true, isTabRoot = true),
    FEED_COMPOSE("feed_compose", FloraTab.FEED, true),
    COMMUNITIES("communities", null, true),
    COMMUNITY("community", null, true),
    COMMUNITY_SETTINGS("community_settings", null, true),
    MESSAGES("messages", FloraTab.MESSAGES, true, isTabRoot = true),
    MESSAGES_THREAD("messages_thread", FloraTab.MESSAGES, true),
    MUSIC("music", FloraTab.MUSIC, true, isTabRoot = true),
    MUSIC_GENRE("music_genre", FloraTab.MUSIC, true),
    MUSIC_SUBGENRE("music_subgenre", FloraTab.MUSIC, true),
    MUSIC_ARTIST("music_artist", FloraTab.MUSIC, true),
    MUSIC_PLAYLIST("music_playlist", FloraTab.MUSIC, true),
    NOTIFICATIONS("notifications", FloraTab.NOTIFICATIONS, true, isTabRoot = true),
    PEOPLE("people", null, true),
    PROFILE("profile", FloraTab.PROFILE, true, isTabRoot = true),
    PROFILE_USERNAME("profile_username", FloraTab.PROFILE, true),
    CONTRIBUTE("contribute", null, true),
    SETTINGS("settings", null, true),
    SETTINGS_ACCOUNT("settings_account", null, true),
    SETTINGS_CUSTOMIZATION("settings_customization", null, true),
    SETTINGS_FEED("settings_feed", null, true),
    SETTINGS_NOTIFICATIONS("settings_notifications", null, true),
    SETTINGS_PRIVACY("settings_privacy", null, true),
    SETTINGS_SECURITY("settings_security", null, true),
    SETTINGS_UPDATES("settings_updates", null, true),
    NOT_FOUND("not_found", null, false),
    UPGRADE_REQUIRED("upgrade_required", null, false);

    /** Back-stack group of the surface (one stack per tab, drawer section or root). */
    val stackKey: String get() = stackKeyFor(this)

    /** Auth-flow surfaces remain reachable while the session is signed out. */
    val isAuthFlow: Boolean get() = this in AUTH_SURFACES

    companion object {
        val ALL: List<FloraSurface> = entries

        val AUTH_SURFACES: Set<FloraSurface> = setOf(LOGIN, REGISTER, COMPLETE_PROFILE)

        val SETTINGS_SURFACES: Set<FloraSurface> = setOf(
            SETTINGS,
            SETTINGS_ACCOUNT,
            SETTINGS_CUSTOMIZATION,
            SETTINGS_FEED,
            SETTINGS_NOTIFICATIONS,
            SETTINGS_PRIVACY,
            SETTINGS_SECURITY,
            SETTINGS_UPDATES,
        )

        fun fromId(id: String?): FloraSurface? = entries.firstOrNull { it.id == id }

        /** Stack grouping of a surface; mirrors the nested RN stacks (§3.4). */
        fun stackKeyFor(surface: FloraSurface): String = when (surface) {
            FEED, FEED_COMPOSE -> "feed"
            MESSAGES, MESSAGES_THREAD -> "messages"
            MUSIC, MUSIC_GENRE, MUSIC_SUBGENRE, MUSIC_ARTIST, MUSIC_PLAYLIST -> "music"
            NOTIFICATIONS -> "notifications"
            PROFILE, PROFILE_USERNAME -> "profile"
            LOGIN, REGISTER, COMPLETE_PROFILE -> "auth"
            COMMUNITIES, COMMUNITY, COMMUNITY_SETTINGS -> "communities"
            PEOPLE -> "people"
            CONTRIBUTE -> "contribute"
            SETTINGS,
            SETTINGS_ACCOUNT,
            SETTINGS_CUSTOMIZATION,
            SETTINGS_FEED,
            SETTINGS_NOTIFICATIONS,
            SETTINGS_PRIVACY,
            SETTINGS_SECURITY,
            SETTINGS_UPDATES,
            -> "settings"

            NOT_FOUND, UPGRADE_REQUIRED -> "root"
        }
    }
}

/** Surface that opens when a bottom tab is selected. */
val FloraTab.rootSurface: FloraSurface
    get() = when (this) {
        FloraTab.FEED -> FloraSurface.FEED
        FloraTab.MUSIC -> FloraSurface.MUSIC
        FloraTab.MESSAGES -> FloraSurface.MESSAGES
        FloraTab.NOTIFICATIONS -> FloraSurface.NOTIFICATIONS
        FloraTab.PROFILE -> FloraSurface.PROFILE
    }

/** Stack key of a bottom tab (`feed`, `music`, `messages`, `notifications`, `profile`). */
val FloraTab.stackKey: String
    get() = when (this) {
        FloraTab.FEED -> "feed"
        FloraTab.MUSIC -> "music"
        FloraTab.MESSAGES -> "messages"
        FloraTab.NOTIFICATIONS -> "notifications"
        FloraTab.PROFILE -> "profile"
    }
