package social.flora.mobile.shell

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import social.flora.mobile.R

/** GitHub repository opened by the development pane (`contribute.tsx`). */
internal const val FLORA_CONTRIBUTE_GITHUB_URL = "https://github.com/effka11/Flora.Ecosystem"

/** Boosty page opened by the donations pane (`contribute.tsx`). */
internal const val FLORA_CONTRIBUTE_BOOSTY_URL = "https://boosty.to/flora_studio/donate"

/** Tabs of the `contribute` surface, in strip order. */
internal enum class FloraContributeTab(val labelRes: Int) {
    Development(R.string.flora_shell_contribute_tab_development),
    Donations(R.string.flora_shell_contribute_tab_donations),
}

/** Texts and link of one pane; both panes share the declared box geometry. */
private data class ContributePane(
    val leadRes: Int,
    val noteRes: Int,
    val actionRes: Int,
    val url: String,
)

/**
 * Debug `contribute` surface (source: `apps/mobile/app/(tabs)/contribute.tsx`).
 *
 * Geometry is the declared trellis surface `design/layout/mobile/contribute.json`:
 * every box is a whole number of fine cells and carries its box id as a test
 * tag, which is exposed to UIAutomator as the resource id. Both tabs render the
 * same `lead`/`note`/`action` boxes; the action opens its link through
 * `Intent.ACTION_VIEW`, mirroring `Linking.openURL(url)`.
 */
@Composable
internal fun ContributeScreen(modifier: Modifier) {
    val boxes = FloraShellGrid.Contribute
    var selectedIndex by rememberSaveable { mutableIntStateOf(0) }
    val selected = FloraContributeTab.entries[selectedIndex]
    val pane = when (selected) {
        FloraContributeTab.Development -> ContributePane(
            leadRes = R.string.flora_shell_contribute_development_lead,
            noteRes = R.string.flora_shell_contribute_development_note,
            actionRes = R.string.flora_shell_contribute_development_action,
            url = FLORA_CONTRIBUTE_GITHUB_URL,
        )

        FloraContributeTab.Donations -> ContributePane(
            leadRes = R.string.flora_shell_contribute_donations_lead,
            noteRes = R.string.flora_shell_contribute_donations_note,
            actionRes = R.string.flora_shell_contribute_donations_action,
            url = FLORA_CONTRIBUTE_BOOSTY_URL,
        )
    }
    val context = LocalContext.current

    Column(
        modifier = modifier.padding(
            start = FloraShellGrid.cells(boxes.INSET_LEFT),
            end = FloraShellGrid.cells(boxes.INSET_RIGHT),
        ),
    ) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.TABS_GAP)))

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.TABS_HEIGHT))
                .testTag("tabs"),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FloraContributeTab.entries.forEachIndexed { index, tab ->
                val isSelected = index == selectedIndex
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .selectable(
                            selected = isSelected,
                            role = Role.Tab,
                            onClick = { selectedIndex = index },
                        ),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = stringResource(tab.labelRes),
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = if (isSelected) {
                            FontWeight.SemiBold
                        } else {
                            FontWeight.Normal
                        },
                        color = if (isSelected) {
                            MaterialTheme.colorScheme.onSurface
                        } else {
                            MaterialTheme.colorScheme.secondary
                        },
                    )
                }
            }
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.LEAD_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.LEAD_HEIGHT))
                .testTag("lead"),
            contentAlignment = Alignment.TopStart,
        ) {
            Text(
                text = stringResource(pane.leadRes),
                style = MaterialTheme.typography.bodyLarge,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.NOTE_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.NOTE_HEIGHT))
                .testTag("note"),
            contentAlignment = Alignment.TopStart,
        ) {
            Text(
                text = stringResource(pane.noteRes),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.secondary,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.ACTION_GAP)))

        Button(
            onClick = { openContributeUrl(context, pane.url) },
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.ACTION_HEIGHT))
                .testTag("action"),
        ) {
            Text(stringResource(pane.actionRes))
        }
    }
}

private fun openContributeUrl(context: Context, url: String) {
    val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url))
    try {
        context.startActivity(intent)
    } catch (_: ActivityNotFoundException) {
        // A debug build may run on an image without a browser; stay on the surface.
    }
}
