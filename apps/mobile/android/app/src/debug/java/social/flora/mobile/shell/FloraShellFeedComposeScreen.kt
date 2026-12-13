package social.flora.mobile.shell

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Face
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import social.flora.mobile.R

/** Source `MAX_POST_CONTENT_LENGTH` in `@flora/client-core/api`. */
internal const val FEED_COMPOSE_MAX_CONTENT_LENGTH: Int = 5000

/**
 * Source `pickRandomComposeBodyPlaceholder()` reduced to a deterministic first
 * entry of `COMPOSE_BODY_PLACEHOLDERS`: the debug shell has no random source.
 */
internal const val FEED_COMPOSE_BODY_PLACEHOLDER: String = "За окном пошел дождь..."

/** Source `clampPostContent`: never lets the editor exceed the wire limit. */
internal fun clampFeedComposeContent(value: String): String =
    value.take(FEED_COMPOSE_MAX_CONTENT_LENGTH)

/**
 * Publish gate of the static composer: source `canPublish` without media, plus
 * the frozen rule that the action is disabled at [FEED_COMPOSE_MAX_CONTENT_LENGTH].
 */
internal fun feedComposeCanPublish(text: String): Boolean =
    text.trim().isNotEmpty() && text.length < FEED_COMPOSE_MAX_CONTENT_LENGTH

/** Local composer state; survives rotation through `rememberSaveable` fields. */
internal data class FeedComposeDraft(
    val text: String = "",
    val publishUnavailable: Boolean = false,
)

/** Source `onChangeText`: clamps the body and hides the previous publish error. */
internal fun feedComposeTextChanged(draft: FeedComposeDraft, value: String): FeedComposeDraft =
    draft.copy(
        text = clampFeedComposeContent(value),
        publishUnavailable = false,
    )

/**
 * Source `onPublish` before any API exists: a publishable body ends in the
 * generic `Не удалось опубликовать` state instead of a request.
 */
internal fun feedComposePublish(draft: FeedComposeDraft): FeedComposeDraft =
    if (feedComposeCanPublish(draft.text)) {
        draft.copy(publishUnavailable = true)
    } else {
        draft
    }

/** Declared boxes of `design/layout/mobile/feed_compose.json`, in fine cells. */
internal object FloraShellFeedComposeGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val INSET_LEFT = 4
    const val INSET_RIGHT = 4

    const val MODE_TAB_TOP = 22
    const val MODE_TAB_HEIGHT = 12
    const val MODE_TAB_GAP = MODE_TAB_TOP - CONTENT_TOP

    const val AUTHOR_TOP = 38
    const val AUTHOR_HEIGHT = 12
    const val AUTHOR_GAP = AUTHOR_TOP - (MODE_TAB_TOP + MODE_TAB_HEIGHT)

    const val BODY_TOP = 54
    const val BODY_HEIGHT = 62
    const val BODY_GAP = BODY_TOP - (AUTHOR_TOP + AUTHOR_HEIGHT)

    const val TOOLBAR_TOP = 120
    const val TOOLBAR_HEIGHT = 12
    const val TOOLBAR_GAP = TOOLBAR_TOP - (BODY_TOP + BODY_HEIGHT)

    const val ERROR_TOP = 136
    const val ERROR_HEIGHT = 10
    const val ERROR_GAP = ERROR_TOP - (TOOLBAR_TOP + TOOLBAR_HEIGHT)
}

private val FeedComposeAttachIcon: ImageVector = ImageVector.Builder(
    name = "FeedComposeAttach",
    defaultWidth = 24.dp,
    defaultHeight = 24.dp,
    viewportWidth = 24f,
    viewportHeight = 24f,
).apply {
    path(
        stroke = SolidColor(Color.Black),
        strokeLineWidth = 1.6f,
        strokeLineCap = StrokeCap.Round,
        strokeLineJoin = StrokeJoin.Round,
    ) {
        moveTo(16.5f, 6.5f)
        lineTo(16.5f, 18f)
        curveTo(16.5f, 20.49f, 14.49f, 22.5f, 12f, 22.5f)
        curveTo(9.51f, 22.5f, 7.5f, 20.49f, 7.5f, 18f)
        lineTo(7.5f, 5f)
        curveTo(7.5f, 3.34f, 8.84f, 2f, 10.5f, 2f)
        curveTo(12.16f, 2f, 13.5f, 3.34f, 13.5f, 5f)
        lineTo(13.5f, 16f)
        curveTo(13.5f, 16.83f, 12.83f, 17.5f, 12f, 17.5f)
        curveTo(11.17f, 17.5f, 10.5f, 16.83f, 10.5f, 16f)
        lineTo(10.5f, 6.5f)
    }
}.build()

private val FeedComposeSaveDraftIcon: ImageVector = ImageVector.Builder(
    name = "FeedComposeSaveDraft",
    defaultWidth = 24.dp,
    defaultHeight = 24.dp,
    viewportWidth = 24f,
    viewportHeight = 24f,
).apply {
    path(
        stroke = SolidColor(Color.Black),
        strokeLineWidth = 1.6f,
        strokeLineCap = StrokeCap.Round,
        strokeLineJoin = StrokeJoin.Round,
    ) {
        moveTo(5f, 3.5f)
        lineTo(15f, 3.5f)
        lineTo(20.5f, 9f)
        lineTo(20.5f, 20.5f)
        lineTo(3.5f, 20.5f)
        lineTo(3.5f, 3.5f)
        close()
        moveTo(7.5f, 3.5f)
        lineTo(7.5f, 9.5f)
        lineTo(16.5f, 9.5f)
        lineTo(16.5f, 3.5f)
        moveTo(8f, 20.5f)
        lineTo(8f, 14f)
        lineTo(16f, 14f)
        lineTo(16f, 20.5f)
    }
}.build()

/**
 * Debug `feed_compose` surface (source: `apps/mobile/app/(tabs)/feed/compose.tsx`,
 * `components/compose/compose_post_card.tsx` and
 * `components/compose/compose_toolbar.tsx`).
 *
 * The static composer keeps the source chrome and strings: one `Профиль` mode
 * tab, the `Вы` author row, a multiline body with the first source placeholder,
 * an inert toolbar and the `Опубликовать` action. The debug shell has no post
 * API before the DPoP token-binding gate, so a publishable body ends in the
 * honest `Не удалось опубликовать` state; drafts, attachment pickers, the emoji
 * panel and the header menu are residual.
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/feed_compose.json`: every box is a whole number of
 * fine cells and carries its box id as a test tag, which is exposed to
 * UIAutomator as the resource id.
 */
@Composable
internal fun FeedComposeScreen(modifier: Modifier) {
    val boxes = FloraShellFeedComposeGrid
    var text by rememberSaveable { mutableStateOf("") }
    var publishUnavailable by rememberSaveable { mutableStateOf(false) }
    val canPublish = feedComposeCanPublish(text)

    fun apply(next: FeedComposeDraft) {
        text = next.text
        publishUnavailable = next.publishUnavailable
    }

    Column(
        modifier = modifier.padding(
            start = FloraShellGrid.cells(boxes.INSET_LEFT),
            end = FloraShellGrid.cells(boxes.INSET_RIGHT),
        ),
    ) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.MODE_TAB_GAP)))

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.MODE_TAB_HEIGHT))
                .testTag("mode_tab"),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .semantics {
                        role = Role.Tab
                        selected = true
                    },
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = stringResource(R.string.flora_shell_feed_compose_mode_profile),
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                    color = MaterialTheme.colorScheme.onSurface,
                    textAlign = TextAlign.Center,
                )
            }
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.AUTHOR_GAP)))

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.AUTHOR_HEIGHT))
                .testTag("author"),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_feed_compose_author),
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.BODY_GAP)))

        OutlinedTextField(
            value = text,
            onValueChange = { value ->
                apply(feedComposeTextChanged(FeedComposeDraft(text, publishUnavailable), value))
            },
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.BODY_HEIGHT))
                .testTag("body"),
            placeholder = {
                Text(stringResource(R.string.flora_shell_feed_compose_body_placeholder))
            },
            textStyle = MaterialTheme.typography.bodyLarge,
            singleLine = false,
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.TOOLBAR_GAP)))

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.TOOLBAR_HEIGHT))
                .testTag("toolbar"),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(FloraShellGrid.cells(1)),
        ) {
            Icon(
                imageVector = FeedComposeAttachIcon,
                contentDescription = stringResource(R.string.flora_shell_feed_compose_attach),
                modifier = Modifier.size(FloraShellGrid.cells(6)),
                tint = MaterialTheme.colorScheme.secondary,
            )
            Icon(
                imageVector = Icons.Filled.Face,
                contentDescription = stringResource(R.string.flora_shell_feed_compose_emoji),
                modifier = Modifier.size(FloraShellGrid.cells(6)),
                tint = MaterialTheme.colorScheme.secondary,
            )
            Spacer(modifier = Modifier.weight(1f))
            Icon(
                imageVector = FeedComposeSaveDraftIcon,
                contentDescription = stringResource(R.string.flora_shell_feed_compose_save_draft),
                modifier = Modifier.size(FloraShellGrid.cells(6)),
                tint = MaterialTheme.colorScheme.secondary,
            )
            Icon(
                imageVector = Icons.Filled.Delete,
                contentDescription = stringResource(R.string.flora_shell_feed_compose_clear),
                modifier = Modifier.size(FloraShellGrid.cells(6)),
                tint = MaterialTheme.colorScheme.secondary,
            )
            Button(
                onClick = {
                    apply(feedComposePublish(FeedComposeDraft(text, publishUnavailable)))
                },
                modifier = Modifier
                    .height(FloraShellGrid.cells(8))
                    .testTag("publish"),
                enabled = canPublish,
                contentPadding = PaddingValues(horizontal = FloraShellGrid.cells(2)),
            ) {
                Text(stringResource(R.string.flora_shell_feed_compose_publish))
            }
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.ERROR_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.ERROR_HEIGHT))
                .testTag("error"),
        ) {
            if (publishUnavailable) {
                Text(
                    text = stringResource(R.string.flora_shell_feed_compose_error_unavailable),
                    modifier = Modifier
                        .fillMaxWidth()
                        .semantics { liveRegion = LiveRegionMode.Polite },
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.error,
                )
            }
        }
    }
}
