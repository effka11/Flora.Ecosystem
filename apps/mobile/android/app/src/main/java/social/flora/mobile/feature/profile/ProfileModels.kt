package social.flora.mobile.feature.profile

import androidx.compose.runtime.Immutable
import kotlinx.serialization.Serializable

/** Public profile payload of `GET /api/auth/profile/{username}` (wire `PublicProfileDto`). */
@Immutable
@Serializable
data class PublicProfile(
    val userUuid: String,
    val username: String,
    val displayName: String,
    val status: String = "",
    val avatarUuid: String? = null,
    val followersCount: Int = 0,
    val followingCount: Int = 0,
    val isFollowingByMe: Boolean = false,
    val canMessageByMe: Boolean = false,
    val accountBlocked: Boolean = false,
    val isOnline: Boolean = false,
    val lastSeenAt: String? = null,
)

/** One profile post of `GET /api/auth/profile/{username}/posts` (wire `ProfilePostDto`). */
@Immutable
@Serializable
data class ProfilePost(
    val postUuid: String,
    val content: String,
    val createdAt: String,
    val commentsCount: Int = 0,
    val likesCount: Int = 0,
    val repostsCount: Int = 0,
    val viewsCount: Int = 0,
    val liked: Boolean = false,
    val reposted: Boolean = false,
    val imageUuids: List<String> = emptyList(),
    val videoUuid: String? = null,
    val videoStatus: String? = null,
)

/** Author attached to profile posts when mapped to [social.flora.mobile.feature.feed.FeedPost]. */
@Immutable
data class ProfilePostAuthor(
    val userUuid: String,
    val username: String,
    val displayName: String,
    val avatarUuid: String? = null,
)

/** Signed-in account fields of `GET /api/auth/me` (wire `MeResponse`). */
@Immutable
data class ProfileMe(
    val userUuid: String = "",
    val username: String = "",
    val displayName: String = "",
    val status: String? = null,
    val avatarUuid: String? = null,
    val followersCount: Int = 0,
    val followingCount: Int = 0,
    val accountBlocked: Boolean = false,
)
