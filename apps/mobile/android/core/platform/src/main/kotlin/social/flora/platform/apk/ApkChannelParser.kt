package social.flora.platform.apk

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.longOrNull

/** Parses the Flora channel JSON bodies (`update.json`, `releases.json`). */
object ApkChannelParser {
    private const val EPOCH = "1970-01-01T00:00:00.000Z"

    private fun parseObject(body: String): JsonObject? = runCatching {
        Json.parseToJsonElement(body.removePrefix("\uFEFF")) as? JsonObject
    }.getOrNull()

    fun parseLatestManifest(body: String): UpdateManifest? =
        parseObject(body)?.let(::parseManifestObject)

    fun parseManifestObject(obj: JsonObject): UpdateManifest? {
        val version = stringField(obj, "version")?.trim().orEmpty()
        if (version.isEmpty() || !ApkManifestSecurity.isSafeReleaseVersion(version)) return null
        val versionCode = intField(obj, "versionCode") ?: return null
        if (versionCode < 1) return null
        val apkUrl = stringField(obj, "apkUrl")?.trim().orEmpty()
        if (apkUrl.isEmpty()) return null
        if (ApkManifestSecurity.trustedApkVersionFromUrl(apkUrl) != version) return null
        val sha256 = ApkManifestSecurity.normalizeTrustedSha256(stringField(obj, "sha256"))
            ?: return null
        val sizeBytes = longField(obj, "sizeBytes")?.takeIf { it > 0L }
        return UpdateManifest(
            version = version,
            versionCode = versionCode,
            apkUrl = apkUrl,
            sha256 = sha256,
            sizeBytes = sizeBytes,
        )
    }

    fun parseCatalog(body: String): ApkChannelCatalog? {
        val obj = parseObject(body) ?: return null
        val releasesRaw = obj["releases"] as? JsonArray ?: return null
        val releases = releasesRaw.mapNotNull { element ->
            (element as? JsonObject)?.let(::parseRelease)
        }
        val updatedAt = stringField(obj, "updatedAt") ?: EPOCH
        return ApkChannelCatalog(updatedAt = updatedAt, releases = releases)
    }

    fun parseRelease(obj: JsonObject): ApkChannelRelease? {
        val version = stringField(obj, "version")?.trim().orEmpty()
        if (version.isEmpty() || !ApkManifestSecurity.isSafeReleaseVersion(version)) return null
        val apkUrl = stringField(obj, "apkUrl")?.trim().orEmpty()
        val sha256 = ApkManifestSecurity.normalizeTrustedSha256(stringField(obj, "sha256"))
            ?: return null
        val versionCode = intField(obj, "versionCode") ?: return null
        if (versionCode < 1) return null
        if (ApkManifestSecurity.trustedApkVersionFromUrl(apkUrl) != version) return null
        val sizeBytes = longField(obj, "sizeBytes")?.takeIf { it > 0L }
        val apkFileName = stringField(obj, "apkFileName")?.trim()?.takeIf { it.isNotEmpty() }
            ?: "flora-v$version.apk"
        val publishedAt = stringField(obj, "publishedAt") ?: EPOCH
        return ApkChannelRelease(
            version = version,
            versionCode = versionCode,
            apkFileName = apkFileName,
            apkUrl = apkUrl,
            sha256 = sha256,
            sizeBytes = sizeBytes,
            publishedAt = publishedAt,
        )
    }

    fun releaseToManifest(release: ApkChannelRelease): UpdateManifest? {
        if (!ApkManifestSecurity.isSafeReleaseVersion(release.version)) return null
        if (release.versionCode < 1) return null
        val sha256 = ApkManifestSecurity.normalizeTrustedSha256(release.sha256) ?: return null
        if (ApkManifestSecurity.trustedApkVersionFromUrl(release.apkUrl) != release.version) {
            return null
        }
        return UpdateManifest(
            version = release.version,
            versionCode = release.versionCode,
            apkUrl = release.apkUrl,
            sha256 = sha256,
            sizeBytes = release.sizeBytes?.takeIf { it > 0L },
        )
    }

    private fun stringField(obj: JsonObject, key: String): String? {
        val element = obj[key]
        if (element == null || element is JsonNull) return null
        val primitive = element as? JsonPrimitive ?: return null
        if (!primitive.isString) return null
        return primitive.content
    }

    private fun intField(obj: JsonObject, key: String): Int? {
        val primitive = numericPrimitive(obj, key) ?: return null
        return primitive.intOrNull
    }

    private fun longField(obj: JsonObject, key: String): Long? {
        val primitive = numericPrimitive(obj, key) ?: return null
        return primitive.longOrNull
    }

    private fun numericPrimitive(obj: JsonObject, key: String): JsonPrimitive? {
        val element = obj[key]
        if (element == null || element is JsonNull) return null
        val primitive = element as? JsonPrimitive ?: return null
        if (primitive.isString) return null
        return primitive
    }
}
