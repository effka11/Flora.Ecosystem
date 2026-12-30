package social.flora.platform.apk

import android.app.DownloadManager
import android.content.pm.PackageManager

/** Pure update rules shared by the coordinator, facade and JVM tests. */
object ApkUpdateLogic {
    const val MAX_APK_SIZE_BYTES: Long = 512L * 1024L * 1024L
    private val INTEGER_TEXT = Regex("^-?[0-9]+$")

    fun parseManifestFromData(data: Map<String, String>): UpdateManifest? {
        val version = data["version"]?.trim().orEmpty()
        val versionCode = data["versionCode"]?.toIntOrNull() ?: return null
        val apkUrl = data["apkUrl"]?.trim().orEmpty()
        val sha256 = ApkManifestSecurity.normalizeTrustedSha256(data["sha256"]) ?: return null
        if (version.isEmpty() || !ApkManifestSecurity.isSafeReleaseVersion(version)) return null
        if (versionCode < 1) return null
        if (ApkManifestSecurity.trustedApkVersionFromUrl(apkUrl) != version) return null
        val rawSizeText = data["sizeBytes"]?.trim()
        val rawSize = if (rawSizeText.isNullOrEmpty()) {
            null
        } else {
            if (!INTEGER_TEXT.matches(rawSizeText)) return null
            rawSizeText.toLongOrNull() ?: return null
        }
        if (rawSize != null && rawSize > MAX_APK_SIZE_BYTES) return null
        val sizeBytes = rawSize?.takeIf { it > 0L }
        return UpdateManifest(
            version = version,
            versionCode = versionCode,
            apkUrl = apkUrl,
            sha256 = sha256,
            sizeBytes = sizeBytes,
            notificationUuid = data["notificationUuid"]?.trim(),
            text = data["text"]?.trim(),
        )
    }

    fun parseManifestFromJs(map: Map<String, Any?>): UpdateManifest? {
        val version = (map["version"] as? String)?.trim().orEmpty()
        val versionCode = when (val v = map["versionCode"]) {
            is Number -> {
                val d = v.toDouble()
                if (!d.isFinite() || d != Math.rint(d) || d < 1.0 || d > Int.MAX_VALUE.toDouble()) {
                    return null
                }
                d.toInt()
            }
            is String -> v.toIntOrNull()
            else -> null
        } ?: return null
        val apkUrl = (map["apkUrl"] as? String)?.trim().orEmpty()
        val sha256 = ApkManifestSecurity.normalizeTrustedSha256(map["sha256"] as? String) ?: return null
        if (version.isEmpty() || !ApkManifestSecurity.isSafeReleaseVersion(version)) return null
        if (versionCode < 1) return null
        if (ApkManifestSecurity.trustedApkVersionFromUrl(apkUrl) != version) return null
        val sizeBytes = when (val s = map["sizeBytes"]) {
            is Number -> {
                val d = s.toDouble()
                if (!d.isFinite() || d != Math.rint(d) || d > MAX_APK_SIZE_BYTES.toDouble()) {
                    return null
                }
                d.toLong().takeIf { it > 0L }
            }
            is String -> {
                val text = s.trim()
                if (text.isEmpty()) {
                    null
                } else {
                    if (!INTEGER_TEXT.matches(text)) return null
                    val v = text.toLongOrNull() ?: return null
                    if (v > MAX_APK_SIZE_BYTES) return null
                    v.takeIf { it > 0L }
                }
            }
            else -> null
        }
        return UpdateManifest(
            version = version,
            versionCode = versionCode,
            apkUrl = apkUrl,
            sha256 = sha256,
            sizeBytes = sizeBytes,
            notificationUuid = map["notificationUuid"] as? String,
            text = map["text"] as? String,
        )
    }

    /** The update APK must be signed by the same signer set as the installed app. */
    fun signersMatch(installed: Set<String>, candidate: Set<String>): Boolean =
        installed.isNotEmpty() && installed == candidate

    /** Picks `GET_SIGNING_CERTIFICATES` on API 28+ and the legacy `GET_SIGNATURES` flag below. */
    fun signingFlagForApi(apiLevel: Int): Int =
        if (apiLevel >= 28) {
            PackageManager.GET_SIGNING_CERTIFICATES
        } else {
            @Suppress("DEPRECATION")
            PackageManager.GET_SIGNATURES
        }

    /**
     * Mirrors `SigningInfo`: multi-signer packages keep their APK contents signers; otherwise the
     * signing certificate history is the authoritative signer set (rotation lineage included).
     */
    fun <T> chooseSignerSource(
        multipleSigners: Boolean,
        apkContents: List<T>,
        certificateHistory: List<T>,
    ): List<T> = if (multipleSigners) apkContents else certificateHistory

    /**
     * Staging can be promoted only when DownloadManager does not still own an in-flight row
     * (pending/running/paused) and did not report a failed transfer.
     */
    fun shouldPromoteStaging(downloadStatus: Int?): Boolean =
        downloadStatus == null || downloadStatus == DownloadManager.STATUS_SUCCESSFUL

    /** Channel size only gates incomplete downloads; SHA stays binding. */
    fun isIncompleteDownload(fileSize: Long, manifest: UpdateManifest): Boolean {
        val expected = manifest.sizeBytes ?: return false
        return expected > 0L && fileSize < expected
    }

    fun isPermissionDeniedInstallError(message: String): Boolean =
        message.contains("Permission Denied", ignoreCase = true) ||
            message.contains("INSTALL_FAILED_INTERNAL_ERROR", ignoreCase = true)

    fun isNewerVersion(manifestVersionCode: Int, installedVersionCode: Int): Boolean =
        manifestVersionCode > installedVersionCode

    fun downloadFraction(written: Long, total: Long): Float? {
        if (total <= 0L || written < 0L) return null
        return (written.toDouble() / total.toDouble()).toFloat().coerceIn(0f, 1f)
    }
}
