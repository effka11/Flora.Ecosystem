package social.flora.platform.apk

import android.app.Activity
import android.app.Application
import android.app.DownloadManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageInstaller
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.content.pm.Signature
import android.database.Cursor
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.util.Log
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import androidx.work.ExistingWorkPolicy
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.workDataOf
import java.io.File
import java.security.MessageDigest
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger

/**
 * Native sideload update orchestrator (port of the Expo module coordinator) —
 * download from the Flora channel anytime (opt-in), silent install only after
 * ≥3s with no UI (WorkManager delay survives process death).
 */
object UpdateCoordinator {
    private const val TAG = "FloraApkUpdate"
    private const val UPDATE_WORKER_NAME = "flora-apk-update"
    const val INSTALL_WORK_PREFIX = "flora-apk-install-"
    const val INSTALL_DELAY_SECONDS = 3L
    const val FILE_PROVIDER_SUFFIX = ".flora.platform.apk.provider"

    private val initialized = AtomicBoolean(false)
    private val startedActivities = AtomicInteger(0)
    @Volatile private var interactiveInstall = false

    /**
     * UI owns `pending.apk` through an interactive install (including confirm UI /
     * system installer). Held until SUCCESS/FAILURE — not cleared on
     * PENDING_USER_ACTION or immediately after launching the system installer (API < 31).
     */
    @Volatile private var uiOwnsPending = false

    /** Set when process stops while uiOwnsPending — clear ownership on next start if idle/ready. */
    @Volatile private var uiOwnsPendingBackgrounded = false

    /** Some OEMs return false from canRequestPackageInstalls while the process is stopping. */
    @Volatile private var installPermissionCached = false

    @Volatile private var processStarted = false

    @Volatile private var workerThread: Thread? = null
    private val updateWorker = Executors.newSingleThreadExecutor { runnable ->
        Thread(runnable, UPDATE_WORKER_NAME).also { workerThread = it }
    }

    fun init(application: Application) {
        if (!initialized.compareAndSet(false, true)) return
        application.registerActivityLifecycleCallbacks(
            object : Application.ActivityLifecycleCallbacks {
                override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) {}

                override fun onActivityStarted(activity: Activity) {
                    startedActivities.incrementAndGet()
                    // Do NOT cancel scheduled silent install here — the Worker aborts itself if
                    // UI is visible when the delay elapses.
                }

                override fun onActivityResumed(activity: Activity) {}

                override fun onActivityPaused(activity: Activity) {}

                override fun onActivityStopped(activity: Activity) {
                    val n = startedActivities.updateAndGet { cur -> (cur - 1).coerceAtLeast(0) }
                    if (n == 0) {
                        Log.i(TAG, "UI hidden (activity) — maybe schedule silent install")
                        maybeScheduleSilentInstall(application)
                    }
                }

                override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) {}

                override fun onActivityDestroyed(activity: Activity) {}
            },
        )
        // InitProvider posts after Application.onCreate — Activity may already be STARTED,
        // so activity counters alone can miss the first onStart. ProcessLifecycle is authoritative.
        ProcessLifecycleOwner.get().lifecycle.addObserver(
            object : DefaultLifecycleObserver {
                override fun onStart(owner: LifecycleOwner) {
                    processStarted = true
                    Log.i(TAG, "UI visible (process)")
                    if (uiOwnsPending && uiOwnsPendingBackgrounded) {
                        val phase = UpdateStateStore(application).getPhase()
                        when {
                            phase == UpdatePhase.FAILED || phase == UpdatePhase.IDLE -> {
                                Log.i(TAG, "Clearing uiOwnsPending after return (phase=$phase)")
                                setUiOwnsPending(false)
                            }
                            // Abandoned system installer / resolved API<31 path: no pending callback.
                            // Do NOT clear while PackageInstaller confirm still holds pending.
                            phase == UpdatePhase.READY && !ApkInstallBridge.hasPending() -> {
                                Log.i(TAG, "Clearing uiOwnsPending after return (abandoned installer UI)")
                                setUiOwnsPending(false)
                            }
                        }
                        uiOwnsPendingBackgrounded = false
                    }
                }

                override fun onStop(owner: LifecycleOwner) {
                    processStarted = false
                    Log.i(TAG, "UI hidden (process) — maybe schedule silent install")
                    if (uiOwnsPending) uiOwnsPendingBackgrounded = true
                    // While UI owns pending, skip scheduling (scheduleSilentInstall also gates).
                    maybeScheduleSilentInstall(application)
                }
            },
        )
        // Manifest receiver can miss COMPLETE on some OEMs; dynamic backup while process lives.
        val downloadReceiver =
            object : BroadcastReceiver() {
                override fun onReceive(context: Context, intent: Intent?) {
                    if (intent?.action != DownloadManager.ACTION_DOWNLOAD_COMPLETE) return
                    val id = intent.getLongExtra(DownloadManager.EXTRA_DOWNLOAD_ID, -1L)
                    if (id >= 0L) onDownloadComplete(context, id)
                }
            }
        val filter = IntentFilter(DownloadManager.ACTION_DOWNLOAD_COMPLETE)
        try {
            ContextCompat.registerReceiver(
                application,
                downloadReceiver,
                filter,
                ContextCompat.RECEIVER_EXPORTED,
            )
        } catch (e: Exception) {
            Log.w(TAG, "Failed to register download receiver", e)
        }

        runOnUpdateWorker { recoverAfterInit(application) }
        Log.i(
            TAG,
            "UpdateCoordinator initialized uiVisible=${isUiVisible()} " +
                "activities=${startedActivities.get()}",
        )
    }

    /**
     * True when the app UI is user-visible. Prefer ProcessLifecycle (survives late init);
     * activity count is a fast path once callbacks are attached.
     */
    fun isUiVisible(): Boolean =
        startedActivities.get() > 0 || processStarted

    fun setInteractiveInstall(active: Boolean) {
        interactiveInstall = active
        if (active) uiOwnsPending = true
    }

    fun setUiOwnsPending(active: Boolean) {
        uiOwnsPending = active
        if (active) {
            interactiveInstall = true
        } else {
            interactiveInstall = false
        }
    }

    fun isUiOwnsPending(): Boolean = uiOwnsPending

    /** UI session or mid-commit — startAuto must not clobber pending.apk. */
    private fun pendingOwnedByUi(store: UpdateStateStore): Boolean {
        return uiOwnsPending || interactiveInstall || store.getPhase() == UpdatePhase.INSTALLING
    }

    private fun maybeScheduleSilentInstall(context: Context) {
        val app = context.applicationContext ?: context
        runOnUpdateWorker { maybeScheduleSilentInstallOnWorker(app) }
    }

    private fun maybeScheduleSilentInstallOnWorker(app: Context) {
        if (!UpdateStateStore(app).isAutoUpdateEnabled()) {
            Log.i(TAG, "maybeSchedule skipped: auto-update preference off")
            return
        }
        // Finish download if COMPLETE broadcast was missed (common on Samsung).
        tryFinalizeDownload(app)
        if (uiOwnsPending || interactiveInstall) {
            Log.i(TAG, "maybeSchedule skipped: UI owns pending")
            return
        }
        val store = UpdateStateStore(app)
        val phase = store.getPhase()
        if (phase != UpdatePhase.READY && phase != UpdatePhase.INSTALL_SCHEDULED) {
            Log.i(TAG, "maybeSchedule skipped: phase=$phase")
            return
        }
        // API 31+ required for USER_ACTION_NOT_REQUIRED; don't re-query install permission
        // here — Samsung often returns false while the process is stopping.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            Log.i(TAG, "maybeSchedule skipped: API < 31 (silent install unsupported)")
            UpdateTrayNotifier.showReady(app, store.getManifest()?.version ?: "")
            return
        }
        // Schedule even if UI is briefly visible — Worker no-ops if still foreground at fire time.
        scheduleSilentInstall(app, store.getManifest()?.versionCode)
    }

    /** If DownloadManager finished but we never got ACTION_DOWNLOAD_COMPLETE, promote to READY. */
    private fun tryFinalizeDownload(context: Context) {
        val app = context.applicationContext
        val store = UpdateStateStore(app)
        if (store.getPhase() != UpdatePhase.DOWNLOADING) {
            // Orphan file with saved manifest (COMPLETE missed after process death).
            val manifest = store.getManifest() ?: return
            val apk = pendingApk(app)
            if (apk.exists() &&
                apk.length() > 0L &&
                (store.getPhase() == UpdatePhase.IDLE || store.getPhase() == UpdatePhase.FAILED) &&
                manifest.versionCode > installedVersionCode(app)
            ) {
                if (pendingMatchesChannel(app, apk, manifest)) {
                    store.setDownloadId(-1)
                    store.setPhase(UpdatePhase.READY)
                    store.clearError()
                    Log.i(TAG, "tryFinalize: orphan apk → READY")
                } else if (!ApkUpdateLogic.isIncompleteDownload(apk.length(), manifest)) {
                    apk.delete()
                    Log.w(TAG, "tryFinalize: orphan apk SHA mismatch — deleted")
                }
            }
            return
        }

        val id = store.getDownloadId()
        if (id >= 0L) {
            try {
                val dm = app.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
                dm.query(DownloadManager.Query().setFilterById(id))?.use { cursor ->
                    if (cursor.moveToFirst()) {
                        val status = cursor.getInt(
                            cursor.getColumnIndexOrThrow(DownloadManager.COLUMN_STATUS),
                        )
                        if (status == DownloadManager.STATUS_SUCCESSFUL) {
                            Log.i(TAG, "tryFinalize: DM SUCCESS id=$id → onDownloadComplete")
                            onDownloadComplete(app, id)
                            return
                        }
                        if (status == DownloadManager.STATUS_FAILED) {
                            fail(
                                app,
                                downloadFailureMessage(cursor, "DownloadManager STATUS_FAILED"),
                            )
                            return
                        }
                    }
                }
            } catch (e: Exception) {
                Log.w(TAG, "tryFinalize: DM query failed", e)
            }
        }

        val manifest = store.getManifest() ?: return
        val apk = pendingApk(app)
        if (apk.exists() && apk.length() > 0L) {
            if (ApkUpdateLogic.isIncompleteDownload(apk.length(), manifest)) return
            if (pendingMatchesChannel(app, apk, manifest)) {
                Log.i(TAG, "tryFinalize: pending.apk → READY")
                store.setDownloadId(-1)
                store.setPhase(UpdatePhase.READY)
                store.clearError()
            } else {
                apk.delete()
                fail(app, "SHA-256 mismatch")
            }
        }
    }

    /**
     * After process start: finish a missed DOWNLOAD_COMPLETE, heal stuck phases, and
     * schedule silent install if APK is READY while UI is already in background.
     */
    private fun recoverAfterInit(application: Application) {
        val store = UpdateStateStore(application)
        val phase = store.getPhase()
        val apk = pendingApk(application)
        val manifest = store.getManifest()
        val staging = downloadStagingApk(application)
        if (manifest != null && !apk.exists() && staging != null) {
            val status = downloadStatus(application, store.getDownloadId())
            if (ApkUpdateLogic.shouldPromoteStaging(status) &&
                staging.exists() &&
                staging.length() > 0L &&
                promoteStagingToPending(application, manifest, apk, staging)
            ) {
                Log.i(TAG, "recover: promoted verified staging APK → pending.apk")
            }
        }
        Log.i(
            TAG,
            "recover phase=$phase apkExists=${apk.exists()} apkBytes=${apk.length()} " +
                "manifestVc=${manifest?.versionCode} uiVisible=${isUiVisible()}",
        )

        if (manifest != null &&
            apk.exists() &&
            apk.length() > 0L &&
            (phase == UpdatePhase.DOWNLOADING || phase == UpdatePhase.IDLE ||
                phase == UpdatePhase.FAILED)
        ) {
            if (manifest.versionCode > installedVersionCode(application) &&
                !ApkUpdateLogic.isIncompleteDownload(apk.length(), manifest) &&
                pendingMatchesChannel(application, apk, manifest)
            ) {
                store.setDownloadId(-1)
                store.setPhase(UpdatePhase.READY)
                store.clearError()
                Log.i(TAG, "recover: verified orphan pending.apk → READY")
            } else if (!ApkUpdateLogic.isIncompleteDownload(apk.length(), manifest)) {
                Log.w(TAG, "recover: orphan apk SHA mismatch — deleted")
                apk.delete()
            } else {
                Log.w(TAG, "recover: orphan apk incomplete or not usable")
            }
        }

        val healed = store.getPhase()
        if ((healed == UpdatePhase.INSTALL_SCHEDULED || healed == UpdatePhase.INSTALLING) &&
            apk.exists() &&
            apk.length() > 0L
        ) {
            store.setPhase(UpdatePhase.READY)
            Log.i(TAG, "recover: $healed → READY after process restart")
        }

        if (store.getPhase() == UpdatePhase.DOWNLOADING) {
            val id = store.getDownloadId()
            if (id >= 0L) {
                try {
                    val dm = application.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
                    dm.query(DownloadManager.Query().setFilterById(id))?.use { cursor ->
                        if (cursor.moveToFirst()) {
                            val status = cursor.getInt(
                                cursor.getColumnIndexOrThrow(DownloadManager.COLUMN_STATUS),
                            )
                            if (status == DownloadManager.STATUS_SUCCESSFUL) {
                                Log.i(TAG, "recover: DownloadManager SUCCESS → onDownloadComplete")
                                onDownloadComplete(application, id)
                            } else if (status == DownloadManager.STATUS_FAILED) {
                                fail(
                                    application,
                                    downloadFailureMessage(
                                        cursor,
                                        "DownloadManager STATUS_FAILED",
                                    ),
                                )
                            }
                        }
                    }
                } catch (e: Exception) {
                    Log.w(TAG, "recover: download query failed", e)
                }
            }
        }

        maybeScheduleSilentInstall(application)
    }

    /**
     * Staging is written by DownloadManager; only promote it when no Transfer owns it anymore
     * and never delete it until the verified internal copy exists.
     */
    private fun promoteStagingToPending(
        context: Context,
        manifest: UpdateManifest,
        apk: File,
        staging: File,
    ): Boolean {
        val dir = apk.parentFile ?: return false
        if (!dir.isDirectory && !dir.mkdirs()) return false
        val temp = File(dir, ".${apk.name}.${java.util.UUID.randomUUID()}.tmp")
        try {
            staging.inputStream().use { input ->
                temp.outputStream().use { output -> input.copyTo(output) }
            }
        } catch (_: Exception) {
            temp.delete()
            return false
        }
        if (ApkUpdateLogic.isIncompleteDownload(temp.length(), manifest) ||
            !pendingMatchesChannel(context, temp, manifest)
        ) {
            temp.delete()
            return false
        }
        if (!temp.renameTo(apk)) {
            temp.delete()
            return false
        }
        staging.delete()
        return true
    }

    /** `null` means no DownloadManager row; query errors fail closed as an active download. */
    private fun downloadStatus(context: Context, downloadId: Long): Int? {
        if (downloadId < 0L) return null
        return try {
            val dm = context.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
            dm.query(DownloadManager.Query().setFilterById(downloadId))?.use { cursor ->
                if (!cursor.moveToFirst()) {
                    null
                } else {
                    cursor.getInt(cursor.getColumnIndexOrThrow(DownloadManager.COLUMN_STATUS))
                }
            }
        } catch (_: Exception) {
            DownloadManager.STATUS_RUNNING
        }
    }

    fun isInteractiveInstall(): Boolean = interactiveInstall

    fun canRequestPackageInstalls(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return true
        val ok = context.packageManager.canRequestPackageInstalls()
        if (ok) {
            installPermissionCached = true
            return true
        }
        // Live false while UI visible = real revoke; do not keep sticky OR.
        if (isUiVisible()) {
            installPermissionCached = false
            return false
        }
        // OEM quirk: live check can flip to false while process is stopping.
        return installPermissionCached
    }

    fun canAutoInstall(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return false
        return canRequestPackageInstalls(context)
    }

    fun getState(context: Context): Map<String, Any?> {
        return UpdateStateStore(context).toJsMap()
    }

    fun updateDir(context: Context): File {
        val dir = File(context.filesDir, "flora-update")
        if (!dir.exists()) dir.mkdirs()
        return dir
    }

    /**
     * DownloadManager cannot write into app-private storage, so it stages the APK in the
     * app-specific external directory. Every staged file is copied into [pendingApk] (internal
     * storage) and verified there before it can become READY or be installed.
     * Returns `null` when external storage is unavailable (fail-closed, no internal fallback).
     */
    fun downloadStagingDir(context: Context): File? {
        val base = context.getExternalFilesDir(null) ?: return null
        val dir = File(base, "flora-update")
        if (!dir.exists() && !dir.mkdirs()) return null
        return dir
    }

    fun downloadStagingApk(context: Context): File? =
        downloadStagingDir(context)?.let { File(it, "pending.apk") }

    fun pendingApk(context: Context): File = File(updateDir(context), "pending.apk")

    fun parseManifestFromData(data: Map<String, String>): UpdateManifest? =
        ApkUpdateLogic.parseManifestFromData(data)

    fun parseManifestFromJs(map: Map<String, Any?>): UpdateManifest? =
        ApkUpdateLogic.parseManifestFromJs(map)

    /** FCM / catch-up / JS auto path (Flora channel apkUrl only). */
    @Synchronized
    fun startAuto(context: Context, manifest: UpdateManifest, showTray: Boolean) {
        val app = context.applicationContext
        val store = UpdateStateStore(app)
        if (!store.isAutoUpdateEnabled()) {
            Log.i(TAG, "startAuto skipped: auto-update preference off")
            return
        }
        if (pendingOwnedByUi(store)) {
            Log.i(TAG, "startAuto skipped: UI owns pending")
            return
        }
        if (!canRequestPackageInstalls(app)) {
            Log.i(TAG, "startAuto skipped: no install permission")
            if (showTray) {
                UpdateTrayNotifier.showUpdateAvailable(
                    app,
                    "Flora",
                    manifest.text ?: "Новая версия Android - ${manifest.version}",
                )
            }
            return
        }
        if (!UpdateUrlAllowlist.isAllowed(manifest.apkUrl)) {
            fail(app, "APK URL not allowlisted")
            return
        }
        if (ApkManifestSecurity.trustedApkVersionFromUrl(manifest.apkUrl) != manifest.version) {
            fail(app, "APK URL version mismatch")
            return
        }
        if (ApkManifestSecurity.normalizeTrustedSha256(manifest.sha256) == null) {
            fail(app, "Invalid sha256")
            return
        }

        val installed = installedVersionCode(app)
        if (manifest.versionCode <= installed) {
            Log.i(TAG, "startAuto skipped: already installed ${manifest.versionCode}")
            return
        }

        val existing = store.getManifest()
        val phase = store.getPhase()
        if (existing?.versionCode == manifest.versionCode &&
            (phase == UpdatePhase.DOWNLOADING || phase == UpdatePhase.READY ||
                phase == UpdatePhase.INSTALL_SCHEDULED || phase == UpdatePhase.INSTALLING)
        ) {
            val shaChanged =
                !existing.sha256.equals(manifest.sha256, ignoreCase = true) ||
                    existing.apkUrl != manifest.apkUrl
            if (shaChanged &&
                (phase == UpdatePhase.READY ||
                    phase == UpdatePhase.INSTALL_SCHEDULED ||
                    phase == UpdatePhase.DOWNLOADING)
            ) {
                val pending = pendingApk(app)
                if (phase != UpdatePhase.DOWNLOADING &&
                    pending.exists() &&
                    pending.length() > 0L &&
                    pendingMatchesChannel(app, pending, manifest)
                ) {
                    store.saveManifest(manifest)
                    store.setDownloadId(-1)
                    store.setPhase(UpdatePhase.READY)
                    store.clearError()
                    Log.i(TAG, "startAuto same VC: channel sha/url updated, pending still matches")
                    if (canAutoInstall(app) && !uiOwnsPending && !interactiveInstall) {
                        scheduleSilentInstall(app, manifest.versionCode)
                    }
                    return
                }
                Log.i(TAG, "startAuto same VC: channel sha/url changed — re-download (was $phase)")
                // Cancel in-flight DownloadManager if any.
                val oldId = store.getDownloadId()
                if (oldId >= 0L) {
                    try {
                        val dm = app.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
                        dm.remove(oldId)
                    } catch (_: Exception) {
                    }
                    store.setDownloadId(-1)
                }
                cancelScheduledInstalls(app)
                pending.delete()
                store.saveManifest(manifest)
                store.clearError()
                if (showTray) {
                    UpdateTrayNotifier.showUpdateAvailable(
                        app,
                        "Flora",
                        manifest.text ?: "Новая версия Android - ${manifest.version}",
                    )
                }
                enqueueDownload(app, manifest)
                return
            }
            Log.i(TAG, "startAuto deduped versionCode=${manifest.versionCode} phase=$phase")
            if ((phase == UpdatePhase.READY) &&
                canAutoInstall(app) &&
                !uiOwnsPending &&
                !interactiveInstall
            ) {
                scheduleSilentInstall(app, manifest.versionCode)
            }
            return
        }

        if (showTray) {
            UpdateTrayNotifier.showUpdateAvailable(
                app,
                "Flora",
                manifest.text ?: "Новая версия Android - ${manifest.version}",
            )
        }

        store.saveManifest(manifest)
        store.clearError()

        // Reuse pending.apk only when SHA matches channel (fail-closed; no hash adoption).
        val pending = pendingApk(app)
        if (pending.exists() && pending.length() > 0L) {
            if (ApkUpdateLogic.isIncompleteDownload(pending.length(), manifest)) {
                if (store.getPhase() == UpdatePhase.DOWNLOADING) {
                    Log.i(TAG, "startAuto: incomplete pending while DOWNLOADING — wait")
                    return
                }
                pending.delete()
                Log.w(TAG, "startAuto: incomplete pending.apk — deleted, re-download")
            } else if (pendingMatchesChannel(app, pending, manifest)) {
                store.saveManifest(manifest)
                store.setDownloadId(-1)
                store.setPhase(UpdatePhase.READY)
                store.clearError()
                Log.i(
                    TAG,
                    "startAuto reused pending.apk → READY versionCode=${manifest.versionCode}",
                )
                if (!canAutoInstall(app)) {
                    UpdateTrayNotifier.showReady(app, manifest.version)
                    return
                }
                if (uiOwnsPending || interactiveInstall) {
                    UpdateTrayNotifier.showReady(app, manifest.version)
                    return
                }
                scheduleSilentInstall(app, manifest.versionCode)
                if (isUiVisible()) {
                    UpdateTrayNotifier.showReady(app, manifest.version)
                }
                return
            } else {
                pending.delete()
                Log.w(TAG, "startAuto: pending.apk SHA mismatch — deleted, re-download")
            }
        }

        enqueueDownload(app, manifest)
    }

    fun cancel(context: Context) {
        val app = context.applicationContext
        val store = UpdateStateStore(app)
        val id = store.getDownloadId()
        if (id >= 0) {
            try {
                val dm = app.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
                dm.remove(id)
            } catch (_: Exception) {
            }
        }
        cancelScheduledInstalls(app)
        pendingApk(app).delete()
        downloadStagingApk(app)?.delete()
        setUiOwnsPending(false)
        store.resetToIdle()
    }

    @Synchronized
    fun enqueueDownload(context: Context, manifest: UpdateManifest) {
        val app = context.applicationContext
        val store = UpdateStateStore(app)
        val dest = downloadStagingApk(app)
        if (dest == null) {
            fail(app, "External storage unavailable")
            return
        }
        dest.parentFile?.mkdirs()
        if (dest.exists()) dest.delete()
        pendingApk(app).delete()

        // Exact staging path in app-specific external storage; DownloadManager cannot write
        // into app-private filesDir. onDownloadComplete adopts the file into pendingApk().
        val request = DownloadManager.Request(Uri.parse(manifest.apkUrl))
            .setTitle("Flora")
            .setDescription("Загрузка обновления")
            .setMimeType("application/vnd.android.package-archive")
            .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE)
            .setAllowedOverMetered(true)
            .setAllowedOverRoaming(true)
            .setDestinationUri(Uri.fromFile(dest))
        applyFloraDownloadHeaders(request)

        val dm = app.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
        val id = dm.enqueue(request)
        store.setDownloadId(id)
        store.setPhase(UpdatePhase.DOWNLOADING)
        Log.i(
            TAG,
            "Download enqueued id=$id versionCode=${manifest.versionCode} dest=${dest.absolutePath}",
        )
    }

    fun onDownloadComplete(
        context: Context,
        downloadId: Long,
        onComplete: (() -> Unit)? = null,
    ) {
        val app = context.applicationContext ?: context
        val task = Runnable {
            try {
                onDownloadCompleteInternal(app, downloadId)
            } catch (e: Exception) {
                Log.w(TAG, "onDownloadComplete failed", e)
            } finally {
                onComplete?.invoke()
            }
        }
        if (Thread.currentThread() == workerThread) {
            task.run()
        } else {
            updateWorker.execute(task)
        }
    }

    private fun onDownloadCompleteInternal(app: Context, downloadId: Long) {
        val store = UpdateStateStore(app)
        val expectedId = store.getDownloadId()
        if (downloadId < 0 || downloadId != expectedId) {
            Log.w(
                TAG,
                "onDownloadComplete ignored id=$downloadId expected=$expectedId phase=${store.getPhase()}",
            )
            return
        }

        // Spoofed COMPLETE broadcasts: require DownloadManager to confirm SUCCESS.
        var localUri: String? = null
        try {
            val dm = app.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
            dm.query(DownloadManager.Query().setFilterById(downloadId))?.use { cursor ->
                if (!cursor.moveToFirst()) {
                    Log.w(TAG, "onDownloadComplete: no DM row for id=$downloadId")
                    return
                }
                val status = cursor.getInt(
                    cursor.getColumnIndexOrThrow(DownloadManager.COLUMN_STATUS),
                )
                if (status != DownloadManager.STATUS_SUCCESSFUL) {
                    Log.w(TAG, "onDownloadComplete ignored: DM status=$status id=$downloadId")
                    if (status == DownloadManager.STATUS_FAILED) {
                        fail(app, downloadFailureMessage(cursor, "DownloadManager STATUS_FAILED"))
                    }
                    return
                }
                val localUriIdx = cursor.getColumnIndex(DownloadManager.COLUMN_LOCAL_URI)
                localUri = if (localUriIdx >= 0) cursor.getString(localUriIdx) else null
            } ?: run {
                Log.w(TAG, "onDownloadComplete: DM query null id=$downloadId")
                return
            }
        } catch (e: Exception) {
            Log.w(TAG, "onDownloadComplete: DM query failed", e)
            return
        }

        val manifest = store.getManifest() ?: run {
            fail(app, "Missing manifest after download")
            return
        }

        val dest = pendingApk(app)
        val staging = downloadStagingApk(app)
        val adopted = adoptDownloadManagerFile(app, dest, localUri)
        val file = if (adopted != null && adopted.exists() && adopted.length() > 0L) {
            adopted
        } else if (staging != null && staging.exists() && staging.length() > 0L) {
            if (staging.absolutePath != dest.absolutePath) {
                dest.parentFile?.mkdirs()
                staging.copyTo(dest, overwrite = true)
            }
            dest
        } else {
            null
        }
        if (file == null || !file.exists() || file.length() == 0L) {
            fail(app, "Download finished but APK missing")
            return
        }
        // Verification and install run only on the app-private copy.
        if (staging != null && staging.exists() && staging.absolutePath != file.absolutePath) {
            staging.delete()
        }

        if (ApkUpdateLogic.isIncompleteDownload(file.length(), manifest)) {
            Log.w(
                TAG,
                "onDownloadComplete: incomplete size ${file.length()} < ${manifest.sizeBytes} — fail",
            )
            file.delete()
            fail(app, "Download incomplete (size)")
            return
        }
        if (!pendingMatchesChannel(app, file, manifest)) {
            file.delete()
            fail(app, "SHA-256 mismatch")
            return
        }

        store.setDownloadId(-1)
        store.setPhase(UpdatePhase.READY)
        store.clearError()
        Log.i(TAG, "APK ready versionCode=${manifest.versionCode}")

        if (!canAutoInstall(app)) {
            UpdateTrayNotifier.showReady(app, manifest.version)
            return
        }

        if (uiOwnsPending || interactiveInstall) {
            UpdateTrayNotifier.showReady(app, manifest.version)
            return
        }

        // Always enqueue delayed install. Worker skips if UI still visible when delay elapses.
        scheduleSilentInstall(app, manifest.versionCode)
        if (isUiVisible()) {
            Log.i(TAG, "Scheduled silent install while UI visible — will run after background")
            UpdateTrayNotifier.showReady(app, manifest.version)
        }
    }

    fun scheduleSilentInstall(context: Context, versionCode: Int?) {
        val app = context.applicationContext
        if (!UpdateStateStore(app).isAutoUpdateEnabled()) {
            Log.i(TAG, "scheduleSilentInstall skipped: auto-update preference off")
            return
        }
        val code = versionCode ?: return
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            Log.i(TAG, "scheduleSilentInstall skipped: API < 31")
            return
        }
        if (uiOwnsPending || interactiveInstall) {
            Log.i(TAG, "scheduleSilentInstall skipped: UI owns pending")
            return
        }

        val store = UpdateStateStore(context)
        val phase = store.getPhase()
        if (phase != UpdatePhase.READY && phase != UpdatePhase.INSTALL_SCHEDULED) {
            Log.i(TAG, "scheduleSilentInstall skipped: phase=$phase")
            return
        }
        // KEEP: do not reset the delay when catch-up / lifecycle re-enter while already scheduled.
        if (phase == UpdatePhase.INSTALL_SCHEDULED) {
            Log.i(TAG, "scheduleSilentInstall skipped: already scheduled versionCode=$code")
            return
        }
        store.setPhase(UpdatePhase.INSTALL_SCHEDULED)

        val work = OneTimeWorkRequestBuilder<FloraApkInstallWorker>()
            .setInitialDelay(INSTALL_DELAY_SECONDS, java.util.concurrent.TimeUnit.SECONDS)
            .setInputData(workDataOf(FloraApkInstallWorker.KEY_VERSION_CODE to code))
            .build()
        WorkManager.getInstance(context).enqueueUniqueWork(
            INSTALL_WORK_PREFIX + code,
            ExistingWorkPolicy.KEEP,
            work,
        )
        Log.i(TAG, "Scheduled silent install in ${INSTALL_DELAY_SECONDS}s versionCode=$code")
    }

    fun cancelScheduledInstalls(context: Context) {
        val store = UpdateStateStore(context)
        val code = store.getManifest()?.versionCode
        if (code != null) {
            runCatching {
                WorkManager.getInstance(context).cancelUniqueWork(INSTALL_WORK_PREFIX + code)
            }
        }
        if (store.getPhase() == UpdatePhase.INSTALL_SCHEDULED) {
            store.setPhase(UpdatePhase.READY)
        }
    }

    /** Called from WorkManager after delay. */
    fun trySilentInstall(context: Context, expectedVersionCode: Int): Boolean {
        val app = context.applicationContext
        fun softAbort(reason: String): Boolean {
            Log.i(TAG, "Silent install aborted: $reason")
            val store = UpdateStateStore(app)
            if (store.getPhase() == UpdatePhase.INSTALL_SCHEDULED) {
                store.setPhase(UpdatePhase.READY)
            }
            return false
        }

        if (!UpdateStateStore(app).isAutoUpdateEnabled()) {
            return softAbort("auto-update preference off")
        }
        if (isUiVisible() || uiOwnsPending || interactiveInstall) {
            return softAbort(
                "uiVisible=${isUiVisible()} uiOwns=$uiOwnsPending interactive=$interactiveInstall",
            )
        }
        if (!canAutoInstall(app)) {
            return softAbort("canAutoInstall=false")
        }

        val store = UpdateStateStore(app)
        val manifest = store.getManifest() ?: return softAbort("missing manifest")
        if (manifest.versionCode != expectedVersionCode) {
            return softAbort("version mismatch")
        }
        if (store.getPhase() != UpdatePhase.READY &&
            store.getPhase() != UpdatePhase.INSTALL_SCHEDULED
        ) {
            return softAbort("phase=${store.getPhase()}")
        }

        val apk = pendingApk(app)
        if (!apk.exists() || apk.length() == 0L) {
            fail(app, "APK missing at install time")
            return false
        }
        if (!pendingMatchesChannel(app, apk, manifest)) {
            apk.delete()
            fail(app, "SHA-256 mismatch at install time")
            return false
        }

        Log.i(TAG, "trySilentInstall commit versionCode=$expectedVersionCode")
        return commitInstall(app, apk, allowUserAction = false, store = store)
    }

    /** Used by the facade interactive / legacy install path. */
    fun commitInstallForJs(context: Context, apk: File, allowUserAction: Boolean): Boolean {
        val app = context.applicationContext
        interactiveInstall = allowUserAction
        if (allowUserAction) uiOwnsPending = true
        cancelScheduledInstalls(app)

        // Android 10–11: PackageInstaller sessions often fail with
        // INSTALL_FAILED_INTERNAL_ERROR: Permission Denied. Open the system installer UI instead.
        if (allowUserAction && Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            return launchSystemPackageInstaller(app, apk)
        }

        return commitInstall(app, apk, allowUserAction, UpdateStateStore(app))
    }

    /**
     * Interactive install via system package installer (FileProvider + ACTION_VIEW).
     * Reliable on API 29–30 where PackageInstaller self-update is flaky/OEM-blocked.
     */
    fun launchSystemPackageInstaller(context: Context, apk: File): Boolean {
        return try {
            val validationError = validateUpdateApk(context, apk)
            if (validationError != null) {
                fail(context, validationError)
                return false
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O &&
                !context.packageManager.canRequestPackageInstalls()
            ) {
                fail(context, "REQUEST_INSTALL_PACKAGES not granted")
                return false
            }

            val authority = "${context.packageName}$FILE_PROVIDER_SUFFIX"
            val uri = FileProvider.getUriForFile(context, authority, apk)
            val intent =
                Intent(Intent.ACTION_VIEW).apply {
                    setDataAndType(uri, "application/vnd.android.package-archive")
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }

            val targets =
                context.packageManager.queryIntentActivities(intent, PackageManager.MATCH_DEFAULT_ONLY)
            for (ri in targets) {
                context.grantUriPermission(
                    ri.activityInfo.packageName,
                    uri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION,
                )
            }

            context.startActivity(intent)
            UpdateStateStore(context).setPhase(UpdatePhase.READY)
            Log.i(TAG, "Launched system package installer for ${apk.name}")
            true
        } catch (e: Exception) {
            Log.e(TAG, "launchSystemPackageInstaller failed", e)
            fail(context, e.message ?: "System installer failed")
            false
        }
    }

    fun commitInstall(
        context: Context,
        apk: File,
        allowUserAction: Boolean,
        store: UpdateStateStore,
    ): Boolean {
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O &&
                !context.packageManager.canRequestPackageInstalls() &&
                !allowUserAction
            ) {
                fail(context, "REQUEST_INSTALL_PACKAGES not granted")
                return false
            }

            val validationError = validateUpdateApk(context, apk)
            if (validationError != null) {
                fail(context, validationError)
                return false
            }

            store.setPhase(UpdatePhase.INSTALLING)
            val installer = context.packageManager.packageInstaller
            val params =
                PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
            params.setAppPackageName(context.packageName)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                params.setRequireUserAction(
                    if (allowUserAction) {
                        PackageInstaller.SessionParams.USER_ACTION_REQUIRED
                    } else {
                        PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED
                    },
                )
            }

            val sessionId = installer.createSession(params)
            installer.openSession(sessionId).use { session ->
                session.openWrite("package", 0, apk.length()).use { out ->
                    apk.inputStream().use { input -> input.copyTo(out) }
                    session.fsync(out)
                }
                val callbackIntent = Intent(context, FloraApkInstallReceiver::class.java).apply {
                    action = FloraApkInstallReceiver.ACTION
                }
                val flags = android.app.PendingIntent.FLAG_UPDATE_CURRENT or
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                        android.app.PendingIntent.FLAG_MUTABLE
                    } else {
                        0
                    }
                val pendingIntent = android.app.PendingIntent.getBroadcast(
                    context,
                    sessionId,
                    callbackIntent,
                    flags,
                )
                session.commit(pendingIntent.intentSender)
            }
            Log.i(TAG, "Install session committed allowUserAction=$allowUserAction")
            return true
        } catch (e: Exception) {
            Log.e(TAG, "commitInstall failed", e)
            // Last resort for interactive path on OEMs that reject sessions.
            if (allowUserAction) {
                Log.w(TAG, "PackageInstaller threw — falling back to system installer UI")
                return launchSystemPackageInstaller(context, apk)
            }
            fail(context, e.message ?: "Install failed")
            return false
        }
    }

    private fun validateUpdateApk(context: Context, apk: File): String? {
        val flags = signingFlags()
        val archive = try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                context.packageManager.getPackageArchiveInfo(
                    apk.absolutePath,
                    PackageManager.PackageInfoFlags.of(flags.toLong()),
                )
            } else {
                @Suppress("DEPRECATION")
                context.packageManager.getPackageArchiveInfo(apk.absolutePath, flags)
            }
        } catch (_: Exception) {
            null
        } ?: return "APK package metadata is invalid"

        if (archive.packageName != context.packageName) {
            return "APK package name does not match Flora Social"
        }

        val archiveVersion = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            archive.longVersionCode
        } else {
            @Suppress("DEPRECATION")
            archive.versionCode.toLong()
        }
        val installedVersion = installedVersionCode(context).toLong()
        if (installedVersion > 0 && archiveVersion <= installedVersion) {
            return "APK versionCode must be greater than the installed version"
        }

        val installed = try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                context.packageManager.getPackageInfo(
                    context.packageName,
                    PackageManager.PackageInfoFlags.of(flags.toLong()),
                )
            } else {
                @Suppress("DEPRECATION")
                context.packageManager.getPackageInfo(context.packageName, flags)
            }
        } catch (_: Exception) {
            null
        } ?: return "Installed package metadata is unavailable"

        if (!ApkUpdateLogic.signersMatch(signerDigests(installed), signerDigests(archive))) {
            return "APK signing certificate does not match the installed app"
        }
        return null
    }

    private fun signingFlags(): Int = ApkUpdateLogic.signingFlagForApi(Build.VERSION.SDK_INT)

    @Suppress("DEPRECATION")
    private fun signerDigests(info: PackageInfo): Set<String> {
        val signatures: List<Signature> = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            val signing = info.signingInfo ?: return emptySet()
            ApkUpdateLogic.chooseSignerSource(
                signing.hasMultipleSigners(),
                signing.apkContentsSigners?.toList() ?: emptyList(),
                signing.signingCertificateHistory?.toList() ?: emptyList(),
            )
        } else {
            info.signatures?.toList() ?: emptyList()
        }
        if (signatures.isEmpty()) return emptySet()
        return signatures.map { signature -> sha256Hex(signature.toByteArray()) }.toSet()
    }

    private fun sha256Hex(bytes: ByteArray): String {
        val digest = MessageDigest.getInstance("SHA-256")
        return digest.digest(bytes).joinToString("") { "%02x".format(it) }
    }

    fun onInstallResult(context: Context, status: Int, message: String?, confirmIntent: Intent?) {
        val app = context.applicationContext
        val store = UpdateStateStore(app)
        when (status) {
            PackageInstaller.STATUS_SUCCESS -> {
                pendingApk(app).delete()
                downloadStagingApk(app)?.delete()
                store.resetToIdle()
                setUiOwnsPending(false)
                ApkInstallBridge.complete("success", message, confirmIntent)
            }
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                Log.w(TAG, "Install needs user action (OEM/silent blocked): $message")
                // Claim ownership even on silent path — no pending callback, but pending.apk
                // must not be clobbered by FCM startAuto while confirm UI / tray is outstanding.
                setUiOwnsPending(true)
                ApkInstallBridge.complete("pending_user_action", message, confirmIntent)
                // Keep APK for retry / notification tap.
                store.setPhase(UpdatePhase.READY)
                val version = store.getManifest()?.version ?: ""
                if (confirmIntent != null) {
                    if (uiOwnsPending || interactiveInstall || isUiVisible()) {
                        try {
                            confirmIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                            app.startActivity(confirmIntent)
                        } catch (e: Exception) {
                            Log.e(TAG, "Failed to start confirm activity", e)
                            UpdateTrayNotifier.showInstallConfirm(app, confirmIntent, version)
                        }
                    } else {
                        // Background: cannot start Activity — notification with user tap.
                        UpdateTrayNotifier.showInstallConfirm(app, confirmIntent, version)
                    }
                } else {
                    UpdateTrayNotifier.showReady(app, version)
                }
                // Ownership held until SUCCESS/FAILURE, cancel, or return-to-app without
                // pending callback (ProcessLifecycle onStart).
            }
            else -> {
                val detail = message ?: "PackageInstaller status $status"
                // Some OEMs (esp. Android 10) return Permission Denied instead of user-action.
                if ((uiOwnsPending || interactiveInstall) &&
                    ApkUpdateLogic.isPermissionDeniedInstallError(detail)
                ) {
                    val apk = pendingApk(app)
                    if (apk.exists() && apk.length() > 0L &&
                        launchSystemPackageInstaller(app, apk)
                    ) {
                        // Keep ownership while system installer is open (API quirk path).
                        ApkInstallBridge.complete(
                            "system_installer",
                            "System installer opened",
                            null,
                        )
                        return
                    }
                }
                fail(app, detail)
                setUiOwnsPending(false)
                ApkInstallBridge.complete("failure", detail, null)
            }
        }
    }

    /** Clean leftovers once the app process was replaced by a newly installed build. */
    private fun runOnUpdateWorker(task: () -> Unit) {
        if (Thread.currentThread() == workerThread) {
            runWorkerTask(task)
        } else {
            updateWorker.execute { runWorkerTask(task) }
        }
    }

    private fun runWorkerTask(task: () -> Unit) {
        try {
            task()
        } catch (e: Exception) {
            Log.w(TAG, "update worker task failed", e)
        }
    }

    fun onPackageReplaced(context: Context) {
        val app = context.applicationContext
        runCatching { cancelScheduledInstalls(app) }
        pendingApk(app).delete()
        downloadStagingApk(app)?.delete()
        UpdateStateStore(app).resetToIdle()
        setUiOwnsPending(false)
    }

    /** Channel SHA is binding; size only gates incomplete downloads. */
    private fun pendingMatchesChannel(
        context: Context,
        apk: File,
        manifest: UpdateManifest,
    ): Boolean {
        if (!apk.exists() || apk.length() <= 0L) return false
        if (ApkUpdateLogic.isIncompleteDownload(apk.length(), manifest)) return false
        if (!sha256File(apk).equals(manifest.sha256, ignoreCase = true)) return false
        return validateUpdateApk(context, apk) == null
    }

    private fun downloadFailureMessage(cursor: Cursor, prefix: String): String {
        val reasonIdx = cursor.getColumnIndex(DownloadManager.COLUMN_REASON)
        val reason = if (reasonIdx >= 0) cursor.getInt(reasonIdx) else -1
        Log.w(TAG, "$prefix COLUMN_REASON=$reason")
        return "$prefix reason=$reason"
    }

    private fun fail(context: Context, message: String) {
        val app = context.applicationContext
        cancelScheduledInstalls(app)
        val store = UpdateStateStore(app)
        store.setPhase(UpdatePhase.FAILED)
        store.setLastError(message)
        store.setDownloadId(-1)
        Log.w(TAG, "Update failed: $message")
        UpdateTrayNotifier.showDownloadFailed(app)
    }

    fun installedVersionCode(context: Context): Int {
        return try {
            val info = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                context.packageManager.getPackageInfo(
                    context.packageName,
                    PackageManager.PackageInfoFlags.of(0),
                )
            } else {
                @Suppress("DEPRECATION")
                context.packageManager.getPackageInfo(context.packageName, 0)
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                info.longVersionCode.toInt()
            } else {
                @Suppress("DEPRECATION")
                info.versionCode
            }
        } catch (_: Exception) {
            0
        }
    }

    fun sha256File(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
            while (true) {
                val read = input.read(buffer)
                if (read <= 0) break
                digest.update(buffer, 0, read)
            }
        }
        return digest.digest().joinToString("") { "%02x".format(it) }
    }
}
