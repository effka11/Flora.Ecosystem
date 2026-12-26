package social.flora.mobile.feature.profile

import kotlin.math.sqrt
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.format
import social.flora.mobile.feature.feed.feedHandlesEqual

/** RN `floraProfile.avatarSize` = `6 * grid + 2 * sPx(4)` (98 dp at s = 1). */
internal fun profileAvatarOuterDp(scale: Double): Int =
    6 * sPx(15, scale) + 2 * sPx(4, scale)

/** RN `PROFILE_AVATAR_INNER` = outer minus the 4 dp bg border on both sides (90 dp). */
internal fun profileAvatarInnerDp(scale: Double): Int =
    profileAvatarOuterDp(scale) - 2 * sPx(4, scale)

/** RN `floraProfile.coverHeight` = `7 * grid` (105 dp at s = 1). */
internal fun profileCoverHeightDp(scale: Double): Int = 7 * sPx(15, scale)

/** RN `onlineStatusDotLayout` values for the profile avatar badge. */
data class ProfileOnlineDotLayout(
    val sizeDp: Float,
    val borderDp: Float,
    val rightDp: Float,
    val bottomDp: Float,
)

internal const val ONLINE_STATUS_REF_AVATAR_DP: Float = 45f
internal const val ONLINE_STATUS_PROFILE_DOT_SIZE: Float = 10f
internal const val ONLINE_STATUS_DOT_SIZE: Float = 15f
internal const val ONLINE_STATUS_DOT_BORDER: Float = 3.5f
internal const val ONLINE_STATUS_PROFILE_EDGE_NUDGE: Float = 1f

/** RN `onlineStatusDotLayout(avatarDiameter, 10, 1)`. */
internal fun profileOnlineDotLayout(avatarDiameterDp: Float): ProfileOnlineDotLayout {
    val scale = avatarDiameterDp / ONLINE_STATUS_REF_AVATAR_DP
    val size = ONLINE_STATUS_PROFILE_DOT_SIZE * scale
    val border = ONLINE_STATUS_DOT_BORDER * (ONLINE_STATUS_PROFILE_DOT_SIZE / ONLINE_STATUS_DOT_SIZE) * scale
    val edgeInset = (avatarDiameterDp / 2f) * (1f - sqrt(0.5f))
    val offset = edgeInset - size / 2f + ONLINE_STATUS_PROFILE_EDGE_NUDGE
    return ProfileOnlineDotLayout(
        sizeDp = size,
        borderDp = border,
        rightDp = offset,
        bottomDp = offset,
    )
}

/** RN header stats line: `{followers} подписчиков · {following} подписок`. */
internal fun profileStatsLabel(
    followersCount: Int,
    followingCount: Int,
    strings: FloraStrings,
): String = strings.format(
    "mobile.profile.stats",
    "followers" to followersCount.toString(),
    "following" to followingCount.toString(),
)

/** One labelled row of the profile details modal. */
data class ProfileDetailRow(val labelKey: String, val value: String)

/** RN details rows: display name, `@username`, and the trimmed non-empty status. */
internal fun profileDetailsRows(profile: PublicProfile): List<ProfileDetailRow> = buildList {
    add(ProfileDetailRow("mobile.profile.details_name", profile.displayName.ifEmpty { "—" }))
    add(ProfileDetailRow("mobile.profile.details_username", "@${profile.username.ifEmpty { "—" }}"))
    val status = profile.status.trim()
    if (status.isNotEmpty()) add(ProfileDetailRow("mobile.profile.details_status", status))
}

/** RN modal container accessibility label: title and every label/value pair joined by `, `. */
internal fun profileDetailsSummary(
    title: String,
    rows: List<ProfileDetailRow>,
    label: (String) -> String,
): String = buildList {
    add(title)
    rows.forEach {
        add(label(it.labelKey))
        add(it.value)
    }
}.joinToString(", ")

/** RN `isOwnUsername`: trim, strip leading `@`, compare case-insensitively. */
internal fun profileCanEdit(meUsername: String?, username: String): Boolean {
    if (meUsername.isNullOrBlank() || username.isBlank()) return false
    return feedHandlesEqual(meUsername, username)
}

/** RN `me.userUuid === profile.userUuid` with trimmed non-empty uuids. */
internal fun profileIsOwn(userUuid: String?, meUuid: String?): Boolean {
    val left = userUuid?.trim().orEmpty()
    val right = meUuid?.trim().orEmpty()
    if (left.isEmpty() || right.isEmpty()) return false
    return left.equals(right, ignoreCase = true)
}

internal fun followToggleNext(isFollowing: Boolean): Boolean = !isFollowing

/** Fixture/header online badge rules: shown only while the profile reports online. */
internal fun profileShouldShowOnlineDot(isOwn: Boolean, isOnline: Boolean): Boolean {
    if (!isOnline) return false
    return isOwn || isOnline
}

/** Empty/loading/error copy of the posts list (null while the spinner is shown). */
internal fun profilePostsMessageKey(
    loading: Boolean,
    profileFailed: Boolean,
    postsFailed: Boolean,
): String? = when {
    loading -> null
    profileFailed -> "mobile.profile.load_error"
    postsFailed -> "mobile.profile.posts_error"
    else -> "mobile.profile.posts_empty"
}

/**
 * Own-profile header fields: session `/me` first with the public profile as
 * fallback, matching RN `(tabs)/profile/index.tsx`.
 */
internal fun profileOwnHeader(me: ProfileMe?, profile: PublicProfile?): PublicProfile? {
    if (me == null && profile == null) return null
    val base = profile ?: PublicProfile(
        userUuid = me?.userUuid.orEmpty(),
        username = me?.username.orEmpty(),
        displayName = me?.displayName.orEmpty(),
        status = me?.status.orEmpty(),
        avatarUuid = me?.avatarUuid,
        followersCount = me?.followersCount ?: 0,
        followingCount = me?.followingCount ?: 0,
        accountBlocked = me?.accountBlocked ?: false,
    )
    if (me == null) return base
    val ownAvatar = me.avatarUuid?.trim().orEmpty().ifEmpty { profile?.avatarUuid.orEmpty() }
    return base.copy(
        userUuid = me.userUuid.ifEmpty { base.userUuid },
        username = me.username.ifEmpty { base.username },
        displayName = me.displayName.ifEmpty { base.displayName },
        status = profile?.status ?: me.status.orEmpty(),
        avatarUuid = ownAvatar.ifEmpty { null },
        followersCount = profile?.followersCount ?: me.followersCount,
        followingCount = profile?.followingCount ?: me.followingCount,
        accountBlocked = me.accountBlocked || (profile?.accountBlocked ?: false),
    )
}

internal fun profilePostAuthor(profile: PublicProfile): ProfilePostAuthor =
    ProfilePostAuthor(
        userUuid = profile.userUuid,
        username = profile.username,
        displayName = profile.displayName,
        avatarUuid = profile.avatarUuid,
    )
