package social.flora.mobile.shell.chrome

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * One fixture row of the shell post lists (feed, profile, community). The shell
 * has no feed data plane, so display name, handle, relative time and text are
 * static source-like values; every engagement counter is `0` as in a fresh feed.
 */
internal data class FloraPost(
    val displayName: String,
    val username: String,
    val time: String,
    val text: String,
    val likesCount: Int = 0,
    val commentsCount: Int = 0,
    val repostsCount: Int = 0,
)

/**
 * Source `PostCard` (`components/post_card.tsx`): a 45 dp avatar column and the
 * content column (name and handle band, post text, inert action counts with the
 * time on the right), closed by a full-width 1 dp `overlay(0.06)` hairline.
 * Geometry follows `floraFeedPost` in `apps/mobile/lib/theme.ts`.
 *
 * Media, comment threads and tap handlers are residual: the debug shell has no
 * engagement state, so the counters are static zeroes.
 */
@Composable
internal fun FloraPostCard(post: FloraPost, modifier: Modifier = Modifier) {
    Column(modifier = modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(
                    start = CardRowStart,
                    end = CardRowEnd,
                    top = CardRowTop,
                    bottom = CardRowBottom,
                ),
            horizontalArrangement = Arrangement.spacedBy(CardColumnGap),
            verticalAlignment = Alignment.Top,
        ) {
            FloraAvatar(initials = floraAvatarInitials(post.displayName))
            Column(modifier = Modifier.weight(1f)) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(FloraChrome.Metrics.AVATAR_DP.dp)
                        .padding(top = 5.dp),
                    verticalAlignment = Alignment.Top,
                ) {
                    Row(modifier = Modifier.weight(1f, fill = false)) {
                        Text(
                            text = post.displayName,
                            modifier = Modifier.weight(1f, fill = false),
                            color = FloraChrome.Colors.WhiteTemplate,
                            fontSize = FloraChrome.Type.BODY_SP.sp,
                            fontWeight = FontWeight.Light,
                            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                            lineHeight = CardNicknameLine,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Spacer(modifier = Modifier.width(CardNicknameGap))
                        Text(
                            text = post.username,
                            color = FloraChrome.Colors.Gray,
                            fontSize = FloraChrome.Type.BODY_SP.sp,
                            fontWeight = FontWeight.Light,
                            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                            lineHeight = CardNicknameLine,
                            maxLines = 1,
                        )
                    }
                }
                Text(
                    text = post.text,
                    modifier = Modifier.padding(top = CardBodyTop),
                    color = FloraChrome.Colors.WhiteTemplate,
                    fontSize = FloraChrome.Type.BODY_SP.sp,
                    fontWeight = FontWeight.Light,
                    letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                    lineHeight = CardTextLine,
                )
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(top = CardActionsTop),
                    horizontalArrangement = Arrangement.spacedBy(CardActionGap),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    PostAction(
                        icon = FloraChromeIcons.HeartOutline,
                        count = post.likesCount,
                    )
                    PostAction(
                        icon = FloraChromeIcons.Comment,
                        count = post.commentsCount,
                    )
                    PostAction(
                        icon = FloraChromeIcons.Repost,
                        count = post.repostsCount,
                    )
                    Spacer(modifier = Modifier.weight(1f))
                    Text(
                        text = post.time,
                        color = FloraChrome.Colors.Gray,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.Light,
                        maxLines = 1,
                    )
                }
            }
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(CardHairline)
                .background(FloraChrome.Colors.overlay(CARD_HAIRLINE_ALPHA)),
        )
    }
}

/**
 * Inert action slot of `post_card.tsx`: an 18 dp glyph and the `13 sp` count
 * in the fixed counter slot. Taps do nothing because the shell has no
 * engagement state.
 */
@Composable
private fun PostAction(icon: ImageVector, count: Int) {
    Row(
        modifier = Modifier.width(CardActionIcon + CardActionIconGap + CardActionCountWidth),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = null,
            modifier = Modifier.size(CardActionIcon),
            tint = FloraChrome.Colors.Gray,
        )
        Spacer(modifier = Modifier.width(CardActionIconGap))
        Text(
            text = count.toString(),
            modifier = Modifier.width(CardActionCountWidth),
            style = TextStyle(fontFeatureSettings = "tnum"),
            color = FloraChrome.Colors.Gray,
            fontSize = 13.sp,
            fontWeight = FontWeight.Light,
            maxLines = 1,
        )
    }
}

private val CardRowStart = 15.dp
private val CardRowEnd = 25.dp
private val CardRowTop = 30.dp
private val CardRowBottom = 32.dp
private val CardColumnGap = 20.dp
private val CardNicknameGap = 5.dp
private val CardBodyTop = 5.dp
private val CardNicknameLine = 20.sp
private val CardTextLine = 25.5.sp
private val CardActionsTop = 20.dp
private val CardActionIcon = 18.dp
private val CardActionCountWidth = 40.dp
private val CardActionIconGap = 5.dp
private val CardActionGap = 5.dp
private val CardHairline = 1.dp
private const val CARD_HAIRLINE_ALPHA = 0.06f
