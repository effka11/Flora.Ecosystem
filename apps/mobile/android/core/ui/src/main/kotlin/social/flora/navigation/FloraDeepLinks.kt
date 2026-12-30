package social.flora.navigation

/**
 * Parser of every inbound Flora link into a [FloraRoute].
 *
 * Accepted inputs:
 * - custom scheme `flora://...` and `flora-dev://...` for all screen paths
 *   (`flora://messages/<uuid>`, `flora:///feed`, `flora://settings?section=...`);
 * - app links `https://flora.social/profile/<username>` and
 *   `https://flora.social/post/<postUuid>`.
 *
 * Validation follows `apps/mobile/lib/deep_link_validation.ts`: lowercase
 * scheme, no userinfo/port, no query/fragment/percent-encoding/backslash, no
 * dot or empty segments, bounded length, and strict per-parameter checks
 * (`conversationUuid` / `artistUuid` UUID, `username` `[a-z0-9_]{3,50}`,
 * community `slug` `[a-z0-9_-]{1,100}`, music taxonomy ids token-safe).
 * Anything unknown or invalid maps to `not_found`.
 */
object FloraDeepLinks {
    const val SCHEME = "flora"
    const val DEV_SCHEME = "flora-dev"
    const val WEB_SCHEME = "https"
    const val WEB_HOST = "flora.social"
    const val MAX_LINK_LENGTH = 512

    const val PARAM_CONVERSATION_UUID = "conversationUuid"
    const val PARAM_USERNAME = "username"
    const val PARAM_SLUG = "slug"
    const val PARAM_GENRE_ID = "genreId"
    const val PARAM_SUBGENRE_ID = "subgenreId"
    const val PARAM_ARTIST_UUID = "artistUuid"
    const val PARAM_PLAYLIST_ID = "playlistId"
    const val PARAM_POST_UUID = "postUuid"

    val SCHEMES: List<String> = listOf(SCHEME, DEV_SCHEME)

    private val UUID_PATTERN = Regex(
        "^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$",
    )
    private val USERNAME_PATTERN = Regex("^[a-z0-9_]{3,50}$")
    private val SLUG_PATTERN = Regex("^[a-zA-Z0-9_-]{1,100}$")
    private val TAXONOMY_ID_PATTERN = Regex("^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$")
    private val SECTION_PATTERN = Regex("^[a-z][a-z0-9_-]{0,31}$")

    private val SETTINGS_SECTION_SURFACES: Map<String, FloraSurface> = mapOf(
        "account" to FloraSurface.SETTINGS_ACCOUNT,
        "customization" to FloraSurface.SETTINGS_CUSTOMIZATION,
        "feed" to FloraSurface.SETTINGS_FEED,
        "notifications" to FloraSurface.SETTINGS_NOTIFICATIONS,
        "privacy" to FloraSurface.SETTINGS_PRIVACY,
        "security" to FloraSurface.SETTINGS_SECURITY,
        "updates" to FloraSurface.SETTINGS_UPDATES,
    )

    /**
     * Parses [raw] into a route. Invalid, malformed or unknown links return
     * `FloraRoute(NOT_FOUND)`; this method never throws. `flora-dev://` is a
     * debug-build scheme: `allowDevScheme = false` rejects it as foreign.
     */
    fun parse(raw: String?, allowDevScheme: Boolean = true): FloraRoute {
        if (raw == null) return FloraRoute.NOT_FOUND
        if (raw.isEmpty() || raw.length > MAX_LINK_LENGTH) return FloraRoute.NOT_FOUND
        if (raw.any { it.code < 0x20 || it.code == 0x7F || it.isWhitespace() }) {
            return FloraRoute.NOT_FOUND
        }
        if (raw.any { it == '%' || it == '\\' || it == '#' }) {
            return FloraRoute.NOT_FOUND
        }
        val schemeEnd = raw.indexOf("://")
        if (schemeEnd <= 0) return FloraRoute.NOT_FOUND
        val scheme = raw.substring(0, schemeEnd)
        val rest = raw.substring(schemeEnd + 3)
        return when (scheme) {
            SCHEME -> parseCustomScheme(rest)
            DEV_SCHEME -> if (allowDevScheme) parseCustomScheme(rest) else FloraRoute.NOT_FOUND
            WEB_SCHEME -> parseWebLink(rest)
            else -> FloraRoute.NOT_FOUND
        }
    }

    private fun parseCustomScheme(rest: String): FloraRoute {
        val queryStart = rest.indexOf('?')
        val body = if (queryStart >= 0) rest.substring(0, queryStart) else rest
        val query = if (queryStart >= 0) rest.substring(queryStart + 1) else null
        val authorityEnd = body.indexOf('/')
        val authority = if (authorityEnd >= 0) body.substring(0, authorityEnd) else body
        if (authority.any { it == '@' || it == ':' }) return FloraRoute.NOT_FOUND
        val pathname = if (body.startsWith("/")) body else "/$body"
        val segments = splitSegments(pathname) ?: return FloraRoute.NOT_FOUND
        if (segments == listOf("settings")) {
            return parseSettingsHub(query)
        }
        if (query != null) return FloraRoute.NOT_FOUND
        return routeForSegments(segments)
    }

    private fun parseWebLink(rest: String): FloraRoute {
        if (rest.contains('?')) return FloraRoute.NOT_FOUND
        val authorityEnd = rest.indexOf('/')
        val authority = if (authorityEnd >= 0) rest.substring(0, authorityEnd) else rest
        if (authority != WEB_HOST) return FloraRoute.NOT_FOUND
        if (authorityEnd < 0) return FloraRoute.NOT_FOUND
        val segments = splitSegments(rest.substring(authorityEnd)) ?: return FloraRoute.NOT_FOUND
        return when {
            segments == listOf("profile") -> FloraRoute(FloraSurface.PROFILE)
            segments.size == 2 && segments[0] == "profile" -> {
                val username = normalizeUsername(segments[1])
                    ?: return FloraRoute.NOT_FOUND
                FloraRoute(
                    FloraSurface.PROFILE_USERNAME,
                    mapOf(PARAM_USERNAME to username),
                )
            }
            segments.size == 2 && segments[0] == "post" -> {
                val postUuid = normalizeUuid(segments[1])
                    ?: return FloraRoute.NOT_FOUND
                FloraRoute(FloraSurface.FEED, mapOf(PARAM_POST_UUID to postUuid))
            }
            else -> FloraRoute.NOT_FOUND
        }
    }

    private fun routeForSegments(segments: List<String>): FloraRoute = when {
        segments == listOf("login") -> FloraRoute(FloraSurface.LOGIN)
        segments == listOf("register") -> FloraRoute(FloraSurface.REGISTER)
        segments == listOf("complete-profile") -> FloraRoute(FloraSurface.COMPLETE_PROFILE)
        segments == listOf("feed") -> FloraRoute(FloraSurface.FEED)
        segments == listOf("feed", "compose") || segments == listOf("compose") ->
            FloraRoute(FloraSurface.FEED_COMPOSE)
        segments == listOf("communities") -> FloraRoute(FloraSurface.COMMUNITIES)
        segments.size == 2 && segments[0] == "communities" -> {
            val slug = normalizeSlug(segments[1]) ?: return FloraRoute.NOT_FOUND
            FloraRoute(FloraSurface.COMMUNITY, mapOf(PARAM_SLUG to slug))
        }
        segments.size == 2 && segments[0] == "community-settings" -> {
            val slug = normalizeSlug(segments[1]) ?: return FloraRoute.NOT_FOUND
            FloraRoute(FloraSurface.COMMUNITY_SETTINGS, mapOf(PARAM_SLUG to slug))
        }
        segments == listOf("messages") -> FloraRoute(FloraSurface.MESSAGES)
        segments.size == 2 && segments[0] == "messages" -> {
            val uuid = normalizeUuid(segments[1]) ?: return FloraRoute.NOT_FOUND
            FloraRoute(FloraSurface.MESSAGES_THREAD, mapOf(PARAM_CONVERSATION_UUID to uuid))
        }
        segments == listOf("music") -> FloraRoute(FloraSurface.MUSIC)
        segments.size == 3 && segments[0] == "music" && segments[1] == "genre" -> {
            val genreId = validateTaxonomyId(segments[2]) ?: return FloraRoute.NOT_FOUND
            FloraRoute(FloraSurface.MUSIC_GENRE, mapOf(PARAM_GENRE_ID to genreId))
        }
        segments.size == 4 && segments[0] == "music" && segments[1] == "genre" -> {
            val genreId = validateTaxonomyId(segments[2]) ?: return FloraRoute.NOT_FOUND
            val subgenreId = validateTaxonomyId(segments[3]) ?: return FloraRoute.NOT_FOUND
            FloraRoute(
                FloraSurface.MUSIC_SUBGENRE,
                mapOf(PARAM_GENRE_ID to genreId, PARAM_SUBGENRE_ID to subgenreId),
            )
        }
        segments.size == 3 && segments[0] == "music" && segments[1] == "artist" -> {
            val artistUuid = normalizeUuid(segments[2]) ?: return FloraRoute.NOT_FOUND
            FloraRoute(FloraSurface.MUSIC_ARTIST, mapOf(PARAM_ARTIST_UUID to artistUuid))
        }
        segments.size == 3 && segments[0] == "music" && segments[1] == "playlist" -> {
            val playlistId = validateTaxonomyId(segments[2]) ?: return FloraRoute.NOT_FOUND
            FloraRoute(FloraSurface.MUSIC_PLAYLIST, mapOf(PARAM_PLAYLIST_ID to playlistId))
        }
        segments == listOf("notifications") -> FloraRoute(FloraSurface.NOTIFICATIONS)
        segments == listOf("people") -> FloraRoute(FloraSurface.PEOPLE)
        segments == listOf("profile") -> FloraRoute(FloraSurface.PROFILE)
        segments.size == 2 && segments[0] == "profile" -> {
            val username = normalizeUsername(segments[1]) ?: return FloraRoute.NOT_FOUND
            FloraRoute(FloraSurface.PROFILE_USERNAME, mapOf(PARAM_USERNAME to username))
        }
        segments == listOf("contribute") -> FloraRoute(FloraSurface.CONTRIBUTE)
        segments == listOf("settings") -> FloraRoute(FloraSurface.SETTINGS)
        segments == listOf("settings", "account") ->
            FloraRoute(FloraSurface.SETTINGS_ACCOUNT)
        segments == listOf("settings", "customization") ->
            FloraRoute(FloraSurface.SETTINGS_CUSTOMIZATION)
        segments == listOf("settings", "feed") -> FloraRoute(FloraSurface.SETTINGS_FEED)
        segments == listOf("settings", "notifications") ->
            FloraRoute(FloraSurface.SETTINGS_NOTIFICATIONS)
        segments == listOf("settings", "privacy") -> FloraRoute(FloraSurface.SETTINGS_PRIVACY)
        segments == listOf("settings", "security") -> FloraRoute(FloraSurface.SETTINGS_SECURITY)
        segments == listOf("settings", "updates") -> FloraRoute(FloraSurface.SETTINGS_UPDATES)
        segments == listOf("upgrade-required") -> FloraRoute(FloraSurface.UPGRADE_REQUIRED)
        else -> FloraRoute.NOT_FOUND
    }

    /**
     * `/settings?section=<id>` maps onto the split settings surface (D3).
     * No section keeps the settings hub; unknown sections or extra parameters
     * are rejected.
     */
    private fun parseSettingsHub(query: String?): FloraRoute {
        if (query.isNullOrEmpty()) return FloraRoute(FloraSurface.SETTINGS)
        val section = parseSectionQuery(query) ?: return FloraRoute.NOT_FOUND
        val surface = SETTINGS_SECTION_SURFACES[section] ?: return FloraRoute.NOT_FOUND
        return FloraRoute(surface)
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

    /** Splits a pathname into segments; rejects trailing slashes, dot segments and empties. */
    private fun splitSegments(pathname: String): List<String>? {
        if (!pathname.startsWith("/")) return null
        if (pathname == "/") return null
        val segments = pathname.substring(1).split('/')
        if (segments.any { it.isEmpty() || it == "." || it == ".." }) return null
        return segments
    }

    private fun normalizeUuid(raw: String): String? {
        if (!UUID_PATTERN.matches(raw)) return null
        return raw.lowercase()
    }

    private fun normalizeUsername(raw: String): String? {
        val candidate = raw.removePrefix("@").lowercase()
        if (candidate.contains('@')) return null
        if (!USERNAME_PATTERN.matches(candidate)) return null
        return candidate
    }

    private fun normalizeSlug(raw: String): String? {
        if (!SLUG_PATTERN.matches(raw)) return null
        return raw.lowercase()
    }

    private fun validateTaxonomyId(raw: String): String? =
        if (TAXONOMY_ID_PATTERN.matches(raw)) raw else null
}
