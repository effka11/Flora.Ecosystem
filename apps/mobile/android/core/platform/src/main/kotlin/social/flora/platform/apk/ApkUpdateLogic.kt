package social.flora.platform.apk

/** Pure update rules shared by the coordinator, facade and JVM tests. */
object ApkUpdateLogic {
    private val SHA256_HEX = Regex("^[a-f0-9]{64}$")

    fun parseManifestFromData(data: Map<String, String>): UpdateManifest? {
        val version = data["version"]?.trim().orEmpty()
        val versionCode = data["versionCode"]?.toIntOrNull() ?: return null
        val apkUrl = data["apkUrl"]?.trim().orEmpty()
        val sha256 = data["sha256"]?.trim()?.lowercase().orEmpty()
        if (version.isEmpty() || versionCode < 1 || apkUrl.isEmpty()) return null
        if (!SHA256_HEX.matches(sha256)) return null
        val sizeBytes = data["sizeBytes"]?.toLongOrNull()?.takeIf { it > 0 }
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
            is Number -> v.toInt()
            is String -> v.toIntOrNull()
            else -> null
        } ?: return null
        val apkUrl = (map["apkUrl"] as? String)?.trim().orEmpty()
        val sha256 = (map["sha256"] as? String)?.trim()?.lowercase().orEmpty()
        if (version.isEmpty() || versionCode < 1 || apkUrl.isEmpty()) return null
        if (!SHA256_HEX.matches(sha256)) return null
        val sizeBytes = when (val s = map["sizeBytes"]) {
            is Number -> s.toLong().takeIf { it > 0 }
            is String -> s.toLongOrNull()?.takeIf { it > 0 }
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
