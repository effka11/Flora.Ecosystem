package social.flora.mobile.feature.profile

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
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
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import social.flora.design.FloraEasing
import social.flora.design.FloraMotion
import social.flora.design.LocalFloraGrid
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.mobile.feature.feed.FeedAvatar
import social.flora.mobile.feature.feed.feedProfileInitials
import social.flora.ui.Ionicon
import social.flora.ui.LocalFloraReduceMotion
import social.flora.ui.rnTextStyle
import social.flora.ui.rnTrimTrailingTrackingPx
import social.flora.ui.shouldSkipFloraMotion

/** Action variant of the profile header (RN `actionVariant`). */
internal enum class ProfileActionVariant { OWN, OTHER, NONE }

/** RN `rgba(250, 250, 250, 0.12)` details button border. */
private val DetailsBorderColor = Color(0xFFFAFAFA).copy(alpha = 0.12f)

/** RN `rgba(250, 250, 250, 0.7)` details glyph color. */
private val DetailsIconColor = Color(0xFFFAFAFA).copy(alpha = 0.7f)

/** RN `rgba(221, 226, 232, 0.3)` pressed details border. */
private val DetailsPressedBorderColor = Color(0xFFDDE2E8).copy(alpha = 0.3f)

/** RN `ProfileCardHeader` (`components/profile/profile_card_header.tsx`). */
@Composable
internal fun ProfileHeader(
    profile: PublicProfile,
    strings: FloraStrings,
    actionVariant: ProfileActionVariant,
    isFollowing: Boolean,
    followBusy: Boolean,
    onEditProfile: () -> Unit,
    onWrite: () -> Unit,
    onToggleFollow: () -> Unit,
    onDetailsClick: () -> Unit,
    onAvatarClick: (() -> Unit)?,
) {
    val palette = LocalFloraPalette.current
    val scale = LocalFloraGrid.current.s
    val grid = sPx(15).dp
    val gridFine = sPx(5).dp
    val coverHeight = profileCoverHeightDp(scale).dp
    val avatarOuter = profileAvatarOuterDp(scale).dp
    val avatarInner = profileAvatarInnerDp(scale).dp
    val detailsSize = gridFine * 8

    val initials = remember(profile.displayName, profile.username) {
        feedProfileInitials(profile.displayName, profile.username)
    }
    val nameStyle = rnTextStyle(
        fontSize = 20,
        weight = FontWeight.Light,
        color = palette.whiteTemplate,
        letterSpacing = 0.6,
    )
    val handleStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.45,
    )
    val statsStyle = rnTextStyle(
        fontSize = 14,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.42,
    )

    Box(modifier = Modifier.fillMaxWidth()) {
        // RN `cover`: absolute inside root padding, inset by one grid, drawn behind.
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = grid, end = grid, top = grid)
                .height(coverHeight)
                .clip(RoundedCornerShape(sPx(12).dp))
                .background(palette.accentDark),
        )
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = grid),
        ) {
            // RN `info.marginTop = coverHeight - grid * 3`.
            Spacer(Modifier.height(coverHeight - grid * 3))
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = grid, end = detailsSize + grid * 2, bottom = grid),
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(avatarOuter),
                ) {
                    ProfileAvatar(
                        initials = initials,
                        isOnline = profileShouldShowOnlineDot(
                            isOwn = actionVariant == ProfileActionVariant.OWN,
                            isOnline = profile.isOnline,
                        ),
                        identityKey = profile.userUuid.ifEmpty { profile.username },
                        outerDp = avatarOuter,
                        innerDp = avatarInner,
                        onAvatarClick = onAvatarClick,
                        avatarLabel = strings.get("mobile.profile.avatar_open"),
                        modifier = Modifier.offset(x = gridFine * 2 + grid - sPx(8).dp, y = (-sPx(4)).dp),
                    )
                }
                Spacer(Modifier.height(gridFine))
                Spacer(Modifier.height(gridFine))
                Row(
                    modifier = Modifier.padding(start = gridFine * 2),
                    horizontalArrangement = Arrangement.spacedBy(grid),
                ) {
                    Text(
                        text = profile.displayName.ifEmpty {
                            profile.username.ifEmpty { strings.get("mobile.profile.title") }
                        },
                        modifier = Modifier
                            .alignByBaseline()
                            .rnTrimTrailingTrackingPx(),
                        style = nameStyle,
                        maxLines = 1,
                    )
                    Text(
                        text = "@${profile.username.ifEmpty { "username" }}",
                        modifier = Modifier
                            .alignByBaseline()
                            .rnTrimTrailingTrackingPx(),
                        style = handleStyle,
                        maxLines = 1,
                    )
                }
                Text(
                    text = profileStatsLabel(profile.followersCount, profile.followingCount, strings),
                    modifier = Modifier.padding(start = gridFine * 2, top = gridFine + sPx(2).dp),
                    style = statsStyle,
                    maxLines = 1,
                )
                when (actionVariant) {
                    ProfileActionVariant.OWN -> {
                        Spacer(Modifier.height(grid))
                        ProfileTextButton(
                            label = strings.get("mobile.profile.edit"),
                            description = strings.get("mobile.profile.edit"),
                            onClick = onEditProfile,
                            modifier = Modifier.padding(start = gridFine * 2),
                        )
                    }

                    ProfileActionVariant.OTHER -> {
                        ProfileOtherActions(
                            canWrite = profile.canMessageByMe,
                            isFollowing = isFollowing,
                            followBusy = followBusy,
                            strings = strings,
                            onWrite = onWrite,
                            onToggleFollow = onToggleFollow,
                            modifier = Modifier.padding(start = gridFine * 2, top = grid),
                        )
                    }

                    ProfileActionVariant.NONE -> Unit
                }
            }
            // RN root paddingBottom (grid) plus the 1 dp status stripe border.
            Spacer(Modifier.height(grid))
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(1.dp)
                    .background(palette.overlay(0.08f)),
            )
        }
        // RN `detailsBtnWrap`: absolute right 2*grid, bottom grid inside info
        // (which ends grid above the root bottom padding, plus the 1 dp border).
        Box(
            modifier = Modifier
                .align(Alignment.BottomEnd)
                .padding(end = grid * 2, bottom = grid * 2 + 1.dp),
        ) {
            ProfileDetailsButton(
                label = strings.get("mobile.profile.details_open"),
                onClick = onDetailsClick,
            )
        }
    }
}

/** RN `OnlineStatusDot` resting opacity and scale of the profile badge. */
internal data class ProfileOnlineDotValues(
    val opacity: Float,
    val scale: Float,
)

internal const val PROFILE_ONLINE_DOT_SCALE_FROM: Float = 0.55f

internal fun profileOnlineDotValues(online: Boolean): ProfileOnlineDotValues =
    if (online) {
        ProfileOnlineDotValues(opacity = 1f, scale = 1f)
    } else {
        ProfileOnlineDotValues(opacity = 0f, scale = PROFILE_ONLINE_DOT_SCALE_FROM)
    }

/** RN `OnlineStatusDot`: identity switch and reduce motion snap to the new state. */
internal fun profileOnlineDotShouldSnap(identityChanged: Boolean, reduceMotion: Boolean?): Boolean =
    identityChanged || shouldSkipFloraMotion(reduceMotion)

@Composable
private fun ProfileAvatar(
    initials: String,
    isOnline: Boolean,
    identityKey: String,
    outerDp: androidx.compose.ui.unit.Dp,
    innerDp: androidx.compose.ui.unit.Dp,
    onAvatarClick: (() -> Unit)?,
    avatarLabel: String,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val reduceMotion = LocalFloraReduceMotion.current
    val borderWidth = sPx(4).dp
    val layout = profileOnlineDotLayout(outerDp.value)
    val opacity = remember { Animatable(profileOnlineDotValues(isOnline).opacity) }
    val scale = remember { Animatable(profileOnlineDotValues(isOnline).scale) }
    var lastIdentity by remember { mutableStateOf(identityKey) }
    var initialized by remember { mutableStateOf(false) }
    LaunchedEffect(isOnline, identityKey, reduceMotion) {
        val identityChanged = lastIdentity != identityKey
        lastIdentity = identityKey
        val target = profileOnlineDotValues(isOnline)
        if (!initialized || profileOnlineDotShouldSnap(identityChanged, reduceMotion)) {
            opacity.snapTo(target.opacity)
            scale.snapTo(target.scale)
        } else {
            coroutineScope {
                launch {
                    opacity.animateTo(
                        targetValue = target.opacity,
                        animationSpec = tween(
                            durationMillis = FloraMotion.ONLINE_DOT_FADE_MS,
                            easing = FloraEasing.AnimatedDefault,
                        ),
                    )
                }
                launch {
                    scale.animateTo(
                        targetValue = target.scale,
                        animationSpec = tween(
                            durationMillis = FloraMotion.ONLINE_DOT_FADE_MS,
                            easing = FloraEasing.AnimatedDefault,
                        ),
                    )
                }
            }
        }
        initialized = true
    }
    Box(modifier = modifier.size(outerDp)) {
        val interaction = remember { MutableInteractionSource() }
        var shellModifier = Modifier
            .size(outerDp)
            .clip(CircleShape)
            .background(palette.bg)
        if (onAvatarClick != null) {
            shellModifier = shellModifier
                .clickable(
                    interactionSource = interaction,
                    indication = null,
                    role = Role.Button,
                    onClick = onAvatarClick,
                )
                .semantics { contentDescription = avatarLabel }
        }
        Box(
            modifier = shellModifier.padding(borderWidth),
            contentAlignment = Alignment.Center,
        ) {
            FeedAvatar(initials = initials, avatarSizeDp = innerDp.value.toInt())
        }
        Box(
            modifier = Modifier
                .align(Alignment.BottomEnd)
                .offset(x = (-layout.rightDp).dp, y = (-layout.bottomDp).dp)
                .size(layout.sizeDp.dp)
                .graphicsLayer {
                    alpha = opacity.value
                    scaleX = scale.value
                    scaleY = scale.value
                }
                .clip(CircleShape)
                .background(palette.greenLight)
                .border(layout.borderDp.dp, palette.bg, CircleShape),
        )
    }
}

@Composable
private fun ProfileOtherActions(
    canWrite: Boolean,
    isFollowing: Boolean,
    followBusy: Boolean,
    strings: FloraStrings,
    onWrite: () -> Unit,
    onToggleFollow: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val followLabel = strings.get(
        if (isFollowing) "mobile.profile.unfollow" else "mobile.profile.follow",
    )
    val showFollowAsText = !canWrite
    val showFollowAsIcon = canWrite
    Row(
        modifier = modifier,
        horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (canWrite) {
            ProfileTextButton(
                label = strings.get("mobile.profile.write"),
                description = strings.get("mobile.profile.message"),
                onClick = onWrite,
            )
        }
        if (showFollowAsText) {
            ProfileTextButton(
                label = followLabel,
                description = followLabel,
                onClick = onToggleFollow,
                enabled = !followBusy,
                alpha = if (followBusy) 0.6f else 1f,
            )
        }
        if (showFollowAsIcon) {
            val interaction = remember { MutableInteractionSource() }
            val iconTint = palette.greenLight
            Box(
                modifier = Modifier
                    .size(sPx(40).dp)
                    .graphicsLayer { alpha = if (followBusy) 0.6f else 1f }
                    .clip(CircleShape)
                    .background(palette.overlay(0.08f))
                    .border(1.dp, palette.overlay(0.4f), CircleShape)
                    .clickable(
                        enabled = !followBusy,
                        interactionSource = interaction,
                        indication = null,
                        role = Role.Button,
                        onClick = onToggleFollow,
                    )
                    .semantics { contentDescription = followLabel },
                contentAlignment = Alignment.Center,
            ) {
                Ionicon(
                    name = if (isFollowing) "person-remove-outline" else "person-add-outline",
                    size = sPx(18).sp,
                    color = iconTint,
                )
            }
        }
    }
}

/** RN `ProfileCardActions` text button: 40 dp min height, 1 dp overlay(0.4) border, 10 dp radius. */
@Composable
private fun ProfileTextButton(
    label: String,
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    alpha: Float = 1f,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val shape = RoundedCornerShape(sPx(10).dp)
    val textShiftPx = with(density) { (-1f / 3f).dp.toPx() }
    Box(
        modifier = modifier
            .height(sPx(40).dp)
            .graphicsLayer { this.alpha = alpha }
            .border(1.dp, palette.overlay(0.4f), shape)
            .clickable(
                enabled = enabled,
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = description }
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

/** RN `detailsBtn`: 40 dp circle, literal `rgba(250,250,250,0.12)` border, chatbox-outline 20 sp. */
@Composable
private fun ProfileDetailsButton(
    label: String,
    onClick: () -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val density = LocalDensity.current
    Box(
        modifier = Modifier
            .size(sPx(40).dp)
            .clip(CircleShape)
            .border(
                1.dp,
                if (pressed) DetailsPressedBorderColor else DetailsBorderColor,
                CircleShape,
            )
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Ionicon(
            name = "chatbox-outline",
            size = sPx(20).sp,
            color = DetailsIconColor,
            modifier = Modifier.graphicsLayer {
                translationY = with(density) { (-1f / 3f).dp.toPx() }
            },
        )
    }
}
