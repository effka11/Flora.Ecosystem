package social.flora.mobile.shell

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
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

/** Declared boxes of `design/layout/mobile/messages_thread.json`, in fine cells. */
internal object FloraShellMessagesThreadGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val INSET_LEFT = 4
    const val INSET_RIGHT = 4

    const val EMPTY_TOP = 68
    const val EMPTY_HEIGHT = 24
    const val EMPTY_GAP = EMPTY_TOP - CONTENT_TOP

    const val COMPOSER_TOP = 131
    const val COMPOSER_HEIGHT = 15

    /** Cells between the empty state and the composer. */
    const val COMPOSER_GAP = COMPOSER_TOP - (EMPTY_TOP + EMPTY_HEIGHT)
}

/** Box ids of `design/layout/mobile/messages_thread.json` exposed as Compose test tags. */
internal object FloraShellMessagesThreadTags {
    const val EMPTY = "empty"
    const val COMPOSER = "composer"
}

/** Visible strings of the `messages_thread` surface; the `top_bar` title is chrome. */
internal object FloraShellMessagesThreadStrings {
    val EMPTY = R.string.flora_shell_messages_thread_empty
    val COMPOSER = R.string.flora_shell_messages_thread_composer
}

/**
 * Debug `messages_thread` surface (source:
 * `apps/mobile/app/(tabs)/messages/[conversationUuid].tsx` and
 * `components/messages/chat_thread_header.tsx`).
 *
 * The debug shell has no messages data plane, so the source empty state text
 * and the inert composer placeholder are the honest content: the thread feed,
 * the send action and the chat menu are residual. The `top_bar` box is rendered
 * by the app chrome (title `Пользователь`, the source display-name fallback).
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/messages_thread.json`: every box is a whole number of
 * fine cells and carries its box id as a test tag, which is exposed to
 * UIAutomator as the resource id. The empty box is inset through its wrapper so
 * the tagged box keeps the declared 4-cell left and right edges, and the
 * composer keeps a 2-cell gap to the content bottom above the navigation bar.
 */
@Composable
internal fun MessagesThreadScreen(modifier: Modifier) {
    val boxes = FloraShellMessagesThreadGrid

    Column(modifier = modifier) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .padding(horizontal = FloraShellGrid.cells(boxes.INSET_LEFT)),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .testTag(FloraShellMessagesThreadTags.EMPTY),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = stringResource(FloraShellMessagesThreadStrings.EMPTY),
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = FloraShellGrid.cells(2)),
                    style = MaterialTheme.typography.bodyLarge,
                    color = MaterialTheme.colorScheme.secondary,
                    textAlign = TextAlign.Center,
                )
            }
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.COMPOSER_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.COMPOSER_HEIGHT))
                .testTag(FloraShellMessagesThreadTags.COMPOSER)
                .border(
                    width = 1.dp,
                    color = MaterialTheme.colorScheme.outline,
                    shape = RoundedCornerShape(FloraShellGrid.cells(2)),
                )
                .padding(horizontal = FloraShellGrid.cells(3)),
            contentAlignment = Alignment.CenterStart,
        ) {
            Text(
                text = stringResource(FloraShellMessagesThreadStrings.COMPOSER),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.secondary,
                maxLines = 1,
            )
        }
    }
}
