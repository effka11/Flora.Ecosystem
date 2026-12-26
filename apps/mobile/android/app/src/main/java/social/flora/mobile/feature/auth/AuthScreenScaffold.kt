package social.flora.mobile.feature.auth

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraSurfaceScaffold

/**
 * Shared auth surface scaffold. Auth visuals use the RN flexbox layout of the
 * `auth_*` components inside a full-frame overlay; the declared Trellis boxes
 * stay measurable as anchors above the visual layer.
 */
@Composable
fun AuthScreenScaffold(
    surface: FloraSurface,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    FloraSurfaceScaffold(surface = surface, modifier = modifier, content = content)
}
