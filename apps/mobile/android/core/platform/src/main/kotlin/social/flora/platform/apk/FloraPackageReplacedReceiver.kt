package social.flora.platform.apk

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** Cleans leftover pending APK state after the app itself was updated. */
class FloraPackageReplacedReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        UpdateCoordinator.onPackageReplaced(context)
    }
}
