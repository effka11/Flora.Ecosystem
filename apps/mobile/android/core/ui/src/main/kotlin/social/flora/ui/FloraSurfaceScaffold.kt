package social.flora.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import social.flora.design.TrellisAnchors
import social.flora.design.TrellisFrame
import social.flora.navigation.FloraSurface

/**
 * Shared surface scaffold: full-window `shell_root` with RN visuals composed
 * first and the declared Trellis box anchors drawn above them so every box id
 * stays visible to the conformance harness and UIAutomator.
 */
@Composable
fun FloraSurfaceScaffold(
    surface: FloraSurface,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    FloraScreenRoot(modifier) {
        TrellisFrame(surface = surface.id, modifier = Modifier.fillMaxSize()) {
            Box(modifier = Modifier.fillMaxSize()) {
                content()
            }
            TrellisAnchors(surface = surface.id)
        }
    }
}
