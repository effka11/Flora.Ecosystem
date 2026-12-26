package social.flora.mobile.feature.profile

import java.net.URLEncoder
import java.util.Locale
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import social.flora.ffi.FloraApiClient
import social.flora.mobile.feature.feed.FeedPost

/** Profile API over the `api.request` proxy; returns null/false on any failure. */
class ProfileApi(private val api: FloraApiClient) {
    suspend fun getProfile(username: String): PublicProfile? {
        val handle = handleForPath(username)
        if (handle.isEmpty()) return null
        val result = api.get("/api/auth/profile/${encode(handle)}")
        if (!result.isSuccess) return null
        return parsePublicProfile(result.body)
    }

    suspend fun getProfilePosts(
        username: String,
        skip: Int = 0,
        take: Int = 30,
    ): List<ProfilePost>? {
        val handle = handleForPath(username)
        if (handle.isEmpty()) return null
        val result = api.get("/api/auth/profile/${encode(handle)}/posts?skip=$skip&take=$take")
        if (!result.isSuccess) return null
        return parseProfilePostsList(result.body)
    }

    suspend fun follow(username: String): Boolean {
        val handle = handleForPath(username)
        if (handle.isEmpty()) return false
        return api.post(
            "/api/auth/profile/${encode(handle)}/follow",
            buildJsonObject {},
        ).isSuccess
    }

    suspend fun unfollow(username: String): Boolean {
        val handle = handleForPath(username)
        if (handle.isEmpty()) return false
        return api.delete("/api/auth/profile/${encode(handle)}/follow").isSuccess
    }

    /** GET `/api/auth/me`; null when the request fails or the payload is not an object. */
    suspend fun getMe(): ProfileMe? {
        val result = api.get("/api/auth/me")
        if (!result.isSuccess) return null
        return parseProfileMe(result.body)
    }

    /** DELETE `/api/auth/profile/avatar`; true only on a successful response. */
    suspend fun deleteAvatar(): Boolean =
        api.delete("/api/auth/profile/avatar").isSuccess

    private fun handleForPath(username: String): String =
        username.trim().replace(USERNAME_AT_PREFIX, "").lowercase(Locale.ROOT)

    private fun encode(value: String): String = URLEncoder.encode(value, "UTF-8")

    private companion object {
        val USERNAME_AT_PREFIX = Regex("^@+")
    }
}

/** RN `parsePublicProfile` (`packages/flora_client_core/src/contracts/profile.ts`). */
internal fun parsePublicProfile(body: JsonElement?): PublicProfile? {
    val obj = body as? JsonObject ?: return null
    val userUuid = obj.readString("userUuid", "UserUuid", "user_uuid")?.takeIf { it.isNotEmpty() }
        ?: return null
    val username = obj.readString("username", "Username")
        ?.replace(USERNAME_AT_PREFIX, "")
        ?.takeIf { it.isNotEmpty() }
        ?: return null
    return PublicProfile(
        userUuid = userUuid,
        username = username,
        displayName = obj.readString("displayName", "DisplayName", "display_name")?.takeIf { it.isNotEmpty() } ?: username,
        status = obj.readString("status", "Status").orEmpty(),
        avatarUuid = obj.readString("avatarUuid", "AvatarUuid", "avatar_uuid")?.takeIf { it.isNotEmpty() },
        followersCount = obj.readNumber("followersCount", "FollowersCount")?.toInt() ?: 0,
        followingCount = obj.readNumber("followingCount", "FollowingCount")?.toInt() ?: 0,
        isFollowingByMe = obj.readBoolean("isFollowingByMe", "IsFollowingByMe") ?: false,
        canMessageByMe = obj.readBoolean("canMessageByMe", "CanMessageByMe") ?: false,
        accountBlocked = obj.readBoolean("accountBlocked", "AccountBlocked") ?: false,
        isOnline = obj.readBoolean("isOnline", "IsOnline") ?: false,
        lastSeenAt = obj.readString("lastSeenAt", "LastSeenAt")?.takeIf { it.isNotEmpty() },
    )
}

/** RN `parseProfilePostsList`: bare arrays and `{items}`/`{Items}` wrappers. */
internal fun parseProfilePostsList(body: JsonElement?): List<ProfilePost> {
    val array = when (body) {
        is JsonArray -> body
        is JsonObject -> (body["items"] ?: body["Items"]) as? JsonArray ?: return emptyList()
        else -> return emptyList()
    }
    return array.mapNotNull { parseProfilePost(it) }
}

/** RN `parseProfilePost` (`ProfilePostDto`). */
internal fun parseProfilePost(raw: JsonElement?): ProfilePost? {
    val obj = raw as? JsonObject ?: return null
    val postUuid = obj.readString("postUuid", "PostUuid")?.takeIf { it.isNotEmpty() } ?: return null
    val video = parseProfilePostVideo(obj["video"] ?: obj["Video"])
    val directVideoUuid = obj.readString("videoUuid", "VideoUuid")?.takeIf { it.isNotEmpty() }
    val directVideoStatus = obj.readString("videoStatus", "VideoStatus")?.takeIf { it.isNotEmpty() }
    return ProfilePost(
        postUuid = postUuid,
        content = obj.readString("content", "Content", "text", "Text").orEmpty(),
        createdAt = obj.readString("createdAt", "CreatedAt").orEmpty(),
        commentsCount = obj.readNumber(
            "commentsCount",
            "CommentsCount",
            "commentCount",
            "CommentCount",
        )?.toInt() ?: 0,
        likesCount = obj.readNumber("likesCount", "LikesCount", "likeCount", "LikeCount")?.toInt() ?: 0,
        repostsCount = obj.readNumber(
            "repostsCount",
            "RepostsCount",
            "repostCount",
            "RepostCount",
        )?.toInt() ?: 0,
        viewsCount = obj.readNumber("viewsCount", "ViewsCount", "viewCount", "ViewCount")?.toInt() ?: 0,
        liked = obj.readBoolean("liked", "Liked", "likedByMe", "LikedByMe") ?: false,
        reposted = obj.readBoolean("reposted", "Reposted", "repostedByMe", "RepostedByMe") ?: false,
        imageUuids = obj.readImageUuids(),
        videoUuid = video?.videoUuid ?: directVideoUuid,
        videoStatus = video?.videoStatus ?: directVideoStatus,
    )
}

private data class ProfilePostVideo(val videoUuid: String, val videoStatus: String)

private fun parseProfilePostVideo(raw: JsonElement?): ProfilePostVideo? {
    val obj = raw as? JsonObject ?: return null
    val videoUuid = obj.readString("videoUuid", "VideoUuid")?.takeIf { it.isNotEmpty() } ?: return null
    val status = obj.readString("status", "Status")?.takeIf { it.isNotEmpty() } ?: "ready"
    return ProfilePostVideo(videoUuid, status)
}

private fun JsonObject.readImageUuids(): List<String> {
    val raw = (this["imageUuids"] ?: this["ImageUuids"]) as? JsonArray ?: return emptyList()
    return raw.mapNotNull { item ->
        val primitive = item as? JsonPrimitive ?: return@mapNotNull null
        if (!primitive.isString) return@mapNotNull null
        primitive.content.trim().takeIf { it.isNotEmpty() }
    }
}

/** RN `profilePostToFeedPost`: profile post plus the header author becomes a feed card. */
internal fun profilePostToFeedPost(post: ProfilePost, author: ProfilePostAuthor): FeedPost =
    FeedPost(
        postUuid = post.postUuid,
        authorUserUuid = author.userUuid,
        authorUsername = author.username,
        authorDisplayName = author.displayName,
        authorAvatarUuid = author.avatarUuid,
        authorAccountBlocked = false,
        communityUuid = null,
        communityName = null,
        communitySlug = null,
        communityAvatarUuid = null,
        text = post.content,
        createdAt = post.createdAt,
        likeCount = post.likesCount,
        commentCount = post.commentsCount,
        repostCount = post.repostsCount,
        viewCount = post.viewsCount,
        likedByMe = post.liked,
        repostedByMe = post.reposted,
        imageUuids = post.imageUuids,
        videoUuid = post.videoUuid,
        videoStatus = post.videoStatus,
    )

/** RN `parseMePayload` subset used by the profile header and avatar editor. */
internal fun parseProfileMe(body: JsonElement?): ProfileMe? {
    val obj = body as? JsonObject ?: return null
    return ProfileMe(
        userUuid = obj.readString("userUuid", "UserUuid", "user_uuid").orEmpty(),
        username = obj.readString("username", "Username")
            .orEmpty()
            .replace(USERNAME_AT_PREFIX, ""),
        displayName = obj.readString("displayName", "DisplayName", "display_name").orEmpty(),
        status = obj.readString("status", "Status")?.takeIf { it.isNotEmpty() },
        avatarUuid = obj.readString("avatarUuid", "AvatarUuid", "avatar_uuid")?.takeIf { it.isNotEmpty() },
        followersCount = obj.readNumber("followersCount", "FollowersCount")?.toInt() ?: 0,
        followingCount = obj.readNumber("followingCount", "FollowingCount")?.toInt() ?: 0,
        accountBlocked = obj.readBoolean("accountBlocked", "AccountBlocked") ?: false,
    )
}

private val USERNAME_AT_PREFIX = Regex("^@+")

private fun JsonObject.readString(vararg names: String): String? {
    for (name in names) {
        val value = this[name] ?: continue
        if (value is JsonNull) continue
        val primitive = value as? JsonPrimitive ?: continue
        if (primitive.isString) return primitive.content
    }
    return null
}

private fun JsonObject.readBoolean(vararg names: String): Boolean? {
    for (name in names) {
        val value = this[name] ?: continue
        if (value is JsonNull) continue
        val primitive = value as? JsonPrimitive ?: continue
        primitive.booleanOrNull?.let { return it }
    }
    return null
}

/** RN `readNum`: JSON numbers only (strings are ignored). */
private fun JsonObject.readNumber(vararg names: String): Double? {
    for (name in names) {
        val value = this[name] ?: continue
        if (value is JsonNull) continue
        val primitive = value as? JsonPrimitive ?: continue
        if (primitive.isString) continue
        val number = primitive.content.toDoubleOrNull() ?: continue
        if (number.isFinite()) return number
    }
    return null
}
