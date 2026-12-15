package social.flora.mobile.shell

import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraChrome

/**
 * Source metrics of `apps/mobile/app/+not-found.tsx` (`styles` in that file and
 * the themed `Text` of `components/themed.tsx`). The link colour is the source
 * literal `#2e78b7`, not a palette token.
 */
internal object FloraShellNotFoundSpec {
    /** `styles.title`: `fontSize: kegl(20)`, `fontWeight: 'bold'`, dark `text` (whiteTemplate). */
    const val TITLE_SIZE_SP = 20f
    const val TITLE_LINE_HEIGHT_SP = 24f
    val TITLE_COLOR = FloraChrome.Colors.WhiteTemplate

    /** `styles.linkText`: `fontSize: kegl(14)`, literal `#2e78b7`. */
    const val LINK_SIZE_SP = 14f
    const val LINK_LINE_HEIGHT_SP = 17f
    val LINK_COLOR = Color(0xFF2E78B7)

    /** `styles.container`: `padding: sPx(20)`. */
    val CONTAINER_PADDING = 20.dp

    /** `styles.link`: `marginTop: floraSpacing.grid`, `paddingVertical: floraSpacing.grid`. */
    val LINK_MARGIN_TOP = 15.dp
    val LINK_PADDING_VERTICAL = 15.dp

    /** Source `Link` dims the label on press without a Material ripple. */
    const val LINK_PRESS_ALPHA = FloraChrome.Motion.PRESSED_ALPHA

    /** Neither source text style underlines its label. */
    val TEXT_DECORATION = TextDecoration.None
}

/** Box ids of `design/layout/mobile/not_found.json` exposed as Compose test tags. */
internal object FloraShellNotFoundTags {
    const val TITLE = "title"
    const val LINK = "link"
}

/**
 * Debug `not_found` surface (source: `apps/mobile/app/+not-found.tsx`).
 *
 * The source header title `Oops!` lives in the app chrome (`titleFor`); the
 * screen renders the source title-styled text, the source link label in the
 * literal `#2e78b7` colour and no underline, with the 0.72 press alpha. The
 * link keeps the existing [onHome] callback, mirroring `Link href="/"` in the
 * Expo screen.
 *
 * Geometry is the declared trellis surface `design/layout/mobile/not_found.json`:
 * every box is a whole number of fine cells and carries its box id as a test
 * tag, which is exposed to UIAutomator as the resource id. The 20 dp source
 * container padding is the declared 4-cell side inset; the link's 15 dp
 * marginTop is absorbed by the frozen 20 dp gap between the declared boxes,
 * and its 15 dp vertical padding fits inside the 50 dp link box.
 */
@Composable
internal fun NotFoundScreen(modifier: Modifier, onHome: () -> Unit) {
    val boxes = FloraShellGrid.NotFound
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Column(
        modifier = modifier.padding(
            start = FloraShellGrid.cells(boxes.INSET_LEFT),
            end = FloraShellGrid.cells(boxes.INSET_RIGHT),
        ),
    ) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.TITLE_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.TITLE_HEIGHT))
                .testTag(FloraShellNotFoundTags.TITLE),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_not_found_title),
                color = FloraShellNotFoundSpec.TITLE_COLOR,
                fontSize = FloraShellNotFoundSpec.TITLE_SIZE_SP.sp,
                fontWeight = FontWeight.Bold,
                lineHeight = FloraShellNotFoundSpec.TITLE_LINE_HEIGHT_SP.sp,
                letterSpacing = 0.sp,
                textAlign = TextAlign.Center,
                textDecoration = FloraShellNotFoundSpec.TEXT_DECORATION,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.LINK_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.LINK_HEIGHT))
                .testTag(FloraShellNotFoundTags.LINK)
                .graphicsLayer {
                    alpha = if (pressed) FloraShellNotFoundSpec.LINK_PRESS_ALPHA else 1f
                }
                .clickable(
                    interactionSource = interactionSource,
                    indication = null,
                    onClick = onHome,
                )
                .padding(vertical = FloraShellNotFoundSpec.LINK_PADDING_VERTICAL),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_not_found_home),
                color = FloraShellNotFoundSpec.LINK_COLOR,
                fontSize = FloraShellNotFoundSpec.LINK_SIZE_SP.sp,
                fontWeight = FontWeight.Normal,
                lineHeight = FloraShellNotFoundSpec.LINK_LINE_HEIGHT_SP.sp,
                letterSpacing = 0.sp,
                textAlign = TextAlign.Center,
                textDecoration = FloraShellNotFoundSpec.TEXT_DECORATION,
            )
        }
    }
}
