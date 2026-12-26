package social.flora.platform.apk

import java.net.URI
import java.util.Locale

data class ApkChannelRelease(
    val version: String,
    val versionCode: Int,
    val apkFileName: String,
    val apkUrl: String,
    val sha256: String,
    val sizeBytes: Long?,
    val publishedAt: String,
)

data class ApkChannelCatalog(
    val updatedAt: String,
    val releases: List<ApkChannelRelease>,
)

/** Port of RN `manifest_security.ts` and `channel_officiality.ts`. */
object ApkManifestSecurity {
    const val CHANNEL_HOST = "social.flora-s.net"

    private val SHA256_HEX = Regex("^[a-f0-9]{64}$", RegexOption.IGNORE_CASE)
    private val RELEASE_VERSION = Regex("^[0-9A-Za-z][0-9A-Za-z._+-]{0,127}$")
    private val CHANNEL_APK_PATHS = listOf(
        Regex(
            "^/apk/flora-v([0-9A-Za-z][0-9A-Za-z._+-]{0,127})\\.apk$",
            RegexOption.IGNORE_CASE,
        ),
        Regex(
            "^/apk/flora\\.social-v([0-9A-Za-z][0-9A-Za-z._+-]{0,127})-android(?:-[a-f0-9]{6,16})?\\.apk$",
            RegexOption.IGNORE_CASE,
        ),
    )

    fun normalizeTrustedSha256(value: Any?): String? {
        if (value !is String) return null
        val trimmed = value.trim()
        if (!SHA256_HEX.matches(trimmed)) return null
        return trimmed.lowercase(Locale.ROOT)
    }

    fun isSafeReleaseVersion(value: String): Boolean = RELEASE_VERSION.matches(value)

    fun trustedApkVersionFromUrl(value: String?): String? {
        if (value == null) return null
        val uri = runCatching { URI(value) }.getOrNull() ?: return null
        if (!"https".equals(uri.scheme, ignoreCase = true)) return null
        if (!CHANNEL_HOST.equals(uri.host, ignoreCase = true)) return null
        if (uri.port != -1) return null
        if (!uri.rawUserInfo.isNullOrEmpty()) return null
        if (!uri.rawQuery.isNullOrEmpty() || !uri.rawFragment.isNullOrEmpty()) return null
        val path = uri.path ?: return null
        for (pattern in CHANNEL_APK_PATHS) {
            val match = pattern.matchEntire(path) ?: continue
            return match.groupValues.getOrNull(1)?.takeIf { it.isNotEmpty() }
        }
        return null
    }

    fun isTrustedApkUrl(value: Any?): Boolean =
        value is String && trustedApkVersionFromUrl(value) != null

    fun isOfficialChannelRelease(
        installedVersion: String,
        installedVersionCode: Int,
        releases: List<ApkChannelRelease>,
    ): Boolean {
        if (installedVersion.isEmpty() || installedVersionCode < 1 || releases.isEmpty()) {
            return false
        }
        return releases.any {
            it.versionCode == installedVersionCode && it.version == installedVersion
        }
    }
}
