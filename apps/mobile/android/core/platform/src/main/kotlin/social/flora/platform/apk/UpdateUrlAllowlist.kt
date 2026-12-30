package social.flora.platform.apk

import java.net.URI
import java.util.Locale

/**
 * Flora APK channel allowlist (port of the Expo module `UpdateUrlAllowlist`
 * and RN `manifest_security.ts`). Only immutable channel assets on the Flora
 * host pass: the latest manifest, the release catalog and versioned APK files.
 */
object UpdateUrlAllowlist {
    const val HOST = "social.flora-s.net"
    const val LATEST_JSON = "/apk/flora.social-android-update.json"
    const val RELEASES_JSON = "/apk/releases.json"

    private val APK_PATHS = listOf(
        Regex(
            "^/apk/flora-v[0-9A-Za-z][0-9A-Za-z._+-]{0,127}\\.apk$",
            RegexOption.IGNORE_CASE,
        ),
        // Legacy sideload name; optional -{hex} after -android busts CDN.
        Regex(
            "^/apk/flora\\.social-v[0-9A-Za-z][0-9A-Za-z._+-]{0,127}-android(?:-[a-f0-9]{6,16})?\\.apk$",
            RegexOption.IGNORE_CASE,
        ),
    )

    fun isAllowed(url: String): Boolean {
        val uri = runCatching { URI(url.trim()) }.getOrNull() ?: return false
        if (!"https".equals(uri.scheme, ignoreCase = true)) return false
        if (!HOST.equals(uri.host, ignoreCase = true)) return false
        if (!uri.rawUserInfo.isNullOrEmpty()) return false
        if (uri.port != -1) return false
        if (!uri.rawQuery.isNullOrEmpty() || !uri.rawFragment.isNullOrEmpty()) return false
        val path = uri.path ?: return false
        val lower = path.lowercase(Locale.ROOT)
        return lower == LATEST_JSON || lower == RELEASES_JSON || APK_PATHS.any { it.matches(path) }
    }

    /**
     * Resolves an HTTP redirect target for channel metadata. Redirects must stay on the
     * canonical HTTPS channel origin under `/apk/` so a manifest fetch cannot be moved to
     * another origin.
     */
    fun resolveAllowedRedirect(currentUrl: String, location: String?): String? {
        val raw = location?.trim().orEmpty()
        if (raw.isEmpty()) return null
        val base = runCatching { URI(currentUrl.trim()) }.getOrNull() ?: return null
        val next = runCatching { base.resolve(raw) }.getOrNull() ?: return null
        if (!"https".equals(next.scheme, ignoreCase = true)) return null
        if (!HOST.equals(next.host, ignoreCase = true)) return null
        if (!next.rawUserInfo.isNullOrEmpty()) return null
        if (next.port != -1) return null
        if (!next.rawFragment.isNullOrEmpty()) return null
        val rawPath = next.rawPath ?: return null
        if (rawPath.contains('\\') || rawPath.contains('\u0000')) return null
        if (rawPath.split('/').any { it == "." || it == ".." }) return null
        val lowerRawPath = rawPath.lowercase(Locale.ROOT)
        if (lowerRawPath.contains("%2e") ||
            lowerRawPath.contains("%2f") ||
            lowerRawPath.contains("%5c") ||
            lowerRawPath.contains("%00")
        ) {
            return null
        }
        if (!lowerRawPath.startsWith("/apk/")) return null
        val query = next.rawQuery
        if (query != null && query.length > MAX_REDIRECT_QUERY_CHARS) return null
        return next.toString()
    }

    private const val MAX_REDIRECT_QUERY_CHARS = 512
}
