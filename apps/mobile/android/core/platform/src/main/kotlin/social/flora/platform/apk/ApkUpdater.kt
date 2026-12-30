package social.flora.platform.apk

import android.app.Activity
import android.app.DownloadManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong

sealed interface ApkDownloadResult {
    data class Success(val uri: String, val bytes: Long) : ApkDownloadResult
    data class Failure(val code: String, val message: String) : ApkDownloadResult
    data object Cancelled : ApkDownloadResult
}

/**
 * Kotlin facade of the retired Expo `FloraApkUpdater` module: update state,
 * DownloadManager download with progress, SHA-256 verification, install
 * permission page and interactive PackageInstaller / system-installer launch.
 */
object ApkUpdater {
    private val downloadCancel = AtomicBoolean(false)
    private val activeDownloadId = AtomicLong(-1)
    private val mainHandler = Handler(Looper.getMainLooper())

    fun isAvailable(): Boolean = true

    fun canRequestPackageInstalls(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return true
        return context.packageManager.canRequestPackageInstalls()
    }

    fun sdkInt(): Int = Build.VERSION.SDK_INT

    fun updateDir(context: Context): File = UpdateCoordinator.updateDir(context)

    fun pendingApk(context: Context): File = UpdateCoordinator.pendingApk(context)

    fun getUpdateState(context: Context): Map<String, Any?> =
        UpdateCoordinator.getState(context)

    fun isAutoUpdateEnabled(context: Context): Boolean =
        UpdateStateStore(context).isAutoUpdateEnabled()

    fun setAutoUpdateEnabled(context: Context, enabled: Boolean) {
        UpdateStateStore(context).setAutoUpdateEnabled(enabled)
    }

    fun startAutoUpdate(context: Context, manifest: Map<String, Any?>): Boolean {
        val parsed = UpdateCoordinator.parseManifestFromJs(manifest) ?: return false
        UpdateCoordinator.startAuto(context, parsed, showTray = false)
        return true
    }

    fun startAutoUpdate(context: Context, manifest: UpdateManifest, showTray: Boolean = false) {
        UpdateCoordinator.startAuto(context, manifest, showTray)
    }

    fun cancelUpdate(context: Context) {
        UpdateCoordinator.cancel(context)
        downloadCancel.set(true)
        cancelActiveSystemDownload(context)
    }

    fun setUiOwnsPending(active: Boolean) {
        UpdateCoordinator.setUiOwnsPending(active)
    }

    fun cancelDownload(context: Context) {
        downloadCancel.set(true)
        cancelActiveSystemDownload(context)
    }

    fun requestInstallPermission(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return true
        if (context.packageManager.canRequestPackageInstalls()) return true
        openUnknownAppSourcesSettings(context)
        return false
    }

    /**
     * Always opens the OS install-permission page (even when already granted) — for toggle OFF.
     * Returns true if Settings was launched; false on API < O (no such page).
     */
    fun openInstallPermissionSettings(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return false
        openUnknownAppSourcesSettings(context)
        return true
    }

    fun sha256File(context: Context, filePath: String): String =
        UpdateCoordinator.sha256File(resolveApkFile(context, filePath))

    fun resolveApkFile(context: Context, filePath: String): File {
        val path = filePath.removePrefix("file://")
        val candidate = File(path).canonicalFile
        val root = UpdateCoordinator.updateDir(context).canonicalFile
        val rootPath = root.path
        val candidatePath = candidate.path
        if (candidatePath != rootPath && !candidatePath.startsWith(rootPath + File.separator)) {
            throw IllegalArgumentException("APK path outside flora-update sandbox: $filePath")
        }
        return candidate
    }

    /**
     * Blocking DownloadManager download into the sandbox with progress callbacks
     * delivered on the main looper. Mirror of the module's `downloadFile`.
     */
    fun downloadFile(
        context: Context,
        url: String,
        filePath: String,
        onProgress: ((written: Long, total: Long) -> Unit)? = null,
    ): ApkDownloadResult {
        val app = context.applicationContext ?: context
        downloadCancel.set(false)
        var downloadId = -1L

        fun emitProgress(written: Long, total: Long) {
            if (onProgress != null) mainHandler.post { onProgress(written, total) }
        }

        return try {
            if (!UpdateUrlAllowlist.isAllowed(url)) {
                return ApkDownloadResult.Failure("E_URL", "APK URL not allowlisted")
            }
            val dest = resolveApkFile(app, filePath)
            dest.parentFile?.mkdirs()
            if (dest.exists()) dest.delete()
            val staging = UpdateCoordinator.downloadStagingApk(app)
                ?: return ApkDownloadResult.Failure("E_DOWNLOAD", "External storage unavailable")
            staging.parentFile?.mkdirs()
            if (staging.exists()) staging.delete()

            val dm = app.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
            val request = DownloadManager.Request(Uri.parse(url))
                .setTitle("Flora")
                .setDescription("Загрузка обновления")
                .setMimeType("application/vnd.android.package-archive")
                .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE)
                .setAllowedOverMetered(true)
                .setAllowedOverRoaming(true)
                .setDestinationUri(Uri.fromFile(staging))
            applyFloraDownloadHeaders(request)

            downloadId = dm.enqueue(request)
            activeDownloadId.set(downloadId)

            var lastEmit = 0L
            while (true) {
                if (downloadCancel.get()) {
                    runCatching { dm.remove(downloadId) }
                    activeDownloadId.set(-1)
                    return ApkDownloadResult.Cancelled
                }

                val query = DownloadManager.Query().setFilterById(downloadId)
                dm.query(query).use { cursor ->
                    if (cursor == null || !cursor.moveToFirst()) {
                        Thread.sleep(400)
                        return@use
                    }

                    val status = cursor.getInt(
                        cursor.getColumnIndexOrThrow(DownloadManager.COLUMN_STATUS),
                    )
                    val written = cursor.getLong(
                        cursor.getColumnIndexOrThrow(DownloadManager.COLUMN_BYTES_DOWNLOADED_SO_FAR),
                    )
                    val total = cursor.getLong(
                        cursor.getColumnIndexOrThrow(DownloadManager.COLUMN_TOTAL_SIZE_BYTES),
                    )
                    val reasonIdx = cursor.getColumnIndex(DownloadManager.COLUMN_REASON)
                    val reason = if (reasonIdx >= 0) cursor.getInt(reasonIdx) else 0

                    // Emit often so the progress bar moves (DownloadManager may not
                    // expose a partial file for polling).
                    if (written != lastEmit || status == DownloadManager.STATUS_SUCCESSFUL) {
                        lastEmit = written
                        emitProgress(written, total)
                    }

                    when (status) {
                        DownloadManager.STATUS_SUCCESSFUL -> {
                            activeDownloadId.set(-1)
                            val localUriIdx = cursor.getColumnIndex(DownloadManager.COLUMN_LOCAL_URI)
                            val localUri = if (localUriIdx >= 0) cursor.getString(localUriIdx) else null

                            var outFile = when {
                                staging.exists() && staging.length() > 0L -> staging
                                dest.exists() && dest.length() > 0L -> dest
                                else -> null
                            }
                            if (outFile == null) {
                                outFile = adoptDownloadManagerFile(app, dest, localUri)
                            }
                            if (outFile == null || !outFile.exists() || outFile.length() == 0L) {
                                return ApkDownloadResult.Failure(
                                    "E_DOWNLOAD",
                                    "Download finished but file is empty",
                                )
                            }
                            if (outFile.absolutePath != dest.absolutePath) {
                                dest.parentFile?.mkdirs()
                                outFile.copyTo(dest, overwrite = true)
                                outFile = dest
                            }
                            if (staging.exists() && staging.absolutePath != outFile.absolutePath) {
                                staging.delete()
                            }
                            emitProgress(outFile.length(), outFile.length())
                            return ApkDownloadResult.Success(
                                "file://${outFile.absolutePath}",
                                outFile.length(),
                            )
                        }
                        DownloadManager.STATUS_FAILED -> {
                            activeDownloadId.set(-1)
                            return ApkDownloadResult.Failure(
                                "E_DOWNLOAD",
                                "DownloadManager failed (reason=$reason)",
                            )
                        }
                        else -> Unit
                    }
                }
                Thread.sleep(400)
            }
            @Suppress("UNREACHABLE_CODE")
            ApkDownloadResult.Failure("E_DOWNLOAD", "download loop ended")
        } catch (e: Exception) {
            if (downloadId >= 0) {
                runCatching {
                    val dm = app.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
                    dm.remove(downloadId)
                }
                activeDownloadId.set(-1)
            }
            runCatching { UpdateCoordinator.downloadStagingApk(app)?.delete() }
            if (downloadCancel.get()) {
                ApkDownloadResult.Cancelled
            } else {
                ApkDownloadResult.Failure("E_DOWNLOAD", e.message ?: "download failed")
            }
        }
    }

    /**
     * Interactive or silent install of an APK inside the sandbox. The callback
     * runs on the main looper when the OS installer settles (or immediately for
     * the API < 31 system-installer path).
     */
    fun installApk(
        context: Context,
        filePath: String,
        allowUserAction: Boolean,
        onResult: (ApkInstallResult) -> Unit,
    ) {
        val app = context.applicationContext ?: context
        fun deliver(result: ApkInstallResult) {
            mainHandler.post { onResult(result) }
        }
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O &&
                !app.packageManager.canRequestPackageInstalls()
            ) {
                deliver(
                    ApkInstallResult.Failure(
                        "E_NO_PERMISSION",
                        "REQUEST_INSTALL_PACKAGES not granted",
                    ),
                )
                return
            }

            val apk = resolveApkFile(app, filePath)
            if (!apk.exists() || apk.length() == 0L) {
                deliver(ApkInstallResult.Failure("E_APK_MISSING", "APK not found: ${apk.absolutePath}"))
                return
            }

            if (ApkInstallBridge.hasPending()) {
                deliver(ApkInstallResult.Failure("E_IN_FLIGHT", "Another install is already in progress"))
                return
            }

            // API 29–30: open system installer immediately (no PackageInstaller callback).
            // Keep uiOwnsPending until process returns (UpdateCoordinator ProcessLifecycle).
            if (allowUserAction && Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
                UpdateCoordinator.setUiOwnsPending(true)
                val ok = UpdateCoordinator.commitInstallForJs(app, apk, allowUserAction = true)
                if (!ok) {
                    UpdateCoordinator.setUiOwnsPending(false)
                    val err = UpdateStateStore(app).getLastError() ?: "Install failed"
                    val code = if (err.contains("REQUEST_INSTALL")) "E_NO_PERMISSION" else "E_INSTALL"
                    deliver(ApkInstallResult.Failure(code, err))
                    return
                }
                deliver(ApkInstallResult.PendingUserAction("System installer opened"))
                return
            }

            if (!ApkInstallBridge.begin(allowUserAction) { result -> deliver(result) }) {
                deliver(ApkInstallResult.Failure("E_IN_FLIGHT", "Another install is already in progress"))
                return
            }
            UpdateCoordinator.setUiOwnsPending(allowUserAction)

            val ok = UpdateCoordinator.commitInstallForJs(app, apk, allowUserAction)
            if (!ok) {
                ApkInstallBridge.clear()
                UpdateCoordinator.setUiOwnsPending(false)
                val err = UpdateStateStore(app).getLastError() ?: "Install failed"
                val code = if (err.contains("REQUEST_INSTALL")) "E_NO_PERMISSION" else "E_INSTALL"
                deliver(ApkInstallResult.Failure(code, err))
            }
        } catch (e: Exception) {
            ApkInstallBridge.clear()
            UpdateCoordinator.setUiOwnsPending(false)
            deliver(ApkInstallResult.Failure("E_INSTALL", e.message ?: "Install failed"))
        }
    }

    private fun cancelActiveSystemDownload(context: Context) {
        val id = activeDownloadId.getAndSet(-1)
        if (id < 0) return
        val app = context.applicationContext ?: context
        runCatching {
            val dm = app.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
            dm.remove(id)
        }
    }

    private fun openUnknownAppSourcesSettings(context: Context) {
        val app = context.applicationContext ?: context
        val intent = Intent(
            Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
            Uri.parse("package:${app.packageName}"),
        )
        if (context is Activity) {
            context.startActivity(intent)
        } else {
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            app.startActivity(intent)
        }
    }
}
