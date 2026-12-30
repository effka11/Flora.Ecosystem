package social.flora.platform.apk

import android.content.Context

enum class UpdatePhase {
    IDLE,
    DOWNLOADING,
    READY,
    INSTALL_SCHEDULED,
    INSTALLING,
    FAILED,
}

data class UpdateManifest(
    val version: String,
    val versionCode: Int,
    val apkUrl: String,
    val sha256: String,
    val sizeBytes: Long?,
    val notificationUuid: String? = null,
    val text: String? = null,
)

/** Small key/value seam so the update state store is testable on the JVM. */
interface ApkKeyValueStorage {
    fun getString(key: String): String?
    fun putString(key: String, value: String?)
    fun getInt(key: String, default: Int): Int
    fun putInt(key: String, value: Int)
    fun getLong(key: String, default: Long): Long
    fun putLong(key: String, value: Long)
    fun getBoolean(key: String, default: Boolean): Boolean
    fun putBoolean(key: String, value: Boolean)
    fun remove(key: String)
    fun clear()
}

class SharedPreferencesApkStorage(
    context: Context,
    prefsName: String = UpdateStateStore.PREFS_NAME,
) : ApkKeyValueStorage {
    private val prefs = context.applicationContext.getSharedPreferences(
        prefsName,
        Context.MODE_PRIVATE,
    )

    override fun getString(key: String): String? = prefs.getString(key, null)

    override fun putString(key: String, value: String?) {
        val editor = prefs.edit()
        if (value == null) editor.remove(key) else editor.putString(key, value)
        editor.apply()
    }

    override fun getInt(key: String, default: Int): Int = prefs.getInt(key, default)

    override fun putInt(key: String, value: Int) {
        prefs.edit().putInt(key, value).apply()
    }

    override fun getLong(key: String, default: Long): Long = prefs.getLong(key, default)

    override fun putLong(key: String, value: Long) {
        prefs.edit().putLong(key, value).apply()
    }

    override fun getBoolean(key: String, default: Boolean): Boolean =
        prefs.getBoolean(key, default)

    override fun putBoolean(key: String, value: Boolean) {
        prefs.edit().putBoolean(key, value).apply()
    }

    override fun remove(key: String) {
        prefs.edit().remove(key).apply()
    }

    override fun clear() {
        prefs.edit().clear().apply()
    }
}

/** Persisted sideload update state (SharedPreferences + pending.apk on disk). */
class UpdateStateStore(
    private val storage: ApkKeyValueStorage,
) {
    constructor(context: Context) : this(SharedPreferencesApkStorage(context))

    fun getPhase(): UpdatePhase {
        return try {
            UpdatePhase.valueOf(
                storage.getString(KEY_PHASE) ?: UpdatePhase.IDLE.name,
            )
        } catch (_: Exception) {
            UpdatePhase.IDLE
        }
    }

    fun setPhase(phase: UpdatePhase) {
        storage.putString(KEY_PHASE, phase.name)
    }

    fun getManifest(): UpdateManifest? {
        val versionCode = storage.getInt(KEY_VERSION_CODE, -1)
        val version = storage.getString(KEY_VERSION) ?: return null
        val apkUrl = storage.getString(KEY_APK_URL) ?: return null
        val sha256 = storage.getString(KEY_SHA256) ?: return null
        if (versionCode < 1 || version.isBlank() || apkUrl.isBlank() || sha256.isBlank()) {
            return null
        }
        val size = storage.getLong(KEY_SIZE, -1L)
        return UpdateManifest(
            version = version,
            versionCode = versionCode,
            apkUrl = apkUrl,
            sha256 = sha256,
            sizeBytes = if (size > 0) size else null,
            notificationUuid = storage.getString(KEY_NOTIF_UUID),
            text = storage.getString(KEY_TEXT),
        )
    }

    fun saveManifest(manifest: UpdateManifest) {
        storage.putString(KEY_VERSION, manifest.version)
        storage.putInt(KEY_VERSION_CODE, manifest.versionCode)
        storage.putString(KEY_APK_URL, manifest.apkUrl)
        storage.putString(KEY_SHA256, manifest.sha256.lowercase())
        storage.putLong(KEY_SIZE, manifest.sizeBytes ?: -1L)
        storage.putString(KEY_NOTIF_UUID, manifest.notificationUuid)
        storage.putString(KEY_TEXT, manifest.text)
    }

    fun getDownloadId(): Long = storage.getLong(KEY_DOWNLOAD_ID, -1L)

    fun setDownloadId(id: Long) {
        storage.putLong(KEY_DOWNLOAD_ID, id)
    }

    fun getLastError(): String? = storage.getString(KEY_ERROR)

    fun setLastError(message: String?) {
        storage.putString(KEY_ERROR, message)
    }

    fun clearError() {
        storage.remove(KEY_ERROR)
    }

    fun resetToIdle() {
        storage.putString(KEY_PHASE, UpdatePhase.IDLE.name)
        storage.remove(KEY_ERROR)
        storage.putLong(KEY_DOWNLOAD_ID, -1L)
    }

    fun isAutoUpdateEnabled(): Boolean = storage.getBoolean(KEY_AUTO_UPDATE, false)

    fun setAutoUpdateEnabled(enabled: Boolean) {
        storage.putBoolean(KEY_AUTO_UPDATE, enabled)
    }

    fun toJsMap(): Map<String, Any?> {
        val m = getManifest()
        return mapOf(
            "phase" to getPhase().name,
            "version" to m?.version,
            "versionCode" to m?.versionCode,
            "apkUrl" to m?.apkUrl,
            "sha256" to m?.sha256,
            "sizeBytes" to m?.sizeBytes,
            "lastError" to getLastError(),
            "downloadId" to getDownloadId(),
            "autoUpdateEnabled" to isAutoUpdateEnabled(),
        )
    }

    companion object {
        const val PREFS_NAME = "flora_apk_update"
        private const val KEY_PHASE = "phase"
        private const val KEY_VERSION = "version"
        private const val KEY_VERSION_CODE = "versionCode"
        private const val KEY_APK_URL = "apkUrl"
        private const val KEY_SHA256 = "sha256"
        private const val KEY_SIZE = "sizeBytes"
        private const val KEY_NOTIF_UUID = "notificationUuid"
        private const val KEY_TEXT = "text"
        private const val KEY_DOWNLOAD_ID = "downloadId"
        private const val KEY_ERROR = "lastError"
        private const val KEY_AUTO_UPDATE = "autoUpdateEnabled"
    }
}
