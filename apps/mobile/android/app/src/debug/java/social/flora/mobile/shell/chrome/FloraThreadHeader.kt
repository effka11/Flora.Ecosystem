package social.flora.mobile.shell.chrome

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R

/**
 * Source `ChatThreadHeader` (`components/messages/chat_thread_header.tsx`):
 * inside the 17-cell chrome host, the 45 dp header row carries the back slot,
 * the 45 dp avatar with the online dot, the name/status column and the more
 * slot, closed by a 1 dp `#232425` divider.
 *
 * The debug shell has no chat data plane: the peer (`Аврора`) and presence
 * (`В сети`) are the fixed source-like fixture, and the chat menu is inert.
 */
@Composable
internal fun FloraThreadHeader(
    onBack: () -> Unit,
    onMore: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val peerName = stringResource(R.string.flora_shell_messages_thread_peer)
    val peerStatus = stringResource(R.string.flora_shell_messages_thread_online)

    Box(modifier = modifier.fillMaxSize()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .statusBarsPadding()
                .padding(top = 15.dp)
                .padding(horizontal = 15.dp)
                .height(45.dp),
            horizontalArrangement = Arrangement.spacedBy(15.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FloraIconSlot(
                icon = FloraThreadHeaderIcons.Back,
                contentDescription = stringResource(R.string.flora_shell_messages_thread_back),
                onClick = onBack,
                tint = FloraChrome.Colors.Gray,
            )
            Box(modifier = Modifier.size(HeaderAvatarSize)) {
                FloraAvatar(
                    initials = floraAvatarInitials(peerName),
                    size = HeaderAvatarSize,
                )
                Box(
                    modifier = Modifier
                        .align(Alignment.BottomEnd)
                        .size(HeaderOnlineDotSize)
                        .clip(CircleShape)
                        .background(FloraChrome.Colors.WhiteTemplate)
                        .border(HeaderOnlineDotBorder, FloraChrome.Colors.Bg, CircleShape),
                )
            }
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(HeaderInfoGap),
            ) {
                Text(
                    text = peerName,
                    color = FloraChrome.Colors.WhiteTemplate,
                    fontSize = FloraChrome.Type.BODY_SP.sp,
                    fontWeight = FontWeight.Light,
                    letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                    lineHeight = HeaderLineHeight,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = peerStatus,
                    color = FloraChrome.Colors.Gray,
                    fontSize = FloraChrome.Type.BODY_SP.sp,
                    fontWeight = FontWeight.Light,
                    letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                    lineHeight = HeaderLineHeight,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            FloraIconSlot(
                icon = FloraThreadHeaderIcons.More,
                contentDescription = stringResource(R.string.flora_shell_messages_thread_more),
                onClick = onMore,
                tint = FloraChrome.Colors.Gray,
            )
        }
        Box(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .height(FloraChrome.Metrics.HAIRLINE_DP.dp)
                .background(HeaderDividerColor),
        )
    }
}

private val HeaderAvatarSize = FloraChrome.Metrics.AVATAR_DP.dp
private val HeaderOnlineDotSize = 10.dp
private val HeaderOnlineDotBorder = 2.dp
private val HeaderInfoGap = 5.dp
private val HeaderLineHeight = 20.sp
private val HeaderDividerColor = Color(0xFF232425)

/**
 * Local header glyphs: the `ChromeBackIcon` chevron stroke and the thin
 * vertical-dots `ChromeMoreIcon` of `components/chrome/chrome_icons.tsx`.
 */
private object FloraThreadHeaderIcons {

    val Back: ImageVector = ImageVector.Builder(
        "FloraThreadBack",
        24.dp,
        24.dp,
        24f,
        24f,
    ).apply {
        addPath(
            pathData = addPathNodes("M15 18l-6-6 6-6"),
            stroke = SolidColor(Color.Black),
            strokeLineWidth = 1.5f,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
        )
    }.build()

    val More: ImageVector = ImageVector.Builder(
        "FloraThreadMore",
        24.dp,
        24.dp,
        24f,
        24f,
    ).apply {
        addPath(
            pathData = addPathNodes("M10.65 6.5a1.35 1.35 0 1 0 2.7 0a1.35 1.35 0 1 0 -2.7 0z"),
            fill = SolidColor(Color.Black),
        )
        addPath(
            pathData = addPathNodes("M10.65 12a1.35 1.35 0 1 0 2.7 0a1.35 1.35 0 1 0 -2.7 0z"),
            fill = SolidColor(Color.Black),
        )
        addPath(
            pathData = addPathNodes("M10.65 17.5a1.35 1.35 0 1 0 2.7 0a1.35 1.35 0 1 0 -2.7 0z"),
            fill = SolidColor(Color.Black),
        )
    }.build()
}
