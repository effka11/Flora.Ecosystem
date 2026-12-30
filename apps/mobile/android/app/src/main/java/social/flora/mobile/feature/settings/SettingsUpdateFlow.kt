package social.flora.mobile.feature.settings

import android.content.Context
import kotlin.coroutines.resume
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import social.flora.i18n.FloraStrings
import social.flora.platform.apk.ApkChannelClient
import social.flora.platform.apk.ApkDownloadResult
import social.flora.platform.apk.ApkInstallResult
import social.flora.platform.apk.ApkUpdateLogic
import social.flora.platform.apk.ApkUpdater
import social.flora.platform.apk.UpdateCoordinator
import social.flora.platform.apk.UpdateManifest
import social.flora.platform.apk.UpdatePhase
import social.flora.platform.apk.UpdateStateStore

/**
 * Real «Проверить обновления» flow (port of RN `runUserUpdateCheck` /
 * `runUserUpdateFromNotification` for the settings tab): channel manifest →
 * permission → join native download → verify SHA-256 → interactive install.
 */
internal suspend fun runRealUpdateCheck(
    context: Context,
    strings: FloraStrings,
    installedCode: Int,
    isCancelled: () -> Boolean,
    onProgress: (AppUpdateProgress) -> Unit,
): AppUpdateProgress {
    fun report(progress: AppUpdateProgress): AppUpdateProgress {
        onProgress(progress)
        return progress
    }

    report(
        AppUpdateProgress(
            AppUpdatePhase.CHECKING,
            message = strings.get("mobile.settings_updates.phase_checking"),
        ),
    )
    val client = ApkChannelClient.android(context)
    var manifest: UpdateManifest = withContext(Dispatchers.IO) {
        runCatching { client.fetchLatestUpdateManifest() }.getOrNull()
    } ?: return report(
        AppUpdateProgress(
            AppUpdatePhase.ERROR,
            message = strings.get("mobile.settings_updates.check_error"),
        ),
    )
    if (isCancelled()) return AppUpdateProgress(AppUpdatePhase.CHECKING)

    if (manifest.versionCode <= installedCode) {
        return report(
            AppUpdateProgress(
                AppUpdatePhase.DONE,
                message = strings.get("mobile.settings_updates.latest_installed"),
            ),
        )
    }

    if (!ApkUpdater.canRequestPackageInstalls(context)) {
        report(AppUpdateProgress(AppUpdatePhase.PERMISSION))
        val granted = runCatching { ApkUpdater.requestInstallPermission(context) }.getOrDefault(false)
        if (!granted && !ApkUpdater.canRequestPackageInstalls(context)) {
            return report(
                AppUpdateProgress(
                    AppUpdatePhase.ERROR,
                    message = strings.get("mobile.settings_updates.permission_denied"),
                ),
            )
        }
    }
    if (isCancelled()) return AppUpdateProgress(AppUpdatePhase.CHECKING)

    // Join a native auto download of the same versionCode (RN waitForNativeDownloadReady).
    if (joinNativeDownload(context, manifest.versionCode, strings, isCancelled, onProgress) ==
        NativeJoin.INSTALLING
    ) {
        return report(
            AppUpdateProgress(
                AppUpdatePhase.INSTALLING,
                message = strings.get("mobile.settings_updates.phase_installing"),
            ),
        )
    }
    if (isCancelled()) return AppUpdateProgress(AppUpdatePhase.CHECKING)

    val store = UpdateStateStore(context)
    val pending = ApkUpdater.pendingApk(context)
    val phase = store.getPhase()
    val readySameVersion = store.getManifest()?.versionCode == manifest.versionCode &&
        (phase == UpdatePhase.READY || phase == UpdatePhase.INSTALL_SCHEDULED) &&
        pending.exists() && pending.length() > 0L
    var installOnly = false
    if (readySameVersion) {
        val sha = withContext(Dispatchers.IO) {
            runCatching { ApkUpdater.sha256File(context, pending.absolutePath) }.getOrNull()
        }
        if (sha != null && sha.equals(manifest.sha256, ignoreCase = true)) {
            installOnly = true
        } else {
            // SHA mismatch: drop native state and refresh the channel manifest once (RN retry).
            withContext(Dispatchers.IO) { runCatching { ApkUpdater.cancelUpdate(context) } }
            runCatching { pending.delete() }
            val fresh = withContext(Dispatchers.IO) {
                runCatching { client.fetchLatestUpdateManifest() }.getOrNull()
            }
            if (fresh != null) {
                manifest = fresh
                if (manifest.versionCode <= installedCode) {
                    return report(
                        AppUpdateProgress(
                            AppUpdatePhase.DONE,
                            message = strings.get("mobile.settings_updates.latest_installed"),
                        ),
                    )
                }
            }
        }
    }

    if (!installOnly) {
        // 2.2 — fresh interactive download + install.
        withContext(Dispatchers.IO) { runCatching { ApkUpdater.cancelUpdate(context) } }
        if (isCancelled()) return AppUpdateProgress(AppUpdatePhase.CHECKING)
        UpdateCoordinator.setUiOwnsPending(true)
        report(AppUpdateProgress(AppUpdatePhase.DOWNLOADING))
        val dest = ApkUpdater.pendingApk(context)
        val download = withContext(Dispatchers.IO) {
            ApkUpdater.downloadFile(
                context = context,
                url = manifest.apkUrl,
                filePath = dest.absolutePath,
                onProgress = { written, total ->
                    if (!isCancelled()) {
                        onProgress(
                            AppUpdateProgress(
                                AppUpdatePhase.DOWNLOADING,
                                fraction = ApkUpdateLogic.downloadFraction(written, total),
                            ),
                        )
                    }
                },
            )
        }
        if (isCancelled()) return AppUpdateProgress(AppUpdatePhase.CHECKING)
        when (download) {
            is ApkDownloadResult.Cancelled -> return AppUpdateProgress(AppUpdatePhase.CHECKING)
            is ApkDownloadResult.Failure -> {
                UpdateCoordinator.setUiOwnsPending(false)
                return report(
                    AppUpdateProgress(
                        AppUpdatePhase.ERROR,
                        message = strings.get("mobile.settings_updates.update_error"),
                    ),
                )
            }
            is ApkDownloadResult.Success -> {
                report(
                    AppUpdateProgress(
                        AppUpdatePhase.VERIFYING,
                        message = strings.get("mobile.settings_updates.phase_verifying"),
                    ),
                )
                val size = dest.length()
                val sha = withContext(Dispatchers.IO) {
                    runCatching { ApkUpdater.sha256File(context, dest.absolutePath) }.getOrNull()
                }
                if (ApkUpdateLogic.isIncompleteDownload(size, manifest) ||
                    sha == null || !sha.equals(manifest.sha256, ignoreCase = true)
                ) {
                    runCatching { dest.delete() }
                    UpdateCoordinator.setUiOwnsPending(false)
                    return report(
                        AppUpdateProgress(
                            AppUpdatePhase.ERROR,
                            message = strings.get("mobile.settings_updates.update_error"),
                        ),
                    )
                }
            }
        }
    }

    if (isCancelled()) return AppUpdateProgress(AppUpdatePhase.CHECKING)
    report(
        AppUpdateProgress(
            AppUpdatePhase.INSTALLING,
            message = strings.get("mobile.settings_updates.phase_installing"),
        ),
    )
    return mapInstallOutcome(installInteractive(context), strings, onProgress)
}

private enum class NativeJoin { NONE, INSTALLING }

private suspend fun joinNativeDownload(
    context: Context,
    versionCode: Int,
    strings: FloraStrings,
    isCancelled: () -> Boolean,
    onProgress: (AppUpdateProgress) -> Unit,
): NativeJoin {
    val state = UpdateCoordinator.getState(context)
    if ((state["versionCode"] as? Int) != versionCode) return NativeJoin.NONE
    val phase = (state["phase"] as? String)?.let { raw ->
        runCatching { UpdatePhase.valueOf(raw) }.getOrNull()
    } ?: UpdatePhase.IDLE
    if (phase == UpdatePhase.INSTALLING) {
        UpdateCoordinator.setUiOwnsPending(true)
        return NativeJoin.INSTALLING
    }
    if (phase != UpdatePhase.DOWNLOADING) return NativeJoin.NONE

    onProgress(AppUpdateProgress(AppUpdatePhase.DOWNLOADING))
    repeat(600) {
        if (isCancelled()) return NativeJoin.NONE
        delay(500)
        val current = UpdateCoordinator.getState(context)
        if ((current["versionCode"] as? Int) != versionCode) return NativeJoin.NONE
        val currentPhase = (current["phase"] as? String)?.let { raw ->
            runCatching { UpdatePhase.valueOf(raw) }.getOrNull()
        } ?: UpdatePhase.IDLE
        when (currentPhase) {
            UpdatePhase.READY, UpdatePhase.INSTALL_SCHEDULED -> return NativeJoin.NONE
            UpdatePhase.INSTALLING -> {
                UpdateCoordinator.setUiOwnsPending(true)
                onProgress(
                    AppUpdateProgress(
                        AppUpdatePhase.INSTALLING,
                        message = strings.get("mobile.settings_updates.phase_installing"),
                    ),
                )
                return NativeJoin.INSTALLING
            }
            UpdatePhase.FAILED, UpdatePhase.IDLE -> return NativeJoin.NONE
            UpdatePhase.DOWNLOADING -> onProgress(AppUpdateProgress(AppUpdatePhase.DOWNLOADING))
        }
    }
    return NativeJoin.NONE
}

private suspend fun installInteractive(context: Context): ApkInstallResult =
    suspendCancellableCoroutine { continuation ->
        ApkUpdater.installApk(
            context = context,
            filePath = ApkUpdater.pendingApk(context).absolutePath,
            allowUserAction = true,
        ) { result ->
            if (continuation.isActive) continuation.resume(result)
        }
    }

private fun mapInstallOutcome(
    result: ApkInstallResult,
    strings: FloraStrings,
    onProgress: (AppUpdateProgress) -> Unit,
): AppUpdateProgress {
    val progress = when (result) {
        is ApkInstallResult.Success -> AppUpdateProgress(
            AppUpdatePhase.DONE,
            message = strings.get("mobile.settings_updates.phase_done"),
        )
        is ApkInstallResult.SystemInstaller -> AppUpdateProgress(
            AppUpdatePhase.INSTALLING,
            message = strings.get("mobile.settings_updates.installing_system_hint"),
        )
        is ApkInstallResult.PendingUserAction -> AppUpdateProgress(
            AppUpdatePhase.INSTALLING,
            message = strings.get("mobile.settings_updates.phase_installing"),
        )
        is ApkInstallResult.Failure -> {
            val permission = result.code == "E_NO_PERMISSION" ||
                result.message.contains("REQUEST_INSTALL", ignoreCase = true)
            AppUpdateProgress(
                AppUpdatePhase.ERROR,
                message = strings.get(
                    if (permission) {
                        "mobile.settings_updates.permission_denied"
                    } else {
                        "mobile.settings_updates.update_error"
                    },
                ),
            )
        }
    }
    onProgress(progress)
    return progress
}
