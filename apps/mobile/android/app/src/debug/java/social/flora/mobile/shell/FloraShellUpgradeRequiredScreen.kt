package social.flora.mobile.shell

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import social.flora.mobile.R

/**
 * Upgrade target of `resolveUpgradeLink` in `apps/mobile/lib/store_links.ts`
 * for the Android debug build: `playStoreBuild` is false, so the link opens the
 * site instead of a store listing.
 */
internal const val FLORA_SOCIAL_URL = "https://flora.social"

/**
 * Debug `upgrade_required` surface (source: `apps/mobile/app/upgrade-required.tsx`).
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/upgrade_required.json`: every box is a whole number of
 * fine cells and carries its box id as a test tag, which is exposed to
 * UIAutomator as the resource id. The link opens [FLORA_SOCIAL_URL] through
 * `Intent.ACTION_VIEW`, mirroring `Linking.openURL(link.url)`.
 */
@Composable
internal fun UpgradeRequiredScreen(modifier: Modifier) {
    val boxes = FloraShellGrid.UpgradeRequired
    val context = LocalContext.current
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
                .testTag("title"),
            contentAlignment = Alignment.CenterStart,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_upgrade_title),
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.Bold,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.TEXT_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.TEXT_HEIGHT))
                .testTag("text"),
            contentAlignment = Alignment.TopStart,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_upgrade_body),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.secondary,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.LINK_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.LINK_HEIGHT))
                .testTag("link")
                .clickable { openFloraSocial(context) },
            contentAlignment = Alignment.CenterStart,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_upgrade_link),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.primary,
                textDecoration = TextDecoration.Underline,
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
