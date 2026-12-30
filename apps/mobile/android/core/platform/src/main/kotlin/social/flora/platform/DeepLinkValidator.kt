package social.flora.platform

import java.net.URI
import java.util.Locale

/**
 * Validated inbound deep-link target, mirroring
 * `apps/mobile/lib/deep_link_validation.ts`.
 */
sealed interface DeepLinkTarget {
    data object Messages : DeepLinkTarget
    data class MessagesThread(val conversationUuid: String) : DeepLinkTarget
    data object Notifications : DeepLinkTarget
}

/**
 * Pure allowlist validator for Flora deep links and outbound store/download
 * URLs. It has no Android dependencies so the shell, the FCM service and JVM
 * tests share one policy.
 *
 * Custom-scheme validation is a direct port of
 * `apps/mobile/lib/deep_link_validation.ts`: lowercase `flora` / `flora-dev`
 * scheme only, no userinfo/port, no query/fragment/percent-encoding/backslash,
 * no empty or dot segments, bounded length, and a closed route allowlist.
 */
object DeepLinkValidator {
    const val MAX_LINK_LENGTH = 512
    const val PRODUCTION_ANDROID_PACKAGE = "social.flora.mobile"
    const val DEVELOPMENT_ANDROID_PACKAGE = "social.flora.mobile.dev"
    const val FLORA_SOCIAL_HOST = "flora.social"
    const val FLORA_APK_HOST = "social.flora-s.net"
    const val FLORA_GOV_HOST = "gov.flora-s.net"

    val FLORA_DEEP_LINK_SCHEMES: List<String> = listOf("flora", "flora-dev")
    val PRODUCTION_DEEP_LINK_SCHEMES: List<String> = listOf("flora")

    private val UUID_PATTERN = Regex(
        "^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$",
        RegexOption.IGNORE_CASE,
    )
    private val APK_FILE_PATTERN = Regex("^/apk/flora-v[0-9A-Za-z._-]{1,40}\\.apk$")
    private val APP_APPLE_PATH_PATTERN = Regex("^/app/[0-9A-Za-z._/-]{1,120}$")

    fun normalizeUuid(value: String?): String? {
        if (value == null || !UUID_PATTERN.matches(value)) return null
        return value.lowercase(Locale.ROOT)
    }

    /**
     * Validates one inbound deep link against the RN allowlist:
     * `flora://messages`, `flora://messages/<uuid>`, `flora://notifications`
     * (also accepted under `flora-dev://` in debug builds and with an empty authority).
     */
    fun validate(raw: String?, allowDevScheme: Boolean = true): DeepLinkTarget? {
        if (raw == null) return null
        if (raw.isEmpty() || raw.length > MAX_LINK_LENGTH) return null

        val schemes = if (allowDevScheme) FLORA_DEEP_LINK_SCHEMES else PRODUCTION_DEEP_LINK_SCHEMES
        var remainder: String? = null
        for (scheme in schemes) {
            val prefix = "$scheme://"
            if (raw.startsWith(prefix)) {
                remainder = raw.substring(prefix.length)
                break
            }
        }
        if (remainder == null) return null

        if (remainder.any { it == '?' || it == '#' || it == '%' || it == '\\' }) return null

        val authorityEnd = remainder.indexOfFirst { it == '/' || it == '?' || it == '#' }
        val authority = if (authorityEnd == -1) remainder else remainder.substring(0, authorityEnd)
        if (authority.contains('@') || authority.contains(':')) return null

        val pathname = if (remainder.startsWith("/")) remainder else "/$remainder"
        val segments = pathname.substring(1).split("/")
        if (segments.any { it.isEmpty() || it == "." || it == ".." }) return null

        if (segments.size == 1 && segments[0] == "messages") return DeepLinkTarget.Messages
        if (segments.size == 1 && segments[0] == "notifications") return DeepLinkTarget.Notifications
        if (segments.size == 2 && segments[0] == "messages") {
            val uuid = normalizeUuid(segments[1]) ?: return null
            return DeepLinkTarget.MessagesThread(uuid)
        }
        return null
    }

    /**
     * Allowlist for non-navigating external destinations the client may open
     * in the system browser / store: Play Store listing of Flora, App Store
     * page, public site and Flora's APK channel/download page.
     */
    fun isAllowedExternalUrl(raw: String?): Boolean {
        if (raw == null) return false
        if (raw.isEmpty() || raw.length > MAX_LINK_LENGTH) return false
        if (raw.any { it.code < 0x20 || it.code == 0x7F || it.isWhitespace() }) return false
        val uri = runCatching { URI(raw) }.getOrNull() ?: return false
        if (uri.scheme != "https") return false
        if (uri.rawUserInfo != null) return false
        if (uri.port != -1 && uri.port != 443) return false
        if (uri.rawFragment != null) return false
        val host = uri.host?.lowercase(Locale.ROOT) ?: return false
        val path = uri.rawPath.orEmpty()
        val query = uri.rawQuery
        return when (host) {
            FLORA_SOCIAL_HOST -> (path.isEmpty() || path == "/") && query == null
            "play.google.com" ->
                path == "/store/apps/details" &&
                    query in setOf(
                        "id=$PRODUCTION_ANDROID_PACKAGE",
                        "id=$DEVELOPMENT_ANDROID_PACKAGE",
                    )
            "apps.apple.com" -> query == null && APP_APPLE_PATH_PATTERN.matches(path)
            FLORA_APK_HOST -> query == null && (
                path == "/download" ||
                    path == "/apk/releases.json" ||
                    path == "/apk/flora.social-android-update.json" ||
                    APK_FILE_PATTERN.matches(path)
                )
            FLORA_GOV_HOST -> (path.isEmpty() || path == "/") && query == null
            else -> false
        }
    }
}
