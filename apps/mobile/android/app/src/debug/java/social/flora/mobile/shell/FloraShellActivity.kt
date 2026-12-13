package social.flora.mobile.shell

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/**
 * Debug-only host for the native Compose shell (P7-3 M1).
 *
 * The React Native `MainActivity` remains the default launcher until W9d; this
 * activity is reachable from adb or the `flora://native-shell` deep link and is
 * registered only in the debug manifest.
 *
 * The debug-only [FLORA_SHELL_SCREEN_EXTRA] extra starts the shell on a fixed
 * screen (`not_found`, `upgrade_required`, `signin`, `register`, `contribute`,
 * `complete_profile`) so trellis measurements are deterministic; without it the
 * shell opens its Welcome screen. `am start`
 * reuses the running activity and delivers a new intent, so [onNewIntent]
 * applies the requested screen as well; an intent without the extra keeps the
 * current screen.
 */
class FloraShellActivity : ComponentActivity() {
    private var screen by mutableStateOf(FloraShellScreen.Welcome)

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        screen = floraShellScreenFromExtra(intent?.getStringExtra(FLORA_SHELL_SCREEN_EXTRA))
        setContent {
            FloraShellTheme {
                FloraShellApp(screen = screen, onScreenChange = { screen = it })
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        val extra = intent.getStringExtra(FLORA_SHELL_SCREEN_EXTRA) ?: return
        screen = floraShellScreenFromExtra(extra)
    }
}
