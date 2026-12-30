package social.flora.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import social.flora.design.FloraGrid
import social.flora.design.LocalFloraGrid
import social.flora.design.LocalFloraPalette

/**
 * Full-screen root of a native Flora surface: computes the live [FloraGrid]
 * from the window constraints, paints the token background and exposes the
 * shell root test tag.
 */
@Composable
fun FloraScreenRoot(
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    FloraShellSurface(modifier = modifier, content = content)
}

/**
 * Shell surface container: full-size token background, `testTagsAsResourceId`
 * and the `shell_root` test tag required by the measurement harness.
 */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun FloraShellSurface(
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    BoxWithConstraints(
        modifier = modifier
            .fillMaxSize()
            .background(LocalFloraPalette.current.bg)
            .semantics { testTagsAsResourceId = true }
            .testTag("shell_root"),
    ) {
        val grid = remember(maxWidth, maxHeight) { FloraGrid.forWindow(maxWidth, maxHeight) }
        CompositionLocalProvider(LocalFloraGrid provides grid) {
            // Reads the constraints from the root box itself so the frame covers
            // the whole window while surface boxes anchor to their declared edges.
            content()
        }
    }
}
