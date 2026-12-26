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
}
