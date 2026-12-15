package social.flora.mobile.shell

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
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
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraChrome

/**
 * Target of `resolveUpgradeLink` in `apps/mobile/lib/store_links.ts`
 * for the Android debug build: `playStoreBuild` is false, so the link opens the
 * site instead of a store listing.
 */
internal const val FLORA_SOCIAL_URL = "https://flora.social"

/**
 * Source metrics of `apps/mobile/app/upgrade-required.tsx` (`styles` in that
 * file). Colors map through `lib/flora_theme_runtime.ts` for the dark palette:
 * `text` and `accent` (`greenLight`) are `whiteTemplate` (#dde2e8), `textMuted`
 * is `gray` (#979a9e).
 */
internal object FloraShellUpgradeRequiredSpec {
    /** `styles.root`: `padding: sPx(24)`, `justifyContent: center`, `gap: sPx(12)`. */
    val CONTAINER_PADDING = 24.dp
    val BLOCK_GAP = 12.dp

    /** `styles.title`: `color: text`, `fontSize: kegl(22)`, `fontWeight: '700'`. */
    val TITLE_COLOR = FloraChrome.Colors.WhiteTemplate
    const val TITLE_SIZE_SP = 22f
    const val TITLE_LINE_HEIGHT_SP = 26f

    /** `styles.text`: `color: textMuted`, `fontSize: kegl(15)`, `lineHeight: sPx(22)`. */
    val BODY_COLOR = FloraChrome.Colors.Gray
    const val BODY_SIZE_SP = 15f
    const val BODY_LINE_HEIGHT_SP = 22f

    /** `styles.link`: `color: accent`, `fontSize: kegl(14)`, `marginTop: sPx(12)`. */
    val LINK_COLOR = FloraChrome.Colors.WhiteTemplate
    const val LINK_SIZE_SP = 14f
    const val LINK_LINE_HEIGHT_SP = 17f
    val LINK_MARGIN_TOP = 12.dp

    /** Source `Text onPress` dims the label without a Material ripple. */
    const val LINK_PRESS_ALPHA = FloraChrome.Motion.PRESSED_ALPHA

    /** No source text style underlines its label. */
    val TEXT_DECORATION = TextDecoration.None
}

/** Box ids of `design/layout/mobile/upgrade_required.json` exposed as Compose test tags. */
internal object FloraShellUpgradeRequiredTags {
    const val TITLE = "title"
    const val TEXT = "text"
    const val LINK = "link"
}

/**
 * Debug `upgrade_required` surface (source: `apps/mobile/app/upgrade-required.tsx`).
 *
 * The source header title `Обновление` lives in the app chrome (`titleFor`); the
 * screen renders the source 22 sp bold title on `whiteTemplate`, the 15 sp /
 * 22 sp `gray` body and the `accent` (#dde2e8) 14 sp link without underline,
 * dimming it to the 0.72 press alpha. The link opens [FLORA_SOCIAL_URL] through
 * `Intent.ACTION_VIEW`, mirroring `Linking.openURL(link.url)` for the debug
 * Android `upgradeStoreLink()` result `Открыть flora.social`.
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/upgrade_required.json`: every box is a whole number of
 * fine cells and carries its box id as a test tag, which is exposed to
 * UIAutomator as the resource id. The frozen boxes mirror the source centred
 * block: 5-cell side insets (25 dp) stand in for the 24 dp root padding, the
 * declared 3-cell gaps (15 dp) for the 12 dp flex gaps, and the stack 285..495
 * is centred on the 390 dp frame midpoint.
 */
@Composable
internal fun UpgradeRequiredScreen(modifier: Modifier) {
    val boxes = FloraShellGrid.UpgradeRequired
    val context = LocalContext.current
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
                .testTag(FloraShellUpgradeRequiredTags.TITLE),
            contentAlignment = Alignment.CenterStart,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_upgrade_title),
                color = FloraShellUpgradeRequiredSpec.TITLE_COLOR,
                fontSize = FloraShellUpgradeRequiredSpec.TITLE_SIZE_SP.sp,
                fontWeight = FontWeight.Bold,
                lineHeight = FloraShellUpgradeRequiredSpec.TITLE_LINE_HEIGHT_SP.sp,
                letterSpacing = 0.sp,
                textDecoration = FloraShellUpgradeRequiredSpec.TEXT_DECORATION,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.TEXT_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.TEXT_HEIGHT))
                .testTag(FloraShellUpgradeRequiredTags.TEXT),
            contentAlignment = Alignment.TopStart,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_upgrade_body),
                color = FloraShellUpgradeRequiredSpec.BODY_COLOR,
                fontSize = FloraShellUpgradeRequiredSpec.BODY_SIZE_SP.sp,
                fontWeight = FontWeight.Normal,
                lineHeight = FloraShellUpgradeRequiredSpec.BODY_LINE_HEIGHT_SP.sp,
                letterSpacing = 0.sp,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.LINK_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.LINK_HEIGHT))
                .testTag(FloraShellUpgradeRequiredTags.LINK)
                .graphicsLayer {
                    alpha = if (pressed) {
                        FloraShellUpgradeRequiredSpec.LINK_PRESS_ALPHA
                    } else {
                        1f
                    }
                }
                .clickable(
                    interactionSource = interactionSource,
                    indication = null,
                    onClick = { openFloraSocial(context) },
                ),
            contentAlignment = Alignment.CenterStart,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_upgrade_link),
                color = FloraShellUpgradeRequiredSpec.LINK_COLOR,
                fontSize = FloraShellUpgradeRequiredSpec.LINK_SIZE_SP.sp,
                fontWeight = FontWeight.Normal,
                lineHeight = FloraShellUpgradeRequiredSpec.LINK_LINE_HEIGHT_SP.sp,
                letterSpacing = 0.sp,
                textDecoration = FloraShellUpgradeRequiredSpec.TEXT_DECORATION,
            )
        }
    }
}

private fun openFloraSocial(context: Context) {
    val intent = Intent(Intent.ACTION_VIEW, Uri.parse(FLORA_SOCIAL_URL))
    try {
        context.startActivity(intent)
    } catch (_: ActivityNotFoundException) {
        // A debug build may run on an image without a browser; stay on the surface.
    }
}
