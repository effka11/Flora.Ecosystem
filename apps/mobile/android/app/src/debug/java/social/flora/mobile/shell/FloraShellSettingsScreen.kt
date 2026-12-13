package social.flora.mobile.shell

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import social.flora.mobile.R

/** Sections of the `settings` hub, in `SETTINGS_SECTIONS` order of `settings/index.tsx`. */
internal enum class FloraSettingsSection(
    val labelRes: Int,
    val descriptionRes: Int,
) {
    Account(
        R.string.flora_shell_settings_account_label,
        R.string.flora_shell_settings_account_description,
    ),
    Privacy(
        R.string.flora_shell_settings_privacy_label,
        R.string.flora_shell_settings_privacy_description,
    ),
    Security(
        R.string.flora_shell_settings_security_label,
        R.string.flora_shell_settings_security_description,
    ),
    Notifications(
        R.string.flora_shell_settings_notifications_label,
        R.string.flora_shell_settings_notifications_description,
    ),
    Updates(
        R.string.flora_shell_settings_updates_label,
        R.string.flora_shell_settings_updates_description,
    ),
    Feed(
        R.string.flora_shell_settings_feed_label,
        R.string.flora_shell_settings_feed_description,
    ),
    Customization(
        R.string.flora_shell_settings_customization_label,
        R.string.flora_shell_settings_customization_description,
    ),
}

/** Declared boxes of `design/layout/mobile/settings.json`, in fine cells. */
internal object FloraShellSettingsGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val INSET_LEFT = 4
    const val INSET_RIGHT = 4

    const val SECTIONS_TOP = 22
    const val SECTIONS_HEIGHT = 131
    const val SECTIONS_GAP = SECTIONS_TOP - CONTENT_TOP

    const val SECTION_HEIGHT = 17
    const val SECTION_GAP = 2

    /** Rows the repeat declaration allows: `floor((131 + 2) / (17 + 2))`. */
    const val SECTION_COUNT = (SECTIONS_HEIGHT + SECTION_GAP) / (SECTION_HEIGHT + SECTION_GAP)
}

/** Box ids of `design/layout/mobile/settings.json` exposed as Compose test tags. */
internal object FloraShellSettingsTags {
    const val SECTIONS = "sections"
    const val SECTION = "section"
}

/**
 * Debug `settings` hub surface (source:
 * `apps/mobile/app/(tabs)/settings/index.tsx`).
 *
 * The debug shell has no settings data plane, so the hub renders the source
 * `SETTINGS_SECTIONS` labels and descriptions verbatim; rows are inert (no
 * press targets), and section editing, save and discard actions are residual.
 *
 * Geometry is the declared trellis surface `design/layout/mobile/settings.json`:
 * the `sections` container repeats the `section` template seven times at the
 * declared row height and gap. Every box carries its box id as a test tag,
 * which is exposed to UIAutomator as the resource id.
 */
@Composable
internal fun SettingsScreen(modifier: Modifier) {
    val boxes = FloraShellSettingsGrid

    Column(
        modifier = modifier.padding(
            start = FloraShellGrid.cells(boxes.INSET_LEFT),
            end = FloraShellGrid.cells(boxes.INSET_RIGHT),
        ),
    ) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.SECTIONS_GAP)))

        Column(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.SECTIONS_HEIGHT))
                .testTag(FloraShellSettingsTags.SECTIONS),
            verticalArrangement = Arrangement.spacedBy(
                FloraShellGrid.cells(boxes.SECTION_GAP),
            ),
        ) {
            FloraSettingsSection.entries.forEach { section ->
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(FloraShellGrid.cells(boxes.SECTION_HEIGHT))
                        .testTag(FloraShellSettingsTags.SECTION),
                    verticalArrangement = Arrangement.Center,
                ) {
                    Text(
                        text = stringResource(section.labelRes),
                        style = MaterialTheme.typography.titleSmall,
                    )
                    Spacer(modifier = Modifier.height(FloraShellGrid.cells(1)))
                    Text(
                        text = stringResource(section.descriptionRes),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.secondary,
                        maxLines = 2,
                    )
                }
            }
        }
    }
}
