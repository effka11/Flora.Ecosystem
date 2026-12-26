package social.flora.mobile.feature.communities

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.design.LocalFloraGrid
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.format
import social.flora.mobile.feature.feed.FeedAvatar
import social.flora.mobile.feature.feed.feedCommunityInitials
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle
import social.flora.ui.rnTrimTrailingTrackingPx

/** RN `AVATAR_NUDGE_X` = `(39 - 38) * grid - sPx(8) + gridFine * 2`. */
private const val COMMUNITY_AVATAR_NUDGE_X_DP: Float = 17f

/** RN `TEXT_NUDGE_X` = `gridFine * 2`. */
private const val COMMUNITY_TEXT_NUDGE_X_DP: Float = 10f

/** RN `CommunityCardHeader` (`components/communities/community_card_header.tsx`). */
@Composable
internal fun CommunityCardHeader(
    community: CommunityItem,
    memberCount: Int,
    loading: Boolean,
    membershipBusy: Boolean,
    membershipError: String?,
    isOwner: Boolean,
    isMember: Boolean,
    strings: FloraStrings,
    onComposePress: (() -> Unit)?,
    onSettingsPress: (() -> Unit)?,
    onSubscribePress: (() -> Unit)?,
    onUnsubscribePress: (() -> Unit)?,
    onShowMembers: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val grid = sPx(15).dp
    val gridFine = sPx(5).dp
    val coverHeight = sPx(105).dp
    val avatarOuter = sPx(106).dp
    val avatarInner = sPx(98)
    val initials = remember(community.name) { feedCommunityInitials(community.name) }
    val nameStyle = rnTextStyle(
        fontSize = 20,
        weight = FontWeight.Light,
        color = palette.whiteTemplate,
        letterSpacing = 0.6,
    )
    val statsStyle = rnTextStyle(
        fontSize = 14,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.42,
    )

    Column(modifier = Modifier.fillMaxWidth()) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = grid, bottom = grid),
        ) {
            Box(
                modifier = Modifier
                    .align(Alignment.TopStart)
                    .fillMaxWidth()
                    .padding(start = grid, end = grid)
                    .height(coverHeight)
                    .clip(RoundedCornerShape(sPx(12).dp))
                    .background(palette.accentDark),
            )
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = grid, end = grid, top = coverHeight - grid * 3, bottom = grid),
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(sPx(98).dp),
                ) {
                    Box(
                        modifier = Modifier
                            .offset(x = COMMUNITY_AVATAR_NUDGE_X_DP.dp, y = (-sPx(4)).dp)
                            .size(avatarOuter)
                            .clip(CircleShape)
                            .background(palette.bg)
                            .padding(sPx(4).dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        FeedAvatar(initials = initials, avatarSizeDp = avatarInner)
                    }
                }
                Spacer(Modifier.height(gridFine))
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(start = COMMUNITY_TEXT_NUDGE_X_DP.dp, top = gridFine)
                        .heightIn(min = sPx(28).dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(gridFine * 2),
                ) {
                    if (loading) {
                        CircularProgressIndicator(
                            color = palette.greenLight,
                            strokeWidth = 2.dp,
                            modifier = Modifier.size(sPx(20).dp),
                        )
                    } else {
                        Text(
                            text = community.name.ifEmpty { community.slug },
                            modifier = Modifier
                                .weight(1f, fill = false)
                                .rnTrimTrailingTrackingPx(),
                            style = nameStyle,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    if (community.isPrivate == true) {
                        Box(
                            modifier = Modifier
                                .border(1.dp, palette.overlay(0.35f), RoundedCornerShape(gridFine))
                                .padding(horizontal = gridFine * 2, vertical = sPx(2).dp),
                        ) {
                            Text(
                                text = strings.get("mobile.communities.private_badge"),
                                style = rnTextStyle(
                                    fontSize = 12,
                                    weight = FontWeight.Light,
                                    color = palette.greenLight,
                                ),
                                maxLines = 1,
                            )
                        }
                    }
                }
                val membersLabel = formatCommunityMembers(memberCount, strings)
                val countLabel = formatCommunityMemberCount(memberCount)
                val suffix = if (membersLabel.startsWith(countLabel)) {
                    membersLabel.removePrefix(countLabel)
                } else {
                    ""
                }
                Box(
                    modifier = Modifier
                        .padding(start = COMMUNITY_TEXT_NUDGE_X_DP.dp, top = gridFine + sPx(2).dp)
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = onShowMembers,
                        )
                        .semantics {
                            contentDescription = strings.get("mobile.communities.show_members")
                        },
                ) {
                    Text(
                        text = buildAnnotatedString {
                            if (suffix.isNotEmpty()) {
                                withStyle(
                                    SpanStyle(
                                        color = palette.whiteTemplate,
                                        fontWeight = FontWeight.Normal,
                                    ),
                                ) {
                                    append(countLabel)
                                }
                                append(suffix)
                            } else {
                                append(membersLabel)
                            }
                        },
                        style = statsStyle,
                        maxLines = 1,
                    )
                }
                CommunityCardActions(
                    isOwner = isOwner,
                    isMember = isMember,
                    membershipBusy = membershipBusy,
                    membershipError = membershipError,
                    strings = strings,
                    onComposePress = onComposePress,
                    onSettingsPress = onSettingsPress,
                    onSubscribePress = onSubscribePress,
                    onUnsubscribePress = onUnsubscribePress,
                )
            }
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(1.dp)
                .background(palette.overlay(0.08f)),
        )
    }
}

/** RN `CommunityCardActions` (`components/communities/community_card_actions.tsx`). */
@Composable
private fun CommunityCardActions(
    isOwner: Boolean,
    isMember: Boolean,
    membershipBusy: Boolean,
    membershipError: String?,
    strings: FloraStrings,
    onComposePress: (() -> Unit)?,
    onSettingsPress: (() -> Unit)?,
    onSubscribePress: (() -> Unit)?,
    onUnsubscribePress: (() -> Unit)?,
) {
    val palette = LocalFloraPalette.current
    val grid = sPx(15).dp
    val gridFine = sPx(5).dp
    val errorStyle = rnTextStyle(
        fontSize = 13,
        weight = FontWeight.Light,
        color = palette.error,
    )
    when {
        isOwner -> {
            if (onComposePress == null && onSettingsPress == null && membershipError == null) return
            Column(
                modifier = Modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(gridFine),
            ) {
                if (membershipError != null) {
                    Text(
                        text = membershipError,
                        modifier = Modifier.padding(start = gridFine * 2, top = gridFine),
                        style = errorStyle,
                    )
                }
                Row(
                    modifier = Modifier.padding(start = gridFine * 2, top = grid),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(grid),
                ) {
                    if (onComposePress != null) {
                        CommunityActionButton(
                            label = strings.get("mobile.communities.action.compose_post"),
                            onClick = onComposePress,
                        )
                    }
                    if (onSettingsPress != null) {
                        CommunityActionButton(
                            label = strings.get("mobile.communities.action.settings_short"),
                            onClick = onSettingsPress,
                        )
                    }
                }
            }
        }

        isMember -> {
            if (onUnsubscribePress == null) return
            Column(
                modifier = Modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(gridFine),
            ) {
                if (membershipError != null) {
                    Text(
                        text = membershipError,
                        modifier = Modifier.padding(start = gridFine * 2, top = gridFine),
                        style = errorStyle,
                    )
                }
                Row(
                    modifier = Modifier.padding(start = gridFine * 2, top = grid),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(grid),
                ) {
                    CommunityActionButton(
                        label = strings.get(
                            if (membershipBusy) {
                                "mobile.communities.action.unsubscribing"
                            } else {
                                "mobile.common.unfollow"
                            },
                        ),
                        onClick = onUnsubscribePress,
                        enabled = !membershipBusy,
                        alpha = if (membershipBusy) 0.6f else 1f,
                    )
                }
            }
        }

        else -> {
            if (onSubscribePress == null) return
            Column(
                modifier = Modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(gridFine),
            ) {
                if (membershipError != null) {
                    Text(
                        text = membershipError,
                        modifier = Modifier.padding(start = gridFine * 2, top = gridFine),
                        style = errorStyle,
                    )
                }
                Row(
                    modifier = Modifier.padding(start = gridFine * 2, top = grid),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(grid),
                ) {
                    CommunityActionButton(
                        label = strings.get(
                            if (membershipBusy) {
                                "mobile.communities.action.subscribing"
                            } else {
                                "mobile.common.follow"
                            },
                        ),
                        onClick = onSubscribePress,
                        enabled = !membershipBusy,
                        alpha = if (membershipBusy) 0.6f else 1f,
                    )
                }
            }
        }
    }
}

/** RN community action button: 40 dp min height, 20 dp sides, 1 dp overlay(0.4) border, 10 dp radius. */
@Composable
private fun CommunityActionButton(
    label: String,
    onClick: () -> Unit,
    enabled: Boolean = true,
    alpha: Float = 1f,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val shape = RoundedCornerShape(sPx(10).dp)
    val textShiftPx = with(density) { (-1f / 3f).dp.toPx() }
    Box(
        modifier = Modifier
            .height(sPx(40).dp)
            .graphicsLayer { this.alpha = alpha }
            .clip(shape)
            .background(if (pressed) palette.overlay(0.1f) else Color.Transparent)
            .border(1.dp, palette.overlay(0.4f), shape)
            .clickable(
                enabled = enabled,
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = sPx(20).dp + 1.dp, vertical = 1.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            modifier = Modifier
                .graphicsLayer { translationY = textShiftPx }
                .rnTrimTrailingTrackingPx(),
            style = rnTextStyle(
                fontSize = 15,
                weight = FontWeight.Light,
                color = palette.greenLight,
                letterSpacing = 0.45,
            ),
            maxLines = 1,
        )
    }
}

/** RN `CommunityCardHeader` members modal (placeholder list copy). */
@Composable
internal fun CommunityMembersModal(
    strings: FloraStrings,
    onDismiss: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val grid = sPx(15).dp
    BackHandler { onDismiss() }
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color.Black.copy(alpha = 0.65f))
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = onDismiss,
            )
            .padding(grid * 2),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .widthIn(max = sPx(560).dp)
                .clip(RoundedCornerShape(grid))
                .background(palette.surface)
                .border(1.dp, palette.overlay(0.12f), RoundedCornerShape(grid))
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {},
                ),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = grid, vertical = grid),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = strings.get("mobile.communities.members_title"),
                    modifier = Modifier.rnTrimTrailingTrackingPx(),
                    style = rnTextStyle(
                        fontSize = 18,
                        weight = FontWeight.Light,
                        color = palette.whiteTemplate,
                    ),
                    maxLines = 1,
                )
                Box(
                    modifier = Modifier
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = onDismiss,
                        )
                        .semantics { contentDescription = strings.get("mobile.common.close") },
                    contentAlignment = Alignment.Center,
                ) {
                    Ionicon(name = "close", size = sPx(22).sp, color = palette.gray)
                }
            }
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(1.dp)
                    .background(palette.overlay(0.08f)),
            )
            Text(
                text = strings.get("mobile.communities.members_placeholder"),
                modifier = Modifier.padding(horizontal = grid, vertical = grid * 2),
                style = rnTextStyle(
                    fontSize = 14,
                    weight = FontWeight.Light,
                    color = palette.gray,
                    letterSpacing = 0.42,
                ),
            )
        }
    }
}
