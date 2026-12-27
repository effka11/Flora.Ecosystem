package social.flora.mobile.feature.messages

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.mobile.feature.feed.FeedAvatar
import social.flora.mobile.feature.feed.feedProfileInitials
import social.flora.ui.rnTextStyle
import social.flora.ui.rnTrimTrailingTrackingPx

/** RN `ChromeBackIcon`: stroked chevron in a 24 dp viewport (no Ionicon). */
@Composable
internal fun ChromeBackGlyph(color: Color, sizeDp: Int = 24) {
    val density = LocalDensity.current
    val strokePx = with(density) { 1.5.dp.toPx() }
    Canvas(modifier = Modifier.size(sizeDp.dp)) {
        val scale = size.minDimension / 24f
        val path = Path().apply {
            moveTo(15f * scale, 18f * scale)
            lineTo(9f * scale, 12f * scale)
            lineTo(15f * scale, 6f * scale)
        }
        drawPath(
            path = path,
            color = color,
            style = Stroke(width = strokePx, cap = StrokeCap.Round, join = StrokeJoin.Round),
        )
    }
}

/**
 * RN `ChatThreadHeader`: back chevron, 45 dp avatar with initials, peer name
 * and relative presence status, ⋮ menu and the 1 dp divider.
 */
@Composable
internal fun ThreadHeader(
    peer: ThreadPeer,
    statusLabel: String,
    strings: FloraStrings,
    onBack: () -> Unit,
    onMore: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val displayName = threadPeerDisplayName(peer, strings.get("mobile.chat.peer"))
    val initials = remember(displayName, peer.username) {
        feedProfileInitials(displayName, peer.username)
    }
    val nameStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.whiteTemplate,
        letterSpacing = 0.45,
        lineHeight = 20,
    )
    val statusStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.45,
        lineHeight = 20,
    )
    val backLabel = strings.get("mobile.chat.back_to_chats")
    val moreLabel = strings.get("mobile.chat.menu.open")
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .background(palette.bg),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = statusTop + sPx(15).dp)
                .padding(bottom = sPx(15).dp),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(sPx(45).dp)
                    .padding(start = sPx(10).dp, end = sPx(15).dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(
                    modifier = Modifier
                        .size(sPx(30).dp)
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = onBack,
                        )
                        .semantics { contentDescription = backLabel },
                    contentAlignment = Alignment.Center,
                ) {
                    ChromeBackGlyph(color = palette.gray)
                }
                Spacer(Modifier.width(sPx(15).dp))
                Box(modifier = Modifier.size(sPx(45).dp)) {
                    FeedAvatar(initials = initials, avatarSizeDp = sPx(45))
                    MessagesOnlineDot(online = peer.isOnline, identityKey = peer.userUuid)
                }
                Spacer(Modifier.width(sPx(15).dp))
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
                ) {
                    MessagesRowText(
                        text = displayName,
                        style = nameStyle,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier
                            .fillMaxWidth()
                            .rnTrimTrailingTrackingPx(),
                    )
                    MessagesRowText(
                        text = statusLabel,
                        style = statusStyle,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier
                            .fillMaxWidth()
                            .rnTrimTrailingTrackingPx(),
                    )
                }
                Spacer(Modifier.width(sPx(15).dp))
                Box(
                    modifier = Modifier
                        .size(sPx(45).dp)
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = onMore,
                        )
                        .semantics { contentDescription = moreLabel },
                    contentAlignment = Alignment.Center,
                ) {
                    MessagesMoreGlyph(color = palette.gray)
                }
            }
        }
        Box(
            modifier = Modifier
                .align(Alignment.BottomStart)
                .fillMaxWidth()
                .height(1.dp)
                .background(palette.reservePopoverDivider),
        )
    }
}
