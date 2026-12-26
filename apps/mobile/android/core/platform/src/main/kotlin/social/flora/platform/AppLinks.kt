package social.flora.platform

/** Link resolved for the upgrade-required screen (`store_links.ts`). */
data class UpgradeLink(val url: String, val label: String)

data class UpgradeLinkInput(
    val platform: String,
    /** EAS Play/AAB build (`extra.playStoreBuild === true`). */
    val playStoreBuild: Boolean = false,
    val androidPackage: String? = null,
    val iosStoreUrl: String? = null,
)

/**
 * Pure port of `apps/mobile/lib/store_links.ts`: resolves the store / website
 * CTA of the upgrade screen with a closed destination allowlist.
 */
object StoreLinks {
    const val PRODUCTION_ANDROID_PACKAGE = "social.flora.mobile"
    const val PLAY_STORE_URL_PREFIX = "https://play.google.com/store/apps/details?id="
    const val FLORA_SOCIAL_URL = "https://flora.social"

    const val LABEL_GOOGLE_PLAY = "Открыть Google Play"
    const val LABEL_APP_STORE = "Открыть App Store"
    const val LABEL_FLORA_SOCIAL = "Открыть flora.social"

    private val UNRESERVED = Regex("^[A-Za-z0-9\\-_.!~*'()]$")

    fun resolveUpgradeLink(input: UpgradeLinkInput): UpgradeLink {
        if (input.platform == "android" && input.playStoreBuild) {
            val pkg = input.androidPackage?.trim().orEmpty()
                .ifEmpty { PRODUCTION_ANDROID_PACKAGE }
            return UpgradeLink(
                url = PLAY_STORE_URL_PREFIX + encodeUriComponent(pkg),
                label = LABEL_GOOGLE_PLAY,
            )
        }
        if (input.platform == "ios") {
            val iosStoreUrl = input.iosStoreUrl?.trim().orEmpty()
            if (iosStoreUrl.isNotEmpty() && DeepLinkValidator.isAllowedExternalUrl(iosStoreUrl)) {
                return UpgradeLink(url = iosStoreUrl, label = LABEL_APP_STORE)
            }
        }
        return UpgradeLink(url = FLORA_SOCIAL_URL, label = LABEL_FLORA_SOCIAL)
    }

    internal fun encodeUriComponent(value: String): String {
        val out = StringBuilder(value.length)
        for (byte in value.toByteArray(Charsets.UTF_8)) {
            val code = byte.toInt() and 0xFF
            val char = code.toChar()
            if (char.code < 0x80 && UNRESERVED.matches(char.toString())) {
                out.append(char)
            } else {
                out.append('%')
                out.append(HEX[code shr 4])
                out.append(HEX[code and 0x0F])
            }
        }
        return out.toString()
    }

    private const val HEX = "0123456789ABCDEF"
}

/**
 * Pure port of `apps/mobile/lib/app_links.ts` and `apk_channel.ts` helpers:
 * public download/update URLs, version parsing and comparison for the
 * `app_update` push/notification surface.
 */
object AppLinks {
    const val FLORA_SOCIAL_VERSION_FALLBACK = "0.16.0-alpha"
    const val FLORA_APK_CHANNEL_ORIGIN = "https://social.flora-s.net"
    const val FLORA_APK_CHANNEL_BASE = "$FLORA_APK_CHANNEL_ORIGIN/apk"
    const val FLORA_APK_CHANNEL_RELEASES_URL = "$FLORA_APK_CHANNEL_BASE/releases.json"
    const val FLORA_APK_CHANNEL_LATEST_UPDATE_URL =
        "$FLORA_APK_CHANNEL_BASE/flora.social-android-update.json"
    const val FLORA_DOWNLOAD_PAGE_URL = "$FLORA_APK_CHANNEL_ORIGIN/download"
    const val FLORA_SOCIAL_CDN_ORIGIN = "https://social.flora-s.net"
    const val FLORA_GOV_CDN_ORIGIN = "https://gov.flora-s.net"

    private val ANDROID_VERSION_PATTERN = Regex("Android\\s*-\\s*(.+)$", RegexOption.IGNORE_CASE)
    private val SAFE_VERSION_PATTERN = Regex("^[0-9A-Za-z._-]{1,40}$")

    fun floraChannelApkFileName(version: String): String = "flora-v${version.trim()}.apk"

    fun buildFloraSocialApkChannelUrl(version: String): String =
        "$FLORA_APK_CHANNEL_BASE/${floraChannelApkFileName(version)}"

    fun buildFloraSocialApkDownloadUrl(version: String): String =
        buildFloraSocialApkChannelUrl(version)

    fun buildFloraSocialReleasePageUrl(@Suppress("UNUSED_PARAMETER") version: String): String =
        FLORA_DOWNLOAD_PAGE_URL

    /** Parses the version from broadcast text: «Новая версия Android - 0.7.0-alpha». */
    fun parseAppUpdateVersionFromText(text: String?): String? {
        if (text == null) return null
        val match = ANDROID_VERSION_PATTERN.find(text) ?: return null
        val version = match.groupValues[1].trim()
        return version.takeIf { it.isNotEmpty() }
    }

    /**
     * Compares Flora Social versions: core semver first, then prerelease
     * (no suffix > with suffix, otherwise lexicographic).
     */
    fun compareFloraSocialVersions(a: String, b: String): Int {
        val left = parseVersion(a)
        val right = parseVersion(b)
        for (index in 0 until 3) {
            val leftPart = left.first[index]
            val rightPart = right.first[index]
            if (leftPart != rightPart) return leftPart.compareTo(rightPart)
        }
        val leftPre = left.second
        val rightPre = right.second
        if (leftPre.isEmpty() && rightPre.isNotEmpty()) return 1
        if (leftPre.isNotEmpty() && rightPre.isEmpty()) return -1
        if (leftPre == rightPre) return 0
        return leftPre.compareTo(rightPre)
    }

    fun isAppUpdateNotificationInstalled(
        notificationText: String,
        appVersion: String = FLORA_SOCIAL_VERSION_FALLBACK,
    ): Boolean {
        val fromText = parseAppUpdateVersionFromText(notificationText) ?: return false
        return compareFloraSocialVersions(appVersion, fromText) >= 0
    }

    /** APK download for `app_update`: version from notification text, else app version. */
    fun resolveAppUpdateApkDownloadUrl(
        notificationText: String? = null,
        appVersion: String = FLORA_SOCIAL_VERSION_FALLBACK,
    ): String {
        val fromText = parseAppUpdateVersionFromText(notificationText)
        val version = fromText?.takeIf { SAFE_VERSION_PATTERN.matches(it) } ?: appVersion
        return buildFloraSocialApkDownloadUrl(version)
    }

    fun resolveAppUpdateReleasePageUrl(
        @Suppress("UNUSED_PARAMETER") notificationText: String? = null,
    ): String = FLORA_DOWNLOAD_PAGE_URL

    fun stripFloraOriginSlash(url: String): String = url.trim().trimEnd('/')

    fun resolveGovOrigin(explicit: String? = null): String {
        val trimmed = explicit?.trim().orEmpty()
        if (trimmed.isNotEmpty()) return stripFloraOriginSlash(trimmed)
        return FLORA_GOV_CDN_ORIGIN
    }

    private fun parseVersion(raw: String): Pair<List<Int>, String> {
        val trimmed = raw.trim()
        val dash = trimmed.indexOf('-')
        val corePart = if (dash >= 0) trimmed.substring(0, dash) else trimmed
        val pre = if (dash >= 0) trimmed.substring(dash + 1) else ""
        val parts = corePart.split('.').map { part ->
            part.trim().takeWhile { it in '0'..'9' }.toIntOrNull() ?: 0
        }
        val core = listOf(
            parts.getOrElse(0) { 0 },
            parts.getOrElse(1) { 0 },
            parts.getOrElse(2) { 0 },
        )
        return core to pre
    }

}
