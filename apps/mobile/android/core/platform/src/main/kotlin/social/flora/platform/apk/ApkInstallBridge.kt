package social.flora.platform.apk

import android.content.Intent
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference

sealed interface ApkInstallResult {
    data class Success(val message: String?) : ApkInstallResult
    data class PendingUserAction(val message: String?) : ApkInstallResult
    data class SystemInstaller(val message: String?) : ApkInstallResult
    data class Failure(val code: String, val message: String) : ApkInstallResult
}

/**
 * Non-Expo replacement of the module's pending install promise: one interactive
 * install may await the PackageInstaller callback delivered to
 * [FloraApkInstallReceiver].
 */
internal object ApkInstallBridge {
    private val pending = AtomicReference<((ApkInstallResult) -> Unit)?>(null)
    private val allowUserAction = AtomicBoolean(false)

    fun hasPending(): Boolean = pending.get() != null

    fun begin(allowUser: Boolean, callback: (ApkInstallResult) -> Unit): Boolean {
        if (!pending.compareAndSet(null, callback)) return false
        allowUserAction.set(allowUser)
        return true
    }

    fun clear() {
        pending.set(null)
        allowUserAction.set(false)
    }

    @Synchronized
    fun complete(status: String, message: String?, confirmIntent: Intent?) {
        val allowUser = allowUserAction.get()
        when (status) {
            "success" -> {
                val callback = pending.getAndSet(null) ?: return
                allowUserAction.set(false)
                callback(ApkInstallResult.Success(message ?: "ok"))
            }
            "pending_user_action" -> {
                val callback = pending.get() ?: return
                if (!allowUser) {
                    if (pending.compareAndSet(callback, null)) {
                        allowUserAction.set(false)
                        UpdateCoordinator.setUiOwnsPending(false)
                        callback(
                            ApkInstallResult.Failure(
                                "E_USER_ACTION_REQUIRED",
                                message ?: "Install requires user action",
                            ),
                        )
                    }
                    return
                }
                // Confirm UI is started by UpdateCoordinator; keep waiting for final status.
                if (confirmIntent == null && pending.compareAndSet(callback, null)) {
                    allowUserAction.set(false)
                    UpdateCoordinator.setUiOwnsPending(false)
                    callback(ApkInstallResult.Failure("E_CONFIRM", "Missing confirm intent"))
                }
            }
            "system_installer" -> {
                val callback = pending.getAndSet(null) ?: return
                allowUserAction.set(false)
                callback(ApkInstallResult.SystemInstaller(message ?: "System installer opened"))
            }
            else -> {
                val callback = pending.getAndSet(null) ?: return
                allowUserAction.set(false)
                UpdateCoordinator.setUiOwnsPending(false)
                callback(ApkInstallResult.Failure("E_INSTALL_FAILED", message ?: status))
            }
        }
    }
}
