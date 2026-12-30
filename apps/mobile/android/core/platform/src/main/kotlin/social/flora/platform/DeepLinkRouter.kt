package social.flora.platform

import java.util.Locale

/** Route resolved from a validated deep link: target surface id plus safe params. */
data class DeepLinkRoute(
    val surfaceId: String,
    val params: Map<String, String> = emptyMap(),
) {
    fun param(name: String): String? = params[name]
}

/**
 * Pure deep-link router for the native shell.
 *
 * Maps validated `flora://` / `flora-dev://` paths and `https://flora.social`
 * app links to shell surface ids and ports the social route builders from
 * `apps/mobile/lib/social_routes.ts` (profile, community, community settings,
 * compose). Unknown, malformed or foreign links return `null`; callers must
 * treat that as a rejected link and never navigate to an arbitrary destination.
 */
object DeepLinkRouter {
    const val SCHEME = "flora"
    const val DEV_SCHEME = "flora-dev"
    const val WEB_SCHEME = "https"
    const val WEB_HOST = DeepLinkValidator.FLORA_SOCIAL_HOST
    const val MAX_LINK_LENGTH = DeepLinkValidator.MAX_LINK_LENGTH

    const val SURFACE_LOGIN = "login"
    const val SURFACE_REGISTER = "register"
    const val SURFACE_COMPLETE_PROFILE = "complete_profile"
    const val SURFACE_FEED = "feed"
    const val SURFACE_FEED_COMPOSE = "feed_compose"
    const val SURFACE_COMMUNITIES = "communities"
    const val SURFACE_COMMUNITY = "community"
    const val SURFACE_COMMUNITY_SETTINGS = "community_settings"
    const val SURFACE_MESSAGES = "messages"
    const val SURFACE_MESSAGES_THREAD = "messages_thread"
    const val SURFACE_MUSIC = "music"
    const val SURFACE_MUSIC_GENRE = "music_genre"
    const val SURFACE_MUSIC_SUBGENRE = "music_subgenre"
    const val SURFACE_MUSIC_ARTIST = "music_artist"
    const val SURFACE_MUSIC_PLAYLIST = "music_playlist"
    const val SURFACE_NOTIFICATIONS = "notifications"
    const val SURFACE_PEOPLE = "people"
    const val SURFACE_PROFILE = "profile"
    const val SURFACE_PROFILE_USERNAME = "profile_username"
    const val SURFACE_CONTRIBUTE = "contribute"
    const val SURFACE_SETTINGS = "settings"
    const val SURFACE_SETTINGS_ACCOUNT = "settings_account"
    const val SURFACE_SETTINGS_CUSTOMIZATION = "settings_customization"
    const val SURFACE_SETTINGS_FEED = "settings_feed"
    const val SURFACE_SETTINGS_NOTIFICATIONS = "settings_notifications"
    const val SURFACE_SETTINGS_PRIVACY = "settings_privacy"
    const val SURFACE_SETTINGS_SECURITY = "settings_security"
    const val SURFACE_SETTINGS_UPDATES = "settings_updates"
    const val SURFACE_UPGRADE_REQUIRED = "upgrade_required"

    const val PARAM_CONVERSATION_UUID = "conversationUuid"
    const val PARAM_USERNAME = "username"
    const val PARAM_SLUG = "slug"
    const val PARAM_GENRE_ID = "genreId"
    const val PARAM_SUBGENRE_ID = "subgenreId"
    const val PARAM_ARTIST_UUID = "artistUuid"
    const val PARAM_PLAYLIST_ID = "playlistId"
    const val PARAM_POST_UUID = "postUuid"
    const val PARAM_COMMUNITY_UUID = "communityUuid"

    private val UUID_PATTERN = Regex(
        "^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$",
        RegexOption.IGNORE_CASE,
    )
    private val USERNAME_PATTERN = Regex("^[a-z0-9_]{3,50}$")
    private val SLUG_PATTERN = Regex("^[a-zA-Z0-9_-]{1,100}$")
    private val TAXONOMY_ID_PATTERN = Regex("^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$")
    private val SECTION_PATTERN = Regex("^[a-z][a-z0-9_-]{0,31}$")

    private val SETTINGS_SECTION_SURFACES: Map<String, String> = mapOf(
        "account" to SURFACE_SETTINGS_ACCOUNT,
        "customization" to SURFACE_SETTINGS_CUSTOMIZATION,
        "feed" to SURFACE_SETTINGS_FEED,
        "notifications" to SURFACE_SETTINGS_NOTIFICATIONS,
        "privacy" to SURFACE_SETTINGS_PRIVACY,
        "security" to SURFACE_SETTINGS_SECURITY,
        "updates" to SURFACE_SETTINGS_UPDATES,
    )

    /**
     * Resolves a raw inbound link. Returns `null` for anything outside the
     * allowlist, malformed input or foreign hosts; this method never throws.
     *
     * `flora-dev://` is a debug-build scheme: `allowDevScheme = false` (release)
     * treats it as a foreign scheme so an external app cannot drive screens in
     * production.
     */
    fun resolve(raw: String?, allowDevScheme: Boolean = true): DeepLinkRoute? {
        if (raw == null) return null
        if (raw.isEmpty() || raw.length > MAX_LINK_LENGTH) return null
        if (raw.any { it.code < 0x20 || it.code == 0x7F || it.isWhitespace() }) return null
        if (raw.any { it == '%' || it == '\\' || it == '#' }) return null
        val schemeEnd = raw.indexOf("://")
        if (schemeEnd <= 0) return null
        val scheme = raw.substring(0, schemeEnd)
        val rest = raw.substring(schemeEnd + 3)
        return when (scheme) {
            SCHEME -> parseCustomScheme(rest)
            DEV_SCHEME -> if (allowDevScheme) parseCustomScheme(rest) else null
            WEB_SCHEME -> parseWebLink(rest)
            else -> null
        }
    }

    /**
     * Social route builders (`social_routes.ts`). They normalize user input
     * exactly like the RN helpers so call sites render the same destinations.
     */
    fun profileRoute(username: String, meUsername: String? = null): DeepLinkRoute {
        val slug = normalizeRouteUsername(username).ifEmpty { "user" }
        if (!meUsername.isNullOrEmpty() && usernamesEqual(slug, meUsername)) {
            return DeepLinkRoute(SURFACE_PROFILE)
        }
        return DeepLinkRoute(SURFACE_PROFILE_USERNAME, mapOf(PARAM_USERNAME to slug))
    }

    fun isOwnUsername(username: String, meUsername: String?): Boolean =
        !meUsername.isNullOrEmpty() && username.isNotEmpty() && usernamesEqual(username, meUsername)

    fun communityRoute(slug: String): DeepLinkRoute =
        DeepLinkRoute(SURFACE_COMMUNITY, mapOf(PARAM_SLUG to normalizeRouteSlug(slug)))

    fun communitySettingsRoute(slug: String): DeepLinkRoute =
        DeepLinkRoute(SURFACE_COMMUNITY_SETTINGS, mapOf(PARAM_SLUG to normalizeRouteSlug(slug)))

    fun composeRoute(communityUuid: String? = null): DeepLinkRoute {
        val id = communityUuid?.trim().orEmpty()
        if (id.isEmpty()) return DeepLinkRoute(SURFACE_FEED_COMPOSE)
        return DeepLinkRoute(SURFACE_FEED_COMPOSE, mapOf(PARAM_COMMUNITY_UUID to id))
    }

    fun messagesRoute(): DeepLinkRoute = DeepLinkRoute(SURFACE_MESSAGES)

    fun messagesThreadRoute(conversationUuid: String): DeepLinkRoute? =
        normalizeUuid(conversationUuid)?.let {
            DeepLinkRoute(SURFACE_MESSAGES_THREAD, mapOf(PARAM_CONVERSATION_UUID to it))
        }

    fun notificationsRoute(): DeepLinkRoute = DeepLinkRoute(SURFACE_NOTIFICATIONS)

    private fun parseCustomScheme(rest: String): DeepLinkRoute? {
        val queryStart = rest.indexOf('?')
        val body = if (queryStart >= 0) rest.substring(0, queryStart) else rest
        val query = if (queryStart >= 0) rest.substring(queryStart + 1) else null
        val authorityEnd = body.indexOf('/')
        val authority = if (authorityEnd >= 0) body.substring(0, authorityEnd) else body
        if (authority.any { it == '@' || it == ':' }) return null
        val pathname = if (body.startsWith("/")) body else "/$body"
        val segments = splitSegments(pathname) ?: return null
        if (segments == listOf("settings")) return parseSettingsHub(query)
        if (query != null) return null
        return routeForSegments(segments)
    }

    private fun parseWebLink(rest: String): DeepLinkRoute? {
        if (rest.contains('?')) return null
        val authorityEnd = rest.indexOf('/')
        val authority = if (authorityEnd >= 0) rest.substring(0, authorityEnd) else rest
        if (authority != WEB_HOST) return null
        if (authorityEnd < 0) return null
        val segments = splitSegments(rest.substring(authorityEnd)) ?: return null
        return when {
            segments == listOf("profile") -> DeepLinkRoute(SURFACE_PROFILE)
            segments.size == 2 && segments[0] == "profile" -> {
                val username = normalizeUsername(segments[1]) ?: return null
                DeepLinkRoute(SURFACE_PROFILE_USERNAME, mapOf(PARAM_USERNAME to username))
            }
            segments.size == 2 && segments[0] == "post" -> {
                val postUuid = normalizeUuid(segments[1]) ?: return null
                DeepLinkRoute(SURFACE_FEED, mapOf(PARAM_POST_UUID to postUuid))
            }
            else -> null
        }
    }

    private fun routeForSegments(segments: List<String>): DeepLinkRoute? = when {
        segments == listOf("login") -> DeepLinkRoute(SURFACE_LOGIN)
        segments == listOf("register") -> DeepLinkRoute(SURFACE_REGISTER)
        segments == listOf("complete-profile") -> DeepLinkRoute(SURFACE_COMPLETE_PROFILE)
        segments == listOf("feed") -> DeepLinkRoute(SURFACE_FEED)
        segments == listOf("feed", "compose") || segments == listOf("compose") ->
            DeepLinkRoute(SURFACE_FEED_COMPOSE)
        segments == listOf("communities") -> DeepLinkRoute(SURFACE_COMMUNITIES)
        segments.size == 2 && segments[0] == "communities" -> {
            val slug = normalizeSlug(segments[1]) ?: return null
            DeepLinkRoute(SURFACE_COMMUNITY, mapOf(PARAM_SLUG to slug))
        }
        segments.size == 2 && segments[0] == "community-settings" -> {
            val slug = normalizeSlug(segments[1]) ?: return null
            DeepLinkRoute(SURFACE_COMMUNITY_SETTINGS, mapOf(PARAM_SLUG to slug))
        }
        segments == listOf("messages") -> DeepLinkRoute(SURFACE_MESSAGES)
        segments.size == 2 && segments[0] == "messages" -> {
            val uuid = normalizeUuid(segments[1]) ?: return null
            DeepLinkRoute(SURFACE_MESSAGES_THREAD, mapOf(PARAM_CONVERSATION_UUID to uuid))
        }
        segments == listOf("music") -> DeepLinkRoute(SURFACE_MUSIC)
        segments.size == 3 && segments[0] == "music" && segments[1] == "genre" -> {
            val genreId = validateTaxonomyId(segments[2]) ?: return null
            DeepLinkRoute(SURFACE_MUSIC_GENRE, mapOf(PARAM_GENRE_ID to genreId))
        }
        segments.size == 4 && segments[0] == "music" && segments[1] == "genre" -> {
            val genreId = validateTaxonomyId(segments[2]) ?: return null
            val subgenreId = validateTaxonomyId(segments[3]) ?: return null
            DeepLinkRoute(
                SURFACE_MUSIC_SUBGENRE,
                mapOf(PARAM_GENRE_ID to genreId, PARAM_SUBGENRE_ID to subgenreId),
            )
        }
        segments.size == 3 && segments[0] == "music" && segments[1] == "artist" -> {
            val artistUuid = normalizeUuid(segments[2]) ?: return null
            DeepLinkRoute(SURFACE_MUSIC_ARTIST, mapOf(PARAM_ARTIST_UUID to artistUuid))
        }
        segments.size == 3 && segments[0] == "music" && segments[1] == "playlist" -> {
            val playlistId = validateTaxonomyId(segments[2]) ?: return null
            DeepLinkRoute(SURFACE_MUSIC_PLAYLIST, mapOf(PARAM_PLAYLIST_ID to playlistId))
        }
        segments == listOf("notifications") -> DeepLinkRoute(SURFACE_NOTIFICATIONS)
        segments == listOf("people") -> DeepLinkRoute(SURFACE_PEOPLE)
        segments == listOf("profile") -> DeepLinkRoute(SURFACE_PROFILE)
        segments.size == 2 && segments[0] == "profile" -> {
            val username = normalizeUsername(segments[1]) ?: return null
            DeepLinkRoute(SURFACE_PROFILE_USERNAME, mapOf(PARAM_USERNAME to username))
        }
        segments == listOf("contribute") -> DeepLinkRoute(SURFACE_CONTRIBUTE)
        segments == listOf("settings") -> DeepLinkRoute(SURFACE_SETTINGS)
        segments == listOf("settings", "account") -> DeepLinkRoute(SURFACE_SETTINGS_ACCOUNT)
        segments == listOf("settings", "customization") ->
            DeepLinkRoute(SURFACE_SETTINGS_CUSTOMIZATION)
        segments == listOf("settings", "feed") -> DeepLinkRoute(SURFACE_SETTINGS_FEED)
        segments == listOf("settings", "notifications") ->
            DeepLinkRoute(SURFACE_SETTINGS_NOTIFICATIONS)
        segments == listOf("settings", "privacy") -> DeepLinkRoute(SURFACE_SETTINGS_PRIVACY)
        segments == listOf("settings", "security") -> DeepLinkRoute(SURFACE_SETTINGS_SECURITY)
        segments == listOf("settings", "updates") -> DeepLinkRoute(SURFACE_SETTINGS_UPDATES)
        segments == listOf("upgrade-required") -> DeepLinkRoute(SURFACE_UPGRADE_REQUIRED)
        else -> null
    }

    private fun parseSettingsHub(query: String?): DeepLinkRoute? {
        if (query.isNullOrEmpty()) return DeepLinkRoute(SURFACE_SETTINGS)
        val section = parseSectionQuery(query) ?: return null
        val surface = SETTINGS_SECTION_SURFACES[section] ?: return null
        return DeepLinkRoute(surface)
    }

    private fun parseSectionQuery(query: String): String? {
        if (query.contains('&')) return null
        val separator = query.indexOf('=')
        if (separator <= 0) return null
        val key = query.substring(0, separator)
        val value = query.substring(separator + 1)
        if (key != "section") return null
        if (!SECTION_PATTERN.matches(value)) return null
        return value
    }

    private fun splitSegments(pathname: String): List<String>? {
        if (!pathname.startsWith("/")) return null
        if (pathname == "/") return null
        val segments = pathname.substring(1).split('/')
        if (segments.any { it.isEmpty() || it == "." || it == ".." }) return null
        return segments
    }

    private fun normalizeUuid(raw: String): String? {
        if (!UUID_PATTERN.matches(raw)) return null
        return raw.lowercase(Locale.ROOT)
    }

    private fun normalizeUsername(raw: String): String? {
        val candidate = raw.removePrefix("@").lowercase(Locale.ROOT)
        if (candidate.contains('@')) return null
        if (!USERNAME_PATTERN.matches(candidate)) return null
        return candidate
    }

    private fun normalizeSlug(raw: String): String? {
        if (!SLUG_PATTERN.matches(raw)) return null
        return raw.lowercase(Locale.ROOT)
    }

    private fun validateTaxonomyId(raw: String): String? =
        if (TAXONOMY_ID_PATTERN.matches(raw)) raw else null

    /** RN `normalizeUsername` used by `social_routes.ts`: trim + strip leading `@`. */
    private fun normalizeRouteUsername(raw: String): String = raw.trim().trimStart('@')

    private fun usernamesEqual(a: String, b: String): Boolean =
        normalizeRouteUsername(a).lowercase(Locale.ROOT) ==
            normalizeRouteUsername(b).lowercase(Locale.ROOT)

    /** RN `normalizeCommunitySlug` fallback used by `social_routes.ts`. */
    private fun normalizeRouteSlug(raw: String): String {
        val normalized = raw.trim().lowercase(Locale.ROOT)
            .filter { it == '-' || it == '_' || it in 'a'..'z' || it in '0'..'9' }
            .take(100)
        return normalized.ifEmpty { raw.trim() }
    }
}
