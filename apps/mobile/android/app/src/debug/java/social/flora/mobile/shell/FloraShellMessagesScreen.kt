package social.flora.mobile.shell

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import social.flora.mobile.R

/** Declared boxes of `design/layout/mobile/messages.json`, in fine cells. */
internal object FloraShellMessagesGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val INSET_LEFT = 4
    const val INSET_RIGHT = 4

    const val SEARCH_TOP = 22
    const val SEARCH_HEIGHT = 15
    const val SEARCH_GAP = SEARCH_TOP - CONTENT_TOP

    const val SORT_TOP = 40
    const val SORT_HEIGHT = 12
    const val SORT_GAP = SORT_TOP - (SEARCH_TOP + SEARCH_HEIGHT)

    const val EMPTY_TOP = 55
    const val EMPTY_HEIGHT = 24
    const val EMPTY_GAP = EMPTY_TOP - (SORT_TOP + SORT_HEIGHT)
}

/** Box ids of `design/layout/mobile/messages.json` exposed as Compose test tags. */
internal object FloraShellMessagesTags {
    const val SEARCH = "search"
    const val SORT = "sort"
    const val EMPTY = "empty"
}

/** Visible strings of the `messages` surface, in box order. */
internal object FloraShellMessagesStrings {
    val SEARCH_PLACEHOLDER = R.string.flora_shell_messages_search
    val SORT_LABEL = R.string.flora_shell_messages_sort
    val EMPTY = R.string.flora_shell_messages_empty
}

/**
 * Debug `messages` surface (source: `apps/mobile/app/(tabs)/messages/index.tsx`).
 *
 * The debug shell has no messages data plane, so the source header search
 * placeholder, the default `recent` sort label and the source no-conversations
 * empty text are the honest content. The search field and the sort picker are
 * inert; folders, the conversation list, the thread, archive and the create
 * menu are residual.
 *
 * The `top_bar` box is rendered by the app chrome (title `Сообщения`).
 * Geometry is the declared trellis surface `design/layout/mobile/messages.json`:
 * every box is a whole number of fine cells and carries its box id as a test
 * tag, which is exposed to UIAutomator as the resource id.
 */
@Composable
internal fun MessagesScreen(modifier: Modifier) {
    val boxes = FloraShellMessagesGrid

    Column(
        modifier = modifier.padding(
            start = FloraShellGrid.cells(boxes.INSET_LEFT),
            end = FloraShellGrid.cells(boxes.INSET_RIGHT),
        ),
    ) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.SEARCH_GAP)))

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.SEARCH_HEIGHT))
                .testTag(FloraShellMessagesTags.SEARCH)
                .border(
                    width = 1.dp,
                    color = MaterialTheme.colorScheme.outline,
                    shape = RoundedCornerShape(FloraShellGrid.cells(2)),
                )
                .padding(horizontal = FloraShellGrid.cells(3)),
            horizontalArrangement = Arrangement.spacedBy(FloraShellGrid.cells(3)),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(
                imageVector = Icons.Filled.Search,
                contentDescription = null,
                modifier = Modifier.size(FloraShellGrid.cells(6)),
                tint = MaterialTheme.colorScheme.secondary,
            )
            Text(
                text = stringResource(FloraShellMessagesStrings.SEARCH_PLACEHOLDER),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.secondary,
                maxLines = 1,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.SORT_GAP)))

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.SORT_HEIGHT))
                .testTag(FloraShellMessagesTags.SORT)
                .padding(horizontal = FloraShellGrid.cells(3)),
            horizontalArrangement = Arrangement.spacedBy(FloraShellGrid.cells(2)),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(FloraShellMessagesStrings.SORT_LABEL),
                style = MaterialTheme.typography.titleSmall,
            )
            Icon(
                imageVector = Icons.Filled.KeyboardArrowDown,
                contentDescription = null,
                modifier = Modifier.size(FloraShellGrid.cells(5)),
                tint = MaterialTheme.colorScheme.secondary,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .testTag(FloraShellMessagesTags.EMPTY),
            contentAlignment = Alignment.TopCenter,
        ) {
            Text(
                text = stringResource(FloraShellMessagesStrings.EMPTY),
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
