package social.flora.mobile.shell

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import social.flora.mobile.R

/** Target of the «Назад» action: the shell Welcome, mirroring `router.back()`. */
internal val COMMUNITY_SETTINGS_BACK_TARGET: FloraShellScreen = FloraShellScreen.Welcome

/** Declared boxes of `design/layout/mobile/community_settings.json`, in fine cells. */
internal object FloraShellCommunitySettingsGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val INSET_LEFT = 4
    const val INSET_RIGHT = 4

    const val MESSAGE_TOP = 64
    const val MESSAGE_HEIGHT = 12
    const val MESSAGE_GAP = MESSAGE_TOP - CONTENT_TOP

    const val BACK_TOP = 80
    const val BACK_HEIGHT = 12
    const val BACK_GAP = BACK_TOP - (MESSAGE_TOP + MESSAGE_HEIGHT)
}

/**
 * Debug `community_settings` surface (source:
 * `apps/mobile/app/community-settings/[slug].tsx`).
 *
 * The debug shell has no community session, so the source access-denied state
 * of a viewer that is not the Owner is the honest content: the message and the
 * «Назад» action. The settings form, avatar upload, save and delete are
 * residual. The action returns to the shell Welcome through [onBack].
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/community_settings.json`: every box is a whole number
 * of fine cells and carries its box id as a test tag, which is exposed to
 * UIAutomator as the resource id.
 */
@Composable
internal fun CommunitySettingsScreen(modifier: Modifier, onBack: () -> Unit) {
    val boxes = FloraShellCommunitySettingsGrid
    Column(
        modifier = modifier.padding(
            start = FloraShellGrid.cells(boxes.INSET_LEFT),
            end = FloraShellGrid.cells(boxes.INSET_RIGHT),
        ),
    ) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.MESSAGE_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.MESSAGE_HEIGHT))
                .testTag("message"),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_community_settings_access_denied),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.error,
                textAlign = TextAlign.Center,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.BACK_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.BACK_HEIGHT))
                .testTag("back"),
            contentAlignment = Alignment.Center,
        ) {
            OutlinedButton(onClick = onBack) {
                Text(stringResource(R.string.flora_shell_community_settings_back))
            }
        }
    }
}
