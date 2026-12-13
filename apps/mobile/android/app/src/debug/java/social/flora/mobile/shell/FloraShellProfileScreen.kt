package social.flora.mobile.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Person
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import social.flora.mobile.R

/** Declared boxes of `design/layout/mobile/profile.json`, in fine cells. */
internal object FloraShellProfileGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val INSET_LEFT = 4
    const val INSET_RIGHT = 4

    const val HEADER_TOP = 22
    const val HEADER_HEIGHT = 28
    const val HEADER_GAP = HEADER_TOP - CONTENT_TOP

    const val HEADING_TOP = 53
    const val HEADING_HEIGHT = 12
    const val HEADING_GAP = HEADING_TOP - (HEADER_TOP + HEADER_HEIGHT)

    const val EMPTY_TOP = 68
    const val EMPTY_HEIGHT = 24
    const val EMPTY_GAP = EMPTY_TOP - (HEADING_TOP + HEADING_HEIGHT)
}

/** Box ids of `design/layout/mobile/profile.json` exposed as Compose test tags. */
internal object FloraShellProfileTags {
    const val HEADER = "header"
    const val HEADING = "heading"
    const val EMPTY = "empty"
}

/**
 * Source own-profile action (`ProfileCardActions variant="own"`): the debug
 * shell has no settings target, so the source edit control stays disabled.
 */
internal const val PROFILE_EDIT_ENABLED = false

/**
 * Debug `profile` (own profile) surface (source:
 * `apps/mobile/app/(tabs)/profile/index.tsx` and
 * `components/profile/profile_card_header.tsx`).
 *
 * The debug shell has no profile data plane, so the source defaults are the
 * honest content: the `Профиль` display-name fallback, zero follower and
 * following counters, the source posts empty text, and the own-profile edit
 * action disabled because there is no settings screen to open. The avatar
 * photo, post list, refresh, status and settings are residual.
 *
 * Geometry is the declared trellis surface `design/layout/mobile/profile.json`:
 * every box is a whole number of fine cells and carries its box id as a test
 * tag, which is exposed to UIAutomator as the resource id.
 */
@Composable
internal fun ProfileScreen(modifier: Modifier) {
    val boxes = FloraShellProfileGrid

    Column(
        modifier = modifier.padding(
            start = FloraShellGrid.cells(boxes.INSET_LEFT),
            end = FloraShellGrid.cells(boxes.INSET_RIGHT),
        ),
    ) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.HEADER_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.HEADER_HEIGHT))
                .testTag(FloraShellProfileTags.HEADER)
                .border(
                    width = 1.dp,
                    color = MaterialTheme.colorScheme.outline,
                    shape = RoundedCornerShape(FloraShellGrid.cells(2)),
                )
                .padding(horizontal = FloraShellGrid.cells(3)),
            contentAlignment = Alignment.CenterStart,
        ) {
            Row(
                horizontalArrangement = Arrangement.spacedBy(FloraShellGrid.cells(3)),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(
                    modifier = Modifier
                        .size(FloraShellGrid.cells(18))
                        .clip(CircleShape)
                        .background(MaterialTheme.colorScheme.onSurface.copy(alpha = 0.12f)),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = Icons.Filled.Person,
                        contentDescription = null,
                        modifier = Modifier.size(FloraShellGrid.cells(7)),
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }

                Column {
                    Text(
                        text = stringResource(R.string.flora_shell_profile_bar_title),
                        style = MaterialTheme.typography.titleLarge,
                    )
                    Spacer(modifier = Modifier.height(FloraShellGrid.cells(1)))
                    Text(
                        text = stringResource(R.string.flora_shell_profile_stats),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.secondary,
                    )
                    Spacer(modifier = Modifier.height(FloraShellGrid.cells(1)))
                    OutlinedButton(
                        onClick = {},
                        enabled = PROFILE_EDIT_ENABLED,
                        contentPadding = PaddingValues(
                            horizontal = FloraShellGrid.cells(2),
                        ),
                    ) {
                        Text(
                            text = stringResource(R.string.flora_shell_profile_edit),
                            maxLines = 2,
                        )
                    }
                }
            }
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.HEADING_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.HEADING_HEIGHT))
                .testTag(FloraShellProfileTags.HEADING),
            contentAlignment = Alignment.TopStart,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_profile_posts),
                style = MaterialTheme.typography.titleMedium,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .testTag(FloraShellProfileTags.EMPTY),
            contentAlignment = Alignment.TopCenter,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_profile_empty),
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = FloraShellGrid.cells(2)),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.secondary,
                textAlign = TextAlign.Center,
            )
        }
    }
}
