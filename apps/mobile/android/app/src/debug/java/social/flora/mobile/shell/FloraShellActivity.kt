package social.flora.mobile.shell

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge

/**
 * Debug-only host for the native Compose shell (P7-3 M1).
 *
 * The React Native `MainActivity` remains the default launcher until W9d; this
 * activity is reachable from adb or the `flora://native-shell` deep link and is
 * registered only in the debug manifest.
 */
class FloraShellActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        setContent {
            FloraShellTheme {
                FloraShellApp()
            }
        }
    }
}
