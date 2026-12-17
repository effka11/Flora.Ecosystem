package social.flora.mobile.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraAvatar
import social.flora.mobile.shell.chrome.FloraChipStrip
import social.flora.mobile.shell.chrome.FloraChrome
import social.flora.mobile.shell.chrome.FloraComposeIcons
import social.flora.mobile.shell.chrome.floraAvatarInitials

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

/**
 * Source `canSaveDraft` without drafts: the debug shell keeps no saved draft,
 * so a non-blank body is the only gate.
 */
internal fun feedComposeCanSaveDraft(text: String): Boolean = text.trim().isNotEmpty()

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

/** Source `clearAll`: empties the body and dismisses the publish error. */
internal fun feedComposeClear(): FeedComposeDraft = FeedComposeDraft()

/** Declared boxes of `design/layout/mobile/feed_compose.json`, in fine cells. */
internal object FloraShellFeedComposeGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val MODE_TAB_TOP = 18
    const val MODE_TAB_HEIGHT = 7
    const val MODE_TAB_GAP = MODE_TAB_TOP - CONTENT_TOP

    const val AUTHOR_TOP = 28
    const val AUTHOR_HEIGHT = 9
    const val AUTHOR_GAP = AUTHOR_TOP - (MODE_TAB_TOP + MODE_TAB_HEIGHT)

    const val BODY_TOP = 37
    const val BODY_HEIGHT = 60
    const val BODY_GAP = BODY_TOP - (AUTHOR_TOP + AUTHOR_HEIGHT)

    const val ERROR_TOP = 122
    const val ERROR_HEIGHT = 10
    const val ERROR_GAP = ERROR_TOP - (BODY_TOP + BODY_HEIGHT)

    const val TOOLBAR_TOP = 132
    const val TOOLBAR_HEIGHT = 12
    const val TOOLBAR_GAP = TOOLBAR_TOP - (ERROR_TOP + ERROR_HEIGHT)
}

/** Box ids of `design/layout/mobile/feed_compose.json` exposed as Compose test tags. */
internal object FloraShellFeedComposeTags {
    const val MODE_TAB = "mode_tab"
    const val AUTHOR = "author"
    const val BODY = "body"
    const val ERROR = "error"
    const val TOOLBAR = "toolbar"
}

/** Resource keys used by the `feed_compose` surface and its toolbar. */
internal object FloraShellFeedComposeStrings {
    val HEADER_BACK = R.string.flora_shell_feed_compose_back
    val HEADER_MENU = R.string.flora_shell_feed_compose_menu
    val HEADER_TITLE = R.string.flora_shell_feed_compose_bar_title
    val MODE_PROFILE = R.string.flora_shell_feed_compose_mode_profile
    val AUTHOR = R.string.flora_shell_feed_compose_author
    val FIXTURE_HANDLE = R.string.flora_shell_feed_compose_fixture_handle
    val BODY_PLACEHOLDER = R.string.flora_shell_feed_compose_body_placeholder
    val ATTACH = R.string.flora_shell_feed_compose_attach
    val EMOJI = R.string.flora_shell_feed_compose_emoji
    val SAVE_DRAFT = R.string.flora_shell_feed_compose_save_draft
    val CLEAR = R.string.flora_shell_feed_compose_clear
    val PUBLISH = R.string.flora_shell_feed_compose_publish
    val ERROR_UNAVAILABLE = R.string.flora_shell_feed_compose_error_unavailable
}

private val ComposeHorizontalPadding = 15.dp
private val ComposeAvatarGap = 15.dp
private val ComposeNicknameGap = 13.dp
private val ComposeContentInsetRight = 10.dp
private val ComposeNicknameTopPadding = 5.dp
private val ComposeNicknameLineHeight = 20.sp
private val ComposeBodyTopPadding = 5.dp
private const val COMPOSE_INPUT_LINE_HEIGHT_FACTOR = 1.7f
private const val COMPOSE_INPUT_MIN_LINES = 4
private val ComposeInputLineHeight =
    (COMPOSE_INPUT_LINE_HEIGHT_FACTOR * FloraChrome.Type.BODY_SP).sp
private val ComposeInputMinHeight =
    (COMPOSE_INPUT_LINE_HEIGHT_FACTOR * FloraChrome.Type.BODY_SP * COMPOSE_INPUT_MIN_LINES.toFloat()).dp
private val ComposeInputBottomGap = 15.dp
private val ComposeCounterTopPadding = 5.dp
private val ComposeCardBottomPadding = 32.dp
private val ComposeCounterReserve = 16.dp
private val ComposeInputMaxHeight =
    FloraShellGrid.cells(FloraShellFeedComposeGrid.BODY_HEIGHT) -
        ComposeBodyTopPadding -
        ComposeCardBottomPadding -
        ComposeInputBottomGap -
        ComposeCounterTopPadding -
        ComposeCounterReserve
private val ComposeToolbarPadding = 5.dp
private val ComposeToolbarGap = 2.dp
private val ComposeToolbarSlotSize = 44.dp
private val ComposeAttachIconSize = 24.dp
private val ComposeEmojiIconSize = 24.dp
private val ComposeSaveIconSize = 22.dp
private val ComposeClearIconSize = 22.dp
private val ComposePublishMinHeight = 36.dp
private val ComposePublishHorizontalPadding = 14.dp
private val ComposePublishRadius = 10.dp
private val ComposePublishEndMargin = 5.dp
private val ComposePublishTextSize = 14.sp
private val ComposePublishLetterSpacing = 0.4.sp
private const val COMPOSE_DISABLED_ALPHA = 0.4f

private val ComposeInputTextStyle = TextStyle(
    color = FloraChrome.Colors.WhiteTemplate,
    fontSize = FloraChrome.Type.BODY_SP.sp,
    fontWeight = FontWeight.Light,
    letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
    lineHeight = ComposeInputLineHeight,
)

/**
 * Debug `feed_compose` surface (source: `apps/mobile/app/(tabs)/feed/compose.tsx`,
 * `components/compose/compose_post_card.tsx`,
 * `components/compose/compose_toolbar.tsx` and
 * `components/compose/compose_mode_tabs.tsx`).
 *
 * The static composer keeps the source chrome and strings: one `Профиль` mode
 * tab in the shared chip strip, the source post card with the 45 dp avatar,
 * `Вы`/`@username` author row and multiline body with the first source
 * placeholder, the separate error row and the source toolbar with attach/emoji/
 * save-draft/clear slots and the publish pill. The debug shell has no post API
 * before the DPoP token-binding gate, so a publishable body ends in the honest
 * `Не удалось опубликовать` state; drafts, attachment pickers, the emoji panel
 * and the header menu are residual. Attach/emoji/save stay inert; clear resets
 * the local body and error and publish runs the existing publish gate.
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
    val canSaveDraft = feedComposeCanSaveDraft(text)

    fun apply(next: FeedComposeDraft) {
        text = next.text
        publishUnavailable = next.publishUnavailable
    }

    Column(modifier = modifier) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.MODE_TAB_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.MODE_TAB_HEIGHT))
                .testTag(FloraShellFeedComposeTags.MODE_TAB)
                .padding(horizontal = ComposeHorizontalPadding),
        ) {
            FloraChipStrip(
                chips = listOf(stringResource(FloraShellFeedComposeStrings.MODE_PROFILE)),
                selectedIndex = 0,
                onSelect = {},
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.AUTHOR_GAP)))

        ComposePostCard(
            text = text,
            onTextChange = { value ->
                apply(feedComposeTextChanged(FeedComposeDraft(text, publishUnavailable), value))
            },
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.ERROR_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.ERROR_HEIGHT))
                .testTag(FloraShellFeedComposeTags.ERROR)
                .padding(horizontal = ComposeHorizontalPadding),
        ) {
            if (publishUnavailable) {
                Text(
                    text = stringResource(FloraShellFeedComposeStrings.ERROR_UNAVAILABLE),
                    modifier = Modifier
                        .fillMaxWidth()
                        .semantics { liveRegion = LiveRegionMode.Polite },
                    color = FloraChrome.Colors.Signal,
                    fontSize = FloraChrome.Type.BODY_SP.sp,
                    fontWeight = FontWeight.Light,
                )
            }
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.TOOLBAR_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.TOOLBAR_HEIGHT))
                .testTag(FloraShellFeedComposeTags.TOOLBAR),
        ) {
            ComposeToolbar(
                canPublish = canPublish,
                canSaveDraft = canSaveDraft,
                onClear = { apply(feedComposeClear()) },
                onPublish = {
                    apply(feedComposePublish(FeedComposeDraft(text, publishUnavailable)))
                },
            )
        }
    }
}

/**
 * Source `ComposePostCard` without media: the transparent card spans the
 * `author` (9 cells) and `body` (60 cells) boxes, with the `floraFeedPost`
 * metrics of `apps/mobile/lib/theme.ts` (15 dp card padding, 45 dp avatar,
 * 20 dp nickname line, 1.7 line-height body, 12 sp counter).
 */
@Composable
private fun ComposePostCard(
    text: String,
    onTextChange: (String) -> Unit,
) {
    val author = stringResource(FloraShellFeedComposeStrings.AUTHOR)
    val handle = stringResource(FloraShellFeedComposeStrings.FIXTURE_HANDLE)
    val placeholder = stringResource(FloraShellFeedComposeStrings.BODY_PLACEHOLDER)

    Column(modifier = Modifier.fillMaxWidth()) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(FloraShellFeedComposeGrid.AUTHOR_HEIGHT))
                .testTag(FloraShellFeedComposeTags.AUTHOR),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = ComposeHorizontalPadding)
                    .height(FloraShellGrid.cells(FloraShellFeedComposeGrid.AUTHOR_HEIGHT)),
                verticalAlignment = Alignment.Top,
            ) {
                FloraAvatar(initials = floraAvatarInitials(author))
                Column(
                    modifier = Modifier
                        .weight(1f)
                        .padding(start = ComposeAvatarGap),
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(FloraChrome.Metrics.AVATAR_DP.dp)
                            .padding(top = ComposeNicknameTopPadding),
                        verticalAlignment = Alignment.Top,
                    ) {
                        Text(
                            text = author,
                            modifier = Modifier.weight(1f, fill = false),
                            color = FloraChrome.Colors.WhiteTemplate,
                            fontSize = FloraChrome.Type.BODY_SP.sp,
                            fontWeight = FontWeight.Light,
                            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                            lineHeight = ComposeNicknameLineHeight,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Spacer(modifier = Modifier.width(ComposeNicknameGap))
                        Text(
                            text = handle,
                            color = FloraChrome.Colors.Gray,
                            fontSize = FloraChrome.Type.BODY_SP.sp,
                            fontWeight = FontWeight.Light,
                            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                            lineHeight = ComposeNicknameLineHeight,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(FloraShellFeedComposeGrid.BODY_HEIGHT))
                .testTag(FloraShellFeedComposeTags.BODY),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(
                        start = ComposeHorizontalPadding,
                        end = ComposeHorizontalPadding + ComposeContentInsetRight,
                        top = ComposeBodyTopPadding,
                        bottom = ComposeCardBottomPadding,
                    ),
            ) {
                Box(modifier = Modifier.fillMaxWidth()) {
                    BasicTextField(
                        value = text,
                        onValueChange = onTextChange,
                        modifier = Modifier
                            .fillMaxWidth()
                            .heightIn(
                                min = ComposeInputMinHeight,
                                max = ComposeInputMaxHeight,
                            ),
                        textStyle = ComposeInputTextStyle,
                        cursorBrush = SolidColor(FloraChrome.Colors.WhiteTemplate),
                        singleLine = false,
                    )
                    if (text.isEmpty()) {
                        Text(
                            text = placeholder,
                            modifier = Modifier.fillMaxWidth(),
                            color = FloraChrome.Colors.Gray,
                            fontSize = FloraChrome.Type.BODY_SP.sp,
                            fontWeight = FontWeight.Light,
                            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                            lineHeight = ComposeInputLineHeight,
                        )
                    }
                }
                Spacer(modifier = Modifier.height(ComposeInputBottomGap))
                Text(
                    text = "${text.length}/$FEED_COMPOSE_MAX_CONTENT_LENGTH",
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(top = ComposeCounterTopPadding),
                    color = FloraChrome.Colors.Gray,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Light,
                    textAlign = TextAlign.End,
                )
            }
        }
    }
}

/**
 * Source `ComposeToolbar`: a 5 dp padded row of 44 dp slots (attach, emoji,
 * spacer, save draft, clear) and the `overlay(0.14)` publish pill with 10 dp
 * radius and 36 dp min height. Save draft is disabled on a blank body; clear
 * and publish execute the local composer state.
 */
@Composable
private fun ComposeToolbar(
    canPublish: Boolean,
    canSaveDraft: Boolean,
    onClear: () -> Unit,
    onPublish: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = ComposeToolbarPadding, vertical = ComposeToolbarPadding)
            .height(ComposeToolbarSlotSize),
        horizontalArrangement = Arrangement.spacedBy(ComposeToolbarGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ComposeToolbarIcon(
            icon = FloraComposeIcons.Attach,
            contentDescription = stringResource(FloraShellFeedComposeStrings.ATTACH),
            iconSize = ComposeAttachIconSize,
            onClick = {},
        )
        ComposeToolbarIcon(
            icon = FloraComposeIcons.Emoji,
            contentDescription = stringResource(FloraShellFeedComposeStrings.EMOJI),
            iconSize = ComposeEmojiIconSize,
            onClick = {},
        )
        Spacer(modifier = Modifier.weight(1f))
        ComposeToolbarIcon(
            icon = FloraComposeIcons.Save,
            contentDescription = stringResource(FloraShellFeedComposeStrings.SAVE_DRAFT),
            iconSize = ComposeSaveIconSize,
            enabled = canSaveDraft,
            onClick = {},
        )
        ComposeToolbarIcon(
            icon = FloraComposeIcons.Clear,
            contentDescription = stringResource(FloraShellFeedComposeStrings.CLEAR),
            iconSize = ComposeClearIconSize,
            onClick = onClear,
        )
        ComposePublishPill(canPublish = canPublish, onPublish = onPublish)
    }
}

@Composable
private fun ComposeToolbarIcon(
    icon: ImageVector,
    contentDescription: String,
    iconSize: Dp,
    onClick: () -> Unit,
    enabled: Boolean = true,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    val iconAlpha = when {
        !enabled -> COMPOSE_DISABLED_ALPHA
        pressed -> FloraChrome.Motion.PRESSED_ALPHA
        else -> 1f
    }
    Box(
        modifier = Modifier
            .size(ComposeToolbarSlotSize)
            .graphicsLayer { alpha = iconAlpha }
            .clickable(
                enabled = enabled,
                interactionSource = interactionSource,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = contentDescription,
            modifier = Modifier.size(iconSize),
            tint = FloraChrome.Colors.Gray,
        )
    }
}

@Composable
private fun ComposePublishPill(canPublish: Boolean, onPublish: () -> Unit) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    val publishLabel = stringResource(FloraShellFeedComposeStrings.PUBLISH)
    val pillAlpha = when {
        !canPublish -> COMPOSE_DISABLED_ALPHA
        pressed -> FloraChrome.Motion.PRESSED_ALPHA
        else -> 1f
    }
    Box(
        modifier = Modifier
            .padding(end = ComposePublishEndMargin)
            .graphicsLayer { alpha = pillAlpha }
            .heightIn(min = ComposePublishMinHeight)
            .clip(RoundedCornerShape(ComposePublishRadius))
            .background(FloraChrome.Colors.overlay(0.14f))
            .clickable(
                enabled = canPublish,
                interactionSource = interactionSource,
                indication = null,
                role = Role.Button,
                onClick = onPublish,
            )
            .semantics { contentDescription = publishLabel }
            .padding(horizontal = ComposePublishHorizontalPadding),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = publishLabel,
            color = FloraChrome.Colors.WhiteTemplate,
            fontSize = ComposePublishTextSize,
            fontWeight = FontWeight.Normal,
            letterSpacing = ComposePublishLetterSpacing,
        )
    }
}
