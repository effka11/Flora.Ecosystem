package social.flora.mobile.feature.feed

import androidx.compose.runtime.Immutable
import kotlinx.serialization.Serializable
import social.flora.mobile.shell.FloraShellFixture

/** Token-free feed post parsed from `/api/auth/feed` (wire `FeedPostDto`). */
@Immutable
@Serializable
data class FeedPost(
    val postUuid: String,
    val authorUserUuid: String,
    val authorUsername: String,
    val authorDisplayName: String,
    val authorAvatarUuid: String?,
    val authorAccountBlocked: Boolean,
    val communityUuid: String?,
    val communityName: String?,
    val communitySlug: String?,
    val communityAvatarUuid: String?,
    val text: String,
    val createdAt: String,
    val likeCount: Int,
    val commentCount: Int,
    val repostCount: Int,
    val viewCount: Int,
    val likedByMe: Boolean,
    val repostedByMe: Boolean,
    val imageUuids: List<String>,
    val videoUuid: String?,
    val videoStatus: String?,
)

/** One `/api/auth/feed` page (wire `FeedPage`). */
@Immutable
data class FeedPage(
    val items: List<FeedPost> = emptyList(),
    val nextCursor: String? = null,
    val hasMore: Boolean = false,
    val generatedAt: String? = null,
    val expiresAt: String? = null,
)

/** One post comment from `/api/auth/posts/{id}/comments` (wire `PostCommentDto`). */
@Immutable
data class FeedComment(
    val commentUuid: String,
    val authorUsername: String,
    val authorDisplayName: String,
    val authorAvatarUuid: String?,
    val authorUserUuid: String?,
    val authorAccountBlocked: Boolean,
    val content: String,
    val createdAt: String,
    val repliesCount: Int,
    val likesCount: Int,
    val liked: Boolean,
    val replies: List<FeedComment>,
)

/** Token-free post draft parsed from `/api/auth/post-drafts` (wire `PostDraftDto`). */
@Immutable
data class PostDraft(
    val draftUuid: String,
    val label: String,
    val content: String,
    val communityId: String?,
    val createdAt: String = "",
    val updatedAt: String = "",
)

/** Target of the open feed lightbox: post and image index within its images. */
@Immutable
data class FeedLightboxTarget(val postUuid: String, val imageIndex: Int)

/** Result of `POST|DELETE /api/auth/posts/{id}/like` (RN `parseLikeMutation`). */
data class FeedLikeMutation(val liked: Boolean, val likesCount: Int)

/** Result of `POST|DELETE /api/auth/posts/{id}/repost` (RN `parseRepostMutation`). */
data class FeedRepostMutation(val reposted: Boolean, val repostsCount: Int)

/** Updated post fields of `PATCH /api/auth/posts/{id}` (RN `parseUpdatedPost`). */
@Immutable
data class FeedUpdatedPost(
    val postUuid: String,
    val content: String,
    val createdAt: String,
    val imageUuids: List<String>,
    val videoUuid: String?,
    val videoStatus: String?,
)

/**
 * Opens [imageIndex] of [post]; invalid indices leave the lightbox unchanged
 * (null), so only existing images of the post can be shown.
 */
internal fun openFeedLightbox(post: FeedPost, imageIndex: Int): FeedLightboxTarget? =
    if (imageIndex in post.imageUuids.indices) {
        FeedLightboxTarget(post.postUuid, imageIndex)
    } else {
        null
    }

/** `feed_lightbox` starts with the first image of the first media post open. */
internal fun feedLightboxFixtureTarget(
    fixture: FloraShellFixture,
    posts: List<FeedPost>,
): FeedLightboxTarget? =
    if (fixture == FloraShellFixture.FeedLightbox) {
        posts.firstOrNull { it.imageUuids.isNotEmpty() }?.let {
            FeedLightboxTarget(it.postUuid, 0)
        }
    } else {
        null
    }
