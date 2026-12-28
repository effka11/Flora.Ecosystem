package social.flora.mobile.app

import android.content.Context
import androidx.core.content.edit
import social.flora.platform.apk.ApkChannelClient
import social.flora.platform.apk.UpdateCoordinator
import social.flora.platform.apk.UpdateStateStore

/**
 * Minimal foreground catch-up (port of RN `runAppUpdateCatchUp`): when the
 * background auto-update opt-in is on and silent install is possible, fetch the
 * channel manifest (15 min throttle) and hand a newer build to the coordinator.
 * The inbox `app_update` path stays inbox-only like RN.
 */
object FloraApkUpdateSync {
    const val CATCH_UP_THROTTLE_MS = 15 * 60 * 1000L
    private const val PREFS = "flora_apk_update_sync"
    private const val KEY_CATCH_UP_AT = "catchUpAt"

    fun runCatchUp(context: Context, force: Boolean = false) {
        val app = context.applicationContext ?: context
        if (!UpdateStateStore(app).isAutoUpdateEnabled()) return
        if (!UpdateCoordinator.canAutoInstall(app)) return
        val prefs = app.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val now = System.currentTimeMillis()
        val last = prefs.getLong(KEY_CATCH_UP_AT, 0L)
        if (!force && now - last < CATCH_UP_THROTTLE_MS) return
        prefs.edit { putLong(KEY_CATCH_UP_AT, now) }
        val manifest = runCatching {
            ApkChannelClient.android(app).fetchLatestUpdateManifest()
        }.getOrNull() ?: return
        val installed = UpdateCoordinator.installedVersionCode(app)
        if (manifest.versionCode <= installed) return
        runCatching { UpdateCoordinator.startAuto(app, manifest, showTray = false) }
    }
}
