package social.flora.mobile.shell

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.launch
import social.flora.ffi.FloraSessionState
import social.flora.mobile.BuildConfig
import social.flora.mobile.app.FloraRootApp
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.push.FloraPushNotifications
import social.flora.mobile.push.FloraPushRuntime
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface

/**
 * Host activity of the native Compose shell and the app's launcher since P7.
 *
 * [FLORA_SHELL_SCREEN_EXTRA] accepts any of the 30 surface ids and bypasses
 * the session gate for deterministic measurements; an absent extra keeps the
 * normal session gate and an unknown value lands on `not_found`.
 *
 * All `flora_shell_*` extras are debug-build only: release builds ignore them
 * (they cannot force a surface, fixture, theme or deep-link fallback).
 *
 * Inbound links (`intent.data` or [FLORA_SHELL_DEEPLINK_EXTRA]) are validated
 * through [resolveValidShellDeepLink]; invalid or foreign links are rejected
 * without navigation. When a debug fixture is requested the resolved route is
 * seeded as the forced route so deep-link captures stay deterministic.
 */
class FloraShellActivity : ComponentActivity() {
    private var forcedRoute by mutableStateOf<FloraRoute?>(null)
    private var fixture by mutableStateOf(FloraShellFixture.None)
    private lateinit var runtime: FloraRuntime
    private var notificationPermissionRequested = false

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        FloraPushRuntime.attach(applicationContext)
        runtime = FloraRuntime.application(applicationContext)
        val shellIntent = intent
        fixture = FloraShellFixture.fromExtra(
            floraShellDebugExtra(
                shellIntent?.getStringExtra(FLORA_SHELL_FIXTURE_EXTRA),
                BuildConfig.DEBUG,
            ),
        )
        applyThemeOverride(shellIntent)
        val restored = savedInstanceState != null && restoreInstanceState(savedInstanceState)
        if (!restored) {
            forcedRoute = floraShellRouteFromExtra(
                floraShellDebugExtra(
                    shellIntent?.getStringExtra(FLORA_SHELL_SCREEN_EXTRA),
                    BuildConfig.DEBUG,
                ),
            )
            if (forcedRoute == null) {
                applyDeepLink(intent)
            }
        }
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                if (forcedRoute != null) {
                    forcedRoute = null
                    return
                }
                if (runtime.navigator.back()) {
                    return
                }
                isEnabled = false
                onBackPressedDispatcher.onBackPressed()
            }
        })
        setContent {
            FloraRootApp(
                runtime = runtime,
                forcedRoute = forcedRoute,
                fixture = fixture,
            )
        }
        // Session-driven push sync: request notification permission once after
        // login, then register / refresh the FCM token (RN provider equivalent).
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                runtime.sessionStore.state.collect { state ->
                    if (state is FloraSessionState.Authenticated) {
                        if (!FloraPushNotifications.notificationsAllowed(applicationContext) &&
                            !notificationPermissionRequested
                        ) {
                            notificationPermissionRequested = true
                            FloraPushNotifications.requestPermission(this@FloraShellActivity)
                        }
                        runtime.requestPushTokenSync()
                        runtime.requestUpdateCatchUp()
                    }
                }
            }
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        if (::runtime.isInitialized) {
            outState.putBundle(
                STATE_NAV,
                Bundle().apply {
                    runtime.navigator.save().forEach { (key, value) -> putString(key, value) }
                },
            )
        }
        forcedRoute?.let { route ->
            outState.putString(STATE_FORCED_SURFACE, route.surface.id)
            outState.putBundle(
                STATE_FORCED_PARAMS,
                Bundle().apply { route.params.forEach { (key, value) -> putString(key, value) } },
            )
        }
    }

    override fun onStart() {
        super.onStart()
        FloraPushRuntime.setAppForeground(applicationContext, true)
        FloraPushNotifications.ensureChannels(
            applicationContext,
            FloraPushRuntime.pushCopy(applicationContext),
        )
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<String>,
        grantResults: IntArray,
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == FloraPushNotifications.PERMISSION_REQUEST_CODE) {
            runtime.requestPushTokenSync()
        }
    }

    override fun onStop() {
        FloraPushRuntime.setAppForeground(applicationContext, false)
        super.onStop()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        fixture = FloraShellFixture.fromExtra(
            floraShellDebugExtra(
                intent.getStringExtra(FLORA_SHELL_FIXTURE_EXTRA),
                BuildConfig.DEBUG,
            ),
        )
        applyThemeOverride(intent)
        val extra = floraShellDebugExtra(
            intent.getStringExtra(FLORA_SHELL_SCREEN_EXTRA),
            BuildConfig.DEBUG,
        )
        if (extra != null) {
            forcedRoute = floraShellRouteFromExtra(extra)
            return
        }
        applyDeepLink(intent)
    }

    private fun restoreInstanceState(state: Bundle): Boolean {
        var restored = false
        state.getBundle(STATE_NAV)?.let { saved ->
            val snapshot = LinkedHashMap<String, String>()
            for (key in saved.keySet()) {
                saved.getString(key)?.let { snapshot[key] = it }
            }
            if (snapshot.isNotEmpty()) {
                runtime.navigator.restore(snapshot)
                restored = true
            }
        }
        val surfaceId = state.getString(STATE_FORCED_SURFACE)
        if (surfaceId != null) {
            val surface = FloraSurface.fromId(surfaceId) ?: FloraSurface.NOT_FOUND
            val params = LinkedHashMap<String, String>()
            state.getBundle(STATE_FORCED_PARAMS)?.let { saved ->
                for (key in saved.keySet()) {
                    saved.getString(key)?.let { params[key] = it }
                }
            }
            forcedRoute = FloraRoute(surface, params)
            restored = true
        }
        return restored
    }

    private fun applyThemeOverride(shellIntent: Intent?) {
        floraShellThemeOverride(
            floraShellDebugExtra(
                shellIntent?.getStringExtra(FLORA_SHELL_THEME_EXTRA),
                BuildConfig.DEBUG,
            ),
        )?.let(runtime::setTheme)
    }

    private fun applyDeepLink(intent: Intent?) {
        val raw = floraShellDeepLinkRaw(
            intentData = intent?.data?.toString(),
            extra = floraShellDebugExtra(
                intent?.getStringExtra(FLORA_SHELL_DEEPLINK_EXTRA),
                BuildConfig.DEBUG,
            ),
        )
        val route = resolveValidShellDeepLink(raw, BuildConfig.DEBUG) ?: return
        if (fixture != FloraShellFixture.None) {
            forcedRoute = route
            return
        }
        forcedRoute = null
        runtime.navigator.navigate(route)
    }

    private companion object {
        const val STATE_NAV = "flora_shell_nav_state"
        const val STATE_FORCED_SURFACE = "flora_shell_forced_surface"
        const val STATE_FORCED_PARAMS = "flora_shell_forced_params"
    }
}
