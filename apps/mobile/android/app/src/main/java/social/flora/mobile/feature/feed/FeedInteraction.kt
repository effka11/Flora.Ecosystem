package social.flora.mobile.feature.feed

import androidx.compose.runtime.Immutable
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import social.flora.mobile.feature.common.stripLeadingAt

/** RN `MAX_POST_CONTENT_LENGTH` (`packages/flora_client_core/src/api/social.ts`). */
internal const val MAX_POST_CONTENT_LENGTH: Int = 5000

/** RN comment `TextInput maxLength={1000}`. */
internal const val MAX_COMMENT_LENGTH: Int = 1000

/** RN `clampPostContent`: hard cap at [MAX_POST_CONTENT_LENGTH] UTF-16 code units. */
internal fun clampFeedPostContent(text: String): String =
    if (text.length <= MAX_POST_CONTENT_LENGTH) text else text.substring(0, MAX_POST_CONTENT_LENGTH)

/**
 * RN `mergeEngagementCount` (`apps/mobile/lib/merge_engagement_count.ts`): the
 * feed stays the source of truth; an override only wins while the feed flag
 * has not caught up with it.
 */
internal fun mergeEngagementCount(
    postCount: Int,
    postFlag: Boolean,
    overrideFlag: Boolean?,
    overrideCount: Int?,
): Int {
    if (overrideFlag == null) return postCount
    if (overrideFlag == postFlag) return maxOf(postCount, overrideCount ?: 0)
    if (overrideCount != null) return overrideCount
    return maxOf(0, postCount + if (overrideFlag) 1 else -1)
}

/** RN `handlesEqual`: trimmed, `@`-stripped handles compared case-insensitively. */
internal fun feedHandlesEqual(a: String, b: String): Boolean =
    stripLeadingAt(a.trim()).lowercase(Locale.ROOT) ==
        stripLeadingAt(b.trim()).lowercase(Locale.ROOT)

/** RN `isOwnFeedPost`: match by viewer uuid first, then by handle. */
internal fun isOwnFeedPost(
    post: FeedPost,
    viewerUserUuid: String?,
    viewerUsername: String?,
): Boolean {
    val meUuid = viewerUserUuid?.trim()
    val authorUuid = post.authorUserUuid.trim()
    if (!meUuid.isNullOrEmpty() && authorUuid.isNotEmpty() &&
        meUuid.lowercase(Locale.ROOT) == authorUuid.lowercase(Locale.ROOT)
    ) {
        return true
    }
    val meHandle = viewerUsername?.trim()
    if (meHandle.isNullOrEmpty()) return false
    return feedHandlesEqual(meHandle, post.authorUsername)
}

/** Mutation kind in flight for a post; RN keeps one pending slot per post. */
enum class FeedPendingKind { LIKE, REPOST }

/** Optimistic engagement snapshot of one post (RN `PostEngagementSnapshot`). */
@Immutable
data class FeedEngagementSnapshot(
    val liked: Boolean,
    val reposted: Boolean,
    val likesCount: Int,
    val repostsCount: Int,
)

/**
 * Immutable overrides plus in-flight mutations of the feed engagement state,
 * ported from RN `usePostEngagement` (`apps/mobile/lib/use_post_engagement.ts`).
 */
@Immutable
data class FeedEngagementState(
    val overrides: Map<String, FeedEngagementSnapshot> = emptyMap(),
    val pending: Map<String, FeedPendingKind> = emptyMap(),
) {
    fun snapshotFor(post: FeedPost): FeedEngagementSnapshot {
        val override = overrides[post.postUuid]
        return FeedEngagementSnapshot(
            liked = override?.liked ?: post.likedByMe,
            reposted = override?.reposted ?: post.repostedByMe,
            likesCount = mergeEngagementCount(
                post.likeCount,
                post.likedByMe,
                override?.liked,
                override?.likesCount,
            ),
            repostsCount = mergeEngagementCount(
                post.repostCount,
                post.repostedByMe,
                override?.reposted,
                override?.repostsCount,
            ),
        )
    }

    fun isPending(postUuid: String): Boolean = pending.containsKey(postUuid)

    fun isLikePending(postUuid: String): Boolean = pending[postUuid] == FeedPendingKind.LIKE

    fun isRepostPending(postUuid: String): Boolean = pending[postUuid] == FeedPendingKind.REPOST

    internal fun withOverride(postUuid: String, snapshot: FeedEngagementSnapshot): FeedEngagementState =
        copy(overrides = overrides + (postUuid to snapshot))

    internal fun withPending(postUuid: String, kind: FeedPendingKind?): FeedEngagementState =
        copy(pending = if (kind == null) pending - postUuid else pending + (postUuid to kind))
}

/** In-flight like toggle: pre-toggle snapshot and optimistic state of the post. */
@Immutable
data class FeedLikeTransition(
    val postUuid: String,
    val before: FeedEngagementSnapshot,
    val nextLiked: Boolean,
    val optimisticState: FeedEngagementState,
)

/** In-flight repost toggle: pre-toggle snapshot and optimistic state of the post. */
@Immutable
data class FeedRepostTransition(
    val postUuid: String,
    val before: FeedEngagementSnapshot,
    val nextReposted: Boolean,
    val optimisticState: FeedEngagementState,
)

/**
 * Starts an optimistic like toggle; null while any mutation of the post is
 * pending (RN `if (pending[post.postUuid]) return`).
 */
internal fun FeedEngagementState.beginLike(post: FeedPost): FeedLikeTransition? {
    if (isPending(post.postUuid)) return null
    val before = snapshotFor(post)
    val nextLiked = !before.liked
    val optimistic = before.copy(
        liked = nextLiked,
        likesCount = maxOf(0, before.likesCount + if (nextLiked) 1 else -1),
    )
    return FeedLikeTransition(
        postUuid = post.postUuid,
        before = before,
        nextLiked = nextLiked,
        optimisticState = withOverride(post.postUuid, optimistic)
            .withPending(post.postUuid, FeedPendingKind.LIKE),
    )
}

/** Applies the like API result, or rolls back to [FeedLikeTransition.before] on null. */
internal fun FeedEngagementState.completeLike(
    transition: FeedLikeTransition,
    result: FeedLikeMutation?,
): FeedEngagementState {
    val snapshot = if (result != null) {
        transition.before.copy(liked = result.liked, likesCount = result.likesCount)
    } else {
        transition.before
    }
    return withPending(transition.postUuid, null).withOverride(transition.postUuid, snapshot)
}

/** Fixture mode: the optimistic like snapshot is final, the pending flag clears. */
internal fun FeedEngagementState.completeLikeFixture(transition: FeedLikeTransition): FeedEngagementState =
    withPending(transition.postUuid, null)

/** Starts an optimistic repost toggle; null while any mutation of the post is pending. */
internal fun FeedEngagementState.beginRepost(post: FeedPost): FeedRepostTransition? {
    if (isPending(post.postUuid)) return null
    val before = snapshotFor(post)
    val nextReposted = !before.reposted
    val optimistic = before.copy(
        reposted = nextReposted,
        repostsCount = maxOf(0, before.repostsCount + if (nextReposted) 1 else -1),
    )
    return FeedRepostTransition(
        postUuid = post.postUuid,
        before = before,
        nextReposted = nextReposted,
        optimisticState = withOverride(post.postUuid, optimistic)
            .withPending(post.postUuid, FeedPendingKind.REPOST),
    )
}

/** Applies the repost API result, or rolls back to [FeedRepostTransition.before] on null. */
internal fun FeedEngagementState.completeRepost(
    transition: FeedRepostTransition,
    result: FeedRepostMutation?,
): FeedEngagementState {
    val snapshot = if (result != null) {
        transition.before.copy(reposted = result.reposted, repostsCount = result.repostsCount)
    } else {
        transition.before
    }
    return withPending(transition.postUuid, null).withOverride(transition.postUuid, snapshot)
}

/** Fixture mode: the optimistic repost snapshot is final, the pending flag clears. */
internal fun FeedEngagementState.completeRepostFixture(transition: FeedRepostTransition): FeedEngagementState =
    withPending(transition.postUuid, null)

/** Rows of the post ⋮ menu (`apps/mobile/components/feed/post_more_menu.tsx`). */
enum class FeedPostMenuAction(
    val icon: String,
    val labelKey: String,
    val danger: Boolean = false,
) {
    SAVE("bookmark-outline", "mobile.common.save"),
    SHARE("share-outline", "mobile.feed.post_more.share"),
    NOT_INTERESTED("eye-off-outline", "mobile.feed.post_more.not_interested"),
    HIDE_AUTHOR("person-remove-outline", "mobile.feed.post_more.hide_author"),
    EDIT("create-outline", "mobile.feed.post_more.edit"),
    DELETE("trash-outline", "mobile.feed.post_more.delete", danger = true),
    REPORT("flag-outline", "mobile.feed.post_more.report"),
}

/**
 * RN `PostMoreMenuTrigger` rows: delete and edit are own-post only; «не
 * интересно», hide-author and report give way to delete when it is shown.
 */
internal fun postMoreMenuItems(
    isOwnPost: Boolean,
    canDeletePost: Boolean,
): List<FeedPostMenuAction> {
    val showDelete = canDeletePost
    val showEdit = isOwnPost
    val showHideAuthor = !showDelete && !isOwnPost
    return buildList {
        add(FeedPostMenuAction.SAVE)
        add(FeedPostMenuAction.SHARE)
        if (!showDelete) add(FeedPostMenuAction.NOT_INTERESTED)
        if (showHideAuthor) add(FeedPostMenuAction.HIDE_AUTHOR)
        if (showEdit) add(FeedPostMenuAction.EDIT)
        if (showDelete) add(FeedPostMenuAction.DELETE)
        if (!showDelete) add(FeedPostMenuAction.REPORT)
    }
}

/** Trims a comment draft and caps it at the RN 1000-char limit. */
internal fun clampCommentContent(text: String): String {
    val trimmed = text.trim()
    return if (trimmed.length <= MAX_COMMENT_LENGTH) trimmed else trimmed.substring(0, MAX_COMMENT_LENGTH)
}

/** Submittable comment text: trimmed non-empty content no longer than 1000 chars. */
internal fun submitCommentText(draft: String): String? {
    val trimmed = draft.trim()
    if (trimmed.isEmpty() || trimmed.length > MAX_COMMENT_LENGTH) return null
    return trimmed
}

/** Deterministic fixture comment authored by the viewer (no network in fixtures). */
internal fun buildFixtureFeedComment(
    postUuid: String,
    content: String,
    nowMs: Long,
    viewerUsername: String?,
    ordinal: Int,
): FeedComment {
    val handle = viewerUsername?.trim()?.takeIf { it.isNotEmpty() } ?: "flora"
    val display = if (viewerUsername.isNullOrBlank()) {
        "Флора"
    } else {
        handle.replaceFirstChar { it.uppercase(Locale.US) }
    }
    val createdAt = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.US).apply {
        timeZone = TimeZone.getTimeZone("UTC")
    }.format(Date(nowMs))
    return FeedComment(
        commentUuid = "fixture-comment-$postUuid-$ordinal",
        authorUsername = handle,
        authorDisplayName = display,
        authorAvatarUuid = null,
        authorUserUuid = null,
        authorAccountBlocked = false,
        content = content,
        createdAt = createdAt,
        repliesCount = 0,
        likesCount = 0,
        liked = false,
        replies = emptyList(),
    )
}

/** Panel placement in px: `top` from the screen top, `right` from the screen right edge. */
data class FeedMenuAnchor(val topPx: Float, val rightPx: Float)

/**
 * RN `PostMoreMenuTrigger.updateAnchor`: the panel top is the trigger's visual
 * bottom plus `moreMenuGapBelow`; the right inset never drops below one grid
 * step. Our trigger bounds already include the RN `moreBtnNudgeY` shift, so
 * the visual bottom is `triggerTop + triggerHeight`.
 */
internal fun feedPostMenuAnchor(
    triggerLeftPx: Float,
    triggerTopPx: Float,
    triggerWidthPx: Float,
    triggerHeightPx: Float,
    windowWidthPx: Float,
    gridPx: Float,
    gapPx: Float,
): FeedMenuAnchor = FeedMenuAnchor(
    topPx = triggerTopPx + triggerHeightPx + gapPx,
    rightPx = maxOf(gridPx, windowWidthPx - (triggerLeftPx + triggerWidthPx)),
)
