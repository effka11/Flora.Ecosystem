package social.flora.mobile.feature.communities

import androidx.compose.runtime.Immutable
import kotlinx.serialization.Serializable

/** RN `CommunityRole` (`Owner` / `Member` on the wire). */
@Serializable
enum class CommunityRole {
    OWNER,
    MEMBER;

    companion object {
        fun fromWire(raw: String?): CommunityRole? = when (raw) {
            "Owner", "owner" -> OWNER
            "Member", "member" -> MEMBER
            else -> null
        }
    }
}

/** Wire `CommunityListItemDto` / `CommunityProfileDto`. */
@Immutable
@Serializable
data class CommunityItem(
    val communityId: String,
    val name: String,
    val slug: String,
    val memberCount: Int = 0,
    val avatarUuid: String? = null,
    val isPrivate: Boolean? = null,
    val role: CommunityRole? = null,
)

/** Wire `ProfileCommunityDto` (`/api/auth/profile/{username}/communities`). */
@Immutable
data class ProfileCommunity(
    val name: String,
    val slug: String,
)

/** Wire `CommunityPostDto`. */
@Immutable
data class CommunityPost(
    val postUuid: String,
    val content: String,
    val createdAt: String,
    val authorUserUuid: String,
    val authorUsername: String,
    val authorDisplayName: String,
    val authorAvatarUuid: String?,
    val commentsCount: Int,
    val likesCount: Int,
    val repostsCount: Int,
    val viewsCount: Int,
    val liked: Boolean,
    val reposted: Boolean,
    val imageUuids: List<String>,
    val videoUuid: String?,
    val videoStatus: String?,
)

/** Editable community settings fields (RN `CommunitySettingsDraft`). */
@Immutable
data class CommunitySettingsDraft(
    val name: String,
    val slug: String,
    val isPrivate: Boolean,
)

/** Hub tabs of `(tabs)/communities/index.tsx`. */
enum class CommunityTab(val key: String) {
    RECOMMENDED("recommended"),
    SUBSCRIPTIONS("subscriptions"),
}

/** Row trailing action flags computed by [communityRowActions]. */
data class CommunityRowActions(
    val showJoin: Boolean,
    val showLeave: Boolean,
)

/** Outcome of `POST /api/auth/communities/{id}/join` and `DELETE`. */
sealed interface CommunityMembershipResult {
    data class Joined(val community: CommunityItem) : CommunityMembershipResult
    data object Left : CommunityMembershipResult
    data class Failed(val errorKey: String) : CommunityMembershipResult
}

/** Outcome of `PATCH /api/auth/communities/{id}`. */
sealed interface CommunityUpdateResult {
    data class Updated(val community: CommunityItem) : CommunityUpdateResult
    data class Failed(val errorKey: String) : CommunityUpdateResult
}

/** Community posts query outcome: 403 unlocks the "Посты недоступны." state. */
sealed interface CommunityPostsResult {
    data class Loaded(val posts: List<CommunityPost>) : CommunityPostsResult
    data object Forbidden : CommunityPostsResult
    data object Failed : CommunityPostsResult
}
