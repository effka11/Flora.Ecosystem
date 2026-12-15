package social.flora.mobile.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraAvatar
import social.flora.mobile.shell.chrome.FloraChrome
import social.flora.mobile.shell.chrome.FloraChromeIcons
import social.flora.mobile.shell.chrome.floraAvatarInitials

/** One fixture message of the `messages_thread` feed (`chat_message_bubble.tsx`). */
internal data class FloraThreadMessage(
    val text: String,
    val time: String,
    val fromMe: Boolean,
)

/**
 * Fixture messages of `apps/mobile/app/(tabs)/messages/[conversationUuid].tsx`:
 * two peer messages and two own messages in source-like order. The texts and
 * the time live in the wave-186 catalog, so the builder takes a text resolver:
 * the screen resolves it with `stringResource`, the pure tests with their map.
 */
internal fun messagesThreadFixtureMessages(text: (Int) -> String): List<FloraThreadMessage> = listOf(
    FloraThreadMessage(
        text = text(R.string.flora_shell_messages_thread_fixture_incoming),
        time = text(R.string.flora_shell_messages_thread_fixture_time),
        fromMe = false,
    ),
    FloraThreadMessage(
        text = text(R.string.flora_shell_messages_thread_fixture_reply),
        time = text(R.string.flora_shell_messages_thread_fixture_time),
        fromMe = true,
    ),
    FloraThreadMessage(
        text = text(R.string.flora_shell_messages_thread_fixture_playlist),
        time = text(R.string.flora_shell_messages_thread_fixture_time),
        fromMe = false,
    ),
    FloraThreadMessage(
        text = text(R.string.flora_shell_messages_thread_fixture_bye),
        time = text(R.string.flora_shell_messages_thread_fixture_time),
        fromMe = true,
    ),
)

/**
 * Source thread empty hint (`listMessageCount > 0 ? null : "Напишите первое
 * сообщение"`): a non-empty list renders bubbles, an empty list renders the
 * source empty text inside the `empty` viewport.
 */
internal fun messagesThreadEmptyMessageRes(messages: List<FloraThreadMessage>): Int? =
    if (messages.isEmpty()) FloraShellMessagesThreadStrings.EMPTY else null

/** Declared boxes of `design/layout/mobile/messages_thread.json`, in fine cells. */
internal object FloraShellMessagesThreadGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val EMPTY_TOP = 18
    const val EMPTY_HEIGHT = 113
    const val EMPTY_GAP = EMPTY_TOP - CONTENT_TOP

    const val COMPOSER_TOP = 131
    const val COMPOSER_HEIGHT = 15

    /** Cells between the message list viewport and the composer. */
    const val COMPOSER_GAP = COMPOSER_TOP - (EMPTY_TOP + EMPTY_HEIGHT)
}

/** Box ids of `design/layout/mobile/messages_thread.json` exposed as Compose test tags. */
internal object FloraShellMessagesThreadTags {
    const val EMPTY = "empty"
    const val COMPOSER = "composer"
}

/** Visible strings of the `messages_thread` surface; the thread header is chrome. */
internal object FloraShellMessagesThreadStrings {
    val EMPTY = R.string.flora_shell_messages_thread_empty
    val COMPOSER = R.string.flora_shell_messages_thread_composer
    val PEER = R.string.flora_shell_messages_thread_peer
    val ONLINE = R.string.flora_shell_messages_thread_online
    val BACK = R.string.flora_shell_messages_thread_back
    val MORE = R.string.flora_shell_messages_thread_more
    val FIXTURE_INCOMING = R.string.flora_shell_messages_thread_fixture_incoming
    val FIXTURE_REPLY = R.string.flora_shell_messages_thread_fixture_reply
    val FIXTURE_PLAYLIST = R.string.flora_shell_messages_thread_fixture_playlist
    val FIXTURE_BYE = R.string.flora_shell_messages_thread_fixture_bye
    val FIXTURE_TIME = R.string.flora_shell_messages_thread_fixture_time
    val COMPOSE_EMOJI = R.string.flora_shell_messages_thread_compose_emoji
    val COMPOSE_ADD = R.string.flora_shell_messages_thread_compose_add
    val COMPOSE_SEND = R.string.flora_shell_messages_thread_compose_send
}

private val ThreadListPadding = 15.dp
private val ThreadBubbleRowGap = 15.dp
private val ThreadBubbleHorizontal = 15.dp
private val ThreadBubbleRadius = 18.dp
private val ThreadBubbleTailRadius = 6.dp
private val ThreadBubblePadding = 15.dp
private const val THREAD_BUBBLE_MAX_WIDTH_RATIO = 0.78f
private val ThreadBubbleTextLine = 25.sp
private val ThreadBubbleTimeFont = 12.sp
private val ThreadBubbleTimeLine = 18.sp
private val ThreadBubbleTimeGap = 5.dp
private val ThreadPeerAvatar = 45.dp
private val ThreadEmptyTop = 45.dp
private val ThreadEmptyHorizontal = 30.dp
private val ThreadEmptyLine = 22.sp
private val ThreadComposerPillHeight = 45.dp
private val ThreadComposerRadius = 12.dp
private val ThreadComposerPadding = 14.dp
private val ThreadComposerLine = 22.sp
private val ThreadComposerIconSlot = 28.dp
private val ThreadComposerActionGap = 10.dp
private val ThreadComposerEmojiIcon = 22.dp
private val ThreadComposerAddIcon = 24.dp
private val ThreadComposerSendIcon = 22.dp
private val ThreadPeerBubbleColor = Color(0xFF232324)

@Composable
private fun messagesThreadFixture(): List<FloraThreadMessage> {
    val text = mapOf(
        R.string.flora_shell_messages_thread_fixture_incoming to
            stringResource(R.string.flora_shell_messages_thread_fixture_incoming),
        R.string.flora_shell_messages_thread_fixture_reply to
            stringResource(R.string.flora_shell_messages_thread_fixture_reply),
        R.string.flora_shell_messages_thread_fixture_playlist to
            stringResource(R.string.flora_shell_messages_thread_fixture_playlist),
        R.string.flora_shell_messages_thread_fixture_bye to
            stringResource(R.string.flora_shell_messages_thread_fixture_bye),
        R.string.flora_shell_messages_thread_fixture_time to
            stringResource(R.string.flora_shell_messages_thread_fixture_time),
    )
    return messagesThreadFixtureMessages { res -> text.getValue(res) }
}

/**
 * Debug `messages_thread` surface (source:
 * `apps/mobile/app/(tabs)/messages/[conversationUuid].tsx`,
 * `components/messages/chat_thread_header.tsx`,
 * `components/messages/chat_message_bubble.tsx` and
 * `components/messages/chat_compose_field.tsx`).
 *
 * The debug shell has no messages data plane: the four fixture bubbles render
 * the source-like thread, the source empty text stays for an empty fixture, and
 * the inert composer pill mirrors the source placeholder and action glyphs.
 * The thread header is rendered by the app chrome; reply quotes, jump-to-latest,
 * voice, real send/emoji/add actions and the chat menu are residual.
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/messages_thread.json`: `top_bar` 0..17 is the chrome
 * host, `empty` 18..130 is the full-width message list viewport and `composer`
 * 131..146 is the composer strip above the navigation inset. Box ids double as
 * test tags, which are exposed to UIAutomator as resource ids.
 */
@Composable
internal fun MessagesThreadScreen(modifier: Modifier) {
    val boxes = FloraShellMessagesThreadGrid
    val messages = messagesThreadFixture()
    val emptyMessageRes = messagesThreadEmptyMessageRes(messages)
    val peerInitials = floraAvatarInitials(
        stringResource(FloraShellMessagesThreadStrings.PEER),
    )

    Column(modifier = modifier) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .testTag(FloraShellMessagesThreadTags.EMPTY),
        ) {
            if (emptyMessageRes != null) {
                ThreadEmptyHint(emptyMessageRes)
            } else {
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(vertical = ThreadListPadding),
                    verticalArrangement = Arrangement.spacedBy(ThreadBubbleRowGap),
                ) {
                    items(items = messages) { message ->
                        ThreadMessageRow(message = message, peerInitials = peerInitials)
                    }
                }
            }
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.COMPOSER_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.COMPOSER_HEIGHT))
                .testTag(FloraShellMessagesThreadTags.COMPOSER)
                .padding(horizontal = ThreadBubbleHorizontal),
            contentAlignment = Alignment.Center,
        ) {
            ThreadComposer()
        }
    }
}

/**
 * One thread row of `chat_message_bubble.tsx`: the 78 % viewport max bubble
 * width capped by the row content (minus the 45 dp peer avatar column and its
 * 15 dp gap), with peer rows starting on the left and own rows ending right.
 */
@Composable
private fun ThreadMessageRow(message: FloraThreadMessage, peerInitials: String) {
    BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
        val rowWidth = maxWidth
        val contentWidth = rowWidth - ThreadBubbleHorizontal * 2
        val peerInset = if (message.fromMe) 0.dp else ThreadPeerAvatar + ThreadBubbleRowGap
        val maxBubbleWidth = minOf(
            rowWidth * THREAD_BUBBLE_MAX_WIDTH_RATIO,
            contentWidth - peerInset,
        ).coerceAtLeast(0.dp)

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = ThreadBubbleHorizontal),
            horizontalArrangement = if (message.fromMe) Arrangement.End else Arrangement.Start,
            verticalAlignment = Alignment.Bottom,
        ) {
            if (!message.fromMe) {
                FloraAvatar(initials = peerInitials, size = ThreadPeerAvatar)
                Spacer(modifier = Modifier.width(ThreadBubbleRowGap))
            }
            ThreadBubble(message = message, maxWidth = maxBubbleWidth)
        }
    }
}

/** Source text bubble: r18, 6 dp tail corner, 15 dp padding, 15/25 text and 12 sp time. */
@Composable
private fun ThreadBubble(message: FloraThreadMessage, maxWidth: Dp) {
    val shape = if (message.fromMe) {
        RoundedCornerShape(
            topStart = ThreadBubbleRadius,
            topEnd = ThreadBubbleRadius,
            bottomEnd = ThreadBubbleTailRadius,
            bottomStart = ThreadBubbleRadius,
        )
    } else {
        RoundedCornerShape(
            topStart = ThreadBubbleRadius,
            topEnd = ThreadBubbleRadius,
            bottomEnd = ThreadBubbleRadius,
            bottomStart = ThreadBubbleTailRadius,
        )
    }
    val background = if (message.fromMe) FloraChrome.Colors.GreenDark else ThreadPeerBubbleColor

    Column(
        modifier = Modifier
            .widthIn(max = maxWidth)
            .background(color = background, shape = shape)
            .padding(ThreadBubblePadding),
    ) {
        Text(
            text = message.text,
            color = FloraChrome.Colors.WhiteTemplate,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            lineHeight = ThreadBubbleTextLine,
        )
        Text(
            text = message.time,
            modifier = Modifier
                .align(Alignment.End)
                .padding(top = ThreadBubbleTimeGap),
            color = FloraChrome.Colors.Gray,
            fontSize = ThreadBubbleTimeFont,
            fontWeight = FontWeight.Light,
            lineHeight = ThreadBubbleTimeLine,
            maxLines = 1,
        )
    }
}

/** Source `emptyText`: gray 15/300/0.45, centered, `marginTop 45`. */
@Composable
private fun ThreadEmptyHint(messageRes: Int) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(top = ThreadEmptyTop),
    ) {
        Text(
            text = stringResource(messageRes),
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = ThreadEmptyHorizontal),
            color = FloraChrome.Colors.Gray,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            lineHeight = ThreadEmptyLine,
            textAlign = TextAlign.Center,
        )
    }
}

/**
 * Inert composer pill of `chat_compose_field.tsx`: 45 dp high, r12, 1 dp
 * `greenDark` border, 14 dp horizontal padding, placeholder and the emoji/add/
 * send glyph slots (28 dp each). The text field, keyboard, emoji panel, picker
 * and send/voice actions are residual in the debug shell.
 */
@Composable
private fun ThreadComposer() {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .height(ThreadComposerPillHeight)
            .border(
                width = 1.dp,
                color = FloraChrome.Colors.GreenDark,
                shape = RoundedCornerShape(ThreadComposerRadius),
            )
            .padding(horizontal = ThreadComposerPadding),
        horizontalArrangement = Arrangement.spacedBy(ThreadComposerActionGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = stringResource(FloraShellMessagesThreadStrings.COMPOSER),
            modifier = Modifier.weight(1f),
            color = FloraChrome.Colors.Gray,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            lineHeight = ThreadComposerLine,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        ThreadComposerIcon(
            icon = FloraThreadComposerIcons.Emoji,
            contentDescription = stringResource(FloraShellMessagesThreadStrings.COMPOSE_EMOJI),
            tint = FloraChrome.Colors.WhiteTemplate,
            iconSize = ThreadComposerEmojiIcon,
        )
        ThreadComposerIcon(
            icon = FloraChromeIcons.Add,
            contentDescription = stringResource(FloraShellMessagesThreadStrings.COMPOSE_ADD),
            tint = FloraChrome.Colors.Gray,
            iconSize = ThreadComposerAddIcon,
        )
        ThreadComposerIcon(
            icon = FloraThreadComposerIcons.Send,
            contentDescription = stringResource(FloraShellMessagesThreadStrings.COMPOSE_SEND),
            tint = FloraChrome.Colors.Gray,
            iconSize = ThreadComposerSendIcon,
        )
    }
}

@Composable
private fun ThreadComposerIcon(
    icon: ImageVector,
    contentDescription: String,
    tint: Color,
    iconSize: Dp,
) {
    Box(
        modifier = Modifier.size(ThreadComposerIconSlot),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = contentDescription,
            modifier = Modifier.size(iconSize),
            tint = tint,
        )
    }
}

/**
 * Local composer glyphs approximating the Ionicons `happy-outline` and `send`
 * of `chat_compose_field.tsx` on a 24 viewport; the add glyph reuses the shared
 * chrome plus.
 */
private object FloraThreadComposerIcons {

    val Emoji: ImageVector = outlined(
        "FloraThreadComposeEmoji",
        "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18z",
        "M9 10h.01",
        "M15 10h.01",
        "M8.5 14.5c.9 1.2 2 2 3.5 2s2.6-.8 3.5-2",
    )

    val Send: ImageVector = outlined(
        "FloraThreadComposeSend",
        "M22 2L11 13",
        "M22 2l-7 20-4-9-9-4 20-7z",
    )

    private fun outlined(name: String, vararg pathData: String): ImageVector {
        val builder = ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f)
        pathData.forEach { data ->
            builder.addPath(
                pathData = addPathNodes(data),
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 2f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            )
        }
        return builder.build()
    }
}
