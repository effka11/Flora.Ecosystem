package social.flora.mobile.shell

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

// Flora design tokens: Neutral Black + Cold Silver, chromatic accent only for signal.
private val FloraBackground = Color(0xFF0A0A0A)
private val FloraForeground = Color(0xFFDDE2E8)
private val FloraSecondary = Color(0xFFB3B7BC)
private val FloraSignal = Color(0xFFFF9688)

private val FloraColorScheme = darkColorScheme(
    primary = FloraForeground,
    onPrimary = FloraBackground,
    secondary = FloraSecondary,
    onSecondary = FloraBackground,
    background = FloraBackground,
    onBackground = FloraForeground,
    surface = FloraBackground,
    onSurface = FloraForeground,
    surfaceVariant = FloraBackground,
    onSurfaceVariant = FloraSecondary,
    outline = FloraSecondary,
    error = FloraSignal,
    onError = FloraBackground,
)

@Composable
fun FloraShellTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = FloraColorScheme, content = content)
}
