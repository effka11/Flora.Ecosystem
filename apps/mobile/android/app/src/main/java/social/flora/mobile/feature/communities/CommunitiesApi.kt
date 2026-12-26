package social.flora.mobile.feature.communities

import java.net.URLEncoder
import java.util.Locale
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import social.flora.ffi.FloraApiClient

/** Signed-in viewer subset used by community pages. */
data class CommunityViewer(
    val username: String,
    val userUuid: String,
)

/** Result of `POST /api/auth/communities`. */
sealed interface CommunityCreateResult {
    data class Created(val community: CommunityItem) : CommunityCreateResult
    data object BadResponse : CommunityCreateResult
    data object Failed : CommunityCreateResult
}

/** Community API over the `api.request` proxy; null/false on any failure. */
class CommunitiesApi(private val api: FloraApiClient) {
    suspend fun getCommunities(): List<CommunityItem>? =
        getList("/api/auth/communities")

    suspend fun owned(): List<CommunityItem>? =
        getList("/api/auth/communities/owned")

    suspend fun recommended(take: Int = 30): List<CommunityItem>? =
        getList("/api/auth/communities/recommended?take=$take")

    suspend fun profileCommunities(username: String): List<ProfileCommunity>? {
        val handle = handleForPath(username)
        if (handle.isEmpty()) return emptyList()
        val result = api.get("/api/auth/profile/${encode(handle)}/communities")
        if (!result.isSuccess) return null
        return parseProfileCommunityList(result.body)
    }

    suspend fun subscriptions(username: String): List<CommunityItem>? {
        val handle = handleForPath(username)
        if (handle.isEmpty()) return emptyList()
        return coroutineScope {
            val profileDeferred = async { profileCommunities(handle) }
            val publicDeferred = async { getCommunities() }
            val profileItems = profileDeferred.await() ?: return@coroutineScope null
            val publicList = publicDeferred.await() ?: return@coroutineScope null
            mergeCommunitySubscriptions(profileItems, publicList)
        }
    }

    suspend fun search(query: String, skip: Int = 0, take: Int = 40): List<CommunityItem>? {
        val trimmed = query.trim()
        if (trimmed.isEmpty()) return emptyList()
        val params = "q=${encode(trimmed)}&skip=$skip&take=$take"
        val result = api.get("/api/auth/communities/search?$params")
        if (!result.isSuccess) return null
        return parseCommunitySearch(result.body)
    }

    suspend fun getBySlug(slug: String): CommunityItem? {
        val enc = encode(slug.trim().lowercase(Locale.ROOT))
        if (enc.isEmpty()) return null
        val result = api.get("/api/auth/communities/slug/$enc")
        if (!result.isSuccess) return null
        return parseCommunityProfile(result.body)
    }

    suspend fun posts(communityId: String, skip: Int = 0, take: Int = 30): CommunityPostsResult {
        val id = communityId.trim()
        if (id.isEmpty()) return CommunityPostsResult.Failed
        val result = api.get(
            "/api/auth/communities/${encode(id)}/posts?skip=$skip&take=$take",
        )
        if (!result.isSuccess) {
            return if (result.status == 403) CommunityPostsResult.Forbidden else CommunityPostsResult.Failed
        }
        return CommunityPostsResult.Loaded(parseCommunityPostsList(result.body))
    }

    suspend fun create(
        name: String,
        slug: String?,
        isPrivate: Boolean,
    ): CommunityCreateResult {
        val body = buildJsonObject {
            put("name", name)
            if (slug != null) put("slug", slug)
            put("isPrivate", isPrivate)
        }
        val result = api.post("/api/auth/communities", body)
        if (!result.isSuccess) return CommunityCreateResult.Failed
        val created = parseCommunityListItem(result.body)
            ?: return CommunityCreateResult.BadResponse
        return CommunityCreateResult.Created(created.copy(role = CommunityRole.OWNER))
    }

    suspend fun join(communityId: String): CommunityMembershipResult {
        val id = communityId.trim()
        if (id.isEmpty()) return CommunityMembershipResult.Failed("mobile.communities.follow_error")
        val result = api.post("/api/auth/communities/${encode(id)}/join", buildJsonObject {})
        if (!result.isSuccess) return CommunityMembershipResult.Failed("mobile.communities.follow_error")
        val parsed = parseCommunityProfile(result.body)
            ?: return CommunityMembershipResult.Failed("mobile.communities.follow_error")
        return CommunityMembershipResult.Joined(
            parsed.copy(role = parsed.role ?: CommunityRole.MEMBER),
        )
    }

    suspend fun leave(communityId: String): CommunityMembershipResult {
        val id = communityId.trim()
        if (id.isEmpty()) return CommunityMembershipResult.Failed("mobile.communities.unfollow_error")
        val result = api.delete("/api/auth/communities/${encode(id)}/join")
        return if (result.isSuccess) {
            CommunityMembershipResult.Left
        } else {
            CommunityMembershipResult.Failed("mobile.communities.unfollow_error")
        }
    }

    suspend fun update(
        communityId: String,
        draft: CommunitySettingsDraft,
    ): CommunityUpdateResult {
        val id = communityId.trim()
        if (id.isEmpty()) {
            return CommunityUpdateResult.Failed("mobile.community_settings.save_error")
        }
        val payload = communitySettingsDraftToPayload(draft)
        val body = buildJsonObject {
            put("name", payload.name)
            put("slug", payload.slug)
            put("isPrivate", payload.isPrivate)
        }
        val result = api.patch("/api/auth/communities/${encode(id)}", body)
        if (!result.isSuccess) {
            return CommunityUpdateResult.Failed("mobile.community_settings.save_error")
        }
        val parsed = parseCommunityProfile(result.body)
            ?: return CommunityUpdateResult.Failed("mobile.community_settings.save_error")
        return CommunityUpdateResult.Updated(parsed.copy(role = CommunityRole.OWNER))
    }

    suspend fun delete(communityId: String): Boolean {
        val id = communityId.trim()
        if (id.isEmpty()) return false
        return api.delete("/api/auth/communities/${encode(id)}").isSuccess
    }

    suspend fun myUsername(): String? = myViewer()?.username

    suspend fun myViewer(): CommunityViewer? {
        val result = api.get("/api/auth/me")
        if (!result.isSuccess) return null
        val obj = result.body as? JsonObject ?: return null
        val username = obj.readString("username", "Username")
            ?.replace(USERNAME_AT_PREFIX, "")
            ?.lowercase(Locale.ROOT)
            ?.takeIf { it.isNotEmpty() }
            ?: return null
        val uuid = obj.readString("userUuid", "UserUuid", "user_uuid").orEmpty()
        return CommunityViewer(username = username, userUuid = uuid)
    }

    private suspend fun getList(path: String): List<CommunityItem>? {
        val result = api.get(path)
        if (!result.isSuccess) return null
        return parseCommunityList(result.body)
    }

    private fun handleForPath(username: String): String =
        username.trim().replace(USERNAME_AT_PREFIX, "").lowercase(Locale.ROOT)

    private fun encode(value: String): String = URLEncoder.encode(value, "UTF-8")

    private companion object {
        val USERNAME_AT_PREFIX = Regex("^@+")
    }
}

/** RN `parseCommunityListItem` (`contracts/communities.ts`). */
internal fun parseCommunityListItem(raw: JsonElement?): CommunityItem? {
    val obj = raw as? JsonObject ?: return null
    val communityId = obj.readString("communityId", "CommunityId", "community_id")
        ?.takeIf { it.isNotEmpty() }
        ?: return null
    val slug = obj.readString("slug", "Slug")?.takeIf { it.isNotEmpty() } ?: return null
    val name = obj.readString("name", "Name")?.takeIf { it.isNotEmpty() } ?: slug
    val roleRaw = obj.readString("role", "Role")
    return CommunityItem(
        communityId = communityId,
        name = name,
        slug = slug,
        memberCount = obj.readNumber("memberCount", "MemberCount")?.toInt() ?: 0,
        avatarUuid = obj.readString("avatarUuid", "AvatarUuid", "avatar_uuid")?.takeIf { it.isNotEmpty() },
        isPrivate = obj.readBoolean("isPrivate", "IsPrivate"),
        role = CommunityRole.fromWire(roleRaw),
    )
}

/** RN `parseCommunityProfile` (same fields as a list item). */
internal fun parseCommunityProfile(raw: JsonElement?): CommunityItem? = parseCommunityListItem(raw)

/** RN `parseCommunityList`: bare arrays and `{items}`/`{Items}` wrappers. */
internal fun parseCommunityList(body: JsonElement?): List<CommunityItem> {
    val array = when (body) {
        is JsonArray -> body
        is JsonObject -> (body["items"] ?: body["Items"]) as? JsonArray ?: return emptyList()
        else -> return emptyList()
    }
    return array.mapNotNull { parseCommunityListItem(it) }
}

/** RN `apiSearchCommunities`: only a bare JSON array yields results. */
internal fun parseCommunitySearch(body: JsonElement?): List<CommunityItem> {
    val array = body as? JsonArray ?: return emptyList()
    return array.mapNotNull { parseCommunityListItem(it) }
}

/** RN `parseProfileCommunitiesList`: bare array of `{slug, name}`. */
internal fun parseProfileCommunityList(body: JsonElement?): List<ProfileCommunity> {
    val array = body as? JsonArray ?: return emptyList()
    return array.mapNotNull { item ->
        val obj = item as? JsonObject ?: return@mapNotNull null
        val slug = obj.readString("slug", "Slug")?.takeIf { it.isNotEmpty() } ?: return@mapNotNull null
        val name = obj.readString("name", "Name")?.takeIf { it.isNotEmpty() } ?: slug
        ProfileCommunity(name = name, slug = slug)
    }
}

/** RN `parseCommunityPost`. */
internal fun parseCommunityPost(raw: JsonElement?): CommunityPost? {
    val obj = raw as? JsonObject ?: return null
    val postUuid = obj.readString("postUuid", "PostUuid")?.takeIf { it.isNotEmpty() } ?: return null
    val videoObj = (obj["video"] ?: obj["Video"]) as? JsonObject
    val videoUuidFromObject = videoObj?.readString("videoUuid", "VideoUuid")?.takeIf { it.isNotEmpty() }
    val videoStatusFromObject = if (videoUuidFromObject != null) {
        videoObj.readString("status", "Status")?.takeIf { it.isNotEmpty() } ?: "ready"
    } else {
        null
    }
    val directVideoUuid = obj.readString("videoUuid", "VideoUuid")?.takeIf { it.isNotEmpty() }
    val directVideoStatus = obj.readString("videoStatus", "VideoStatus")?.takeIf { it.isNotEmpty() }
    return CommunityPost(
        postUuid = postUuid,
        content = obj.readString("content", "Content", "text", "Text").orEmpty(),
        createdAt = obj.readString("createdAt", "CreatedAt").orEmpty(),
        authorUserUuid = obj.readString("authorUserUuid", "AuthorUserUuid").orEmpty(),
        authorUsername = obj.readString("authorUsername", "AuthorUsername").orEmpty(),
        authorDisplayName = obj.readString("authorDisplayName", "AuthorDisplayName").orEmpty(),
        authorAvatarUuid = obj.readString("authorAvatarUuid", "AuthorAvatarUuid")?.takeIf { it.isNotEmpty() },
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
        videoUuid = videoUuidFromObject ?: directVideoUuid,
        videoStatus = videoStatusFromObject ?: directVideoStatus,
    )
}

/** RN `parseCommunityPostsList`: only a bare JSON array yields posts. */
internal fun parseCommunityPostsList(body: JsonElement?): List<CommunityPost> {
    val array = body as? JsonArray ?: return emptyList()
    return array.mapNotNull { parseCommunityPost(it) }
}

private fun JsonObject.readImageUuids(): List<String> {
    val raw = (this["imageUuids"] ?: this["ImageUuids"]) as? JsonArray ?: return emptyList()
    return raw.mapNotNull { item ->
        val primitive = item as? JsonPrimitive ?: return@mapNotNull null
        if (!primitive.isString) return@mapNotNull null
        primitive.content.trim().takeIf { it.isNotEmpty() }
    }
}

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
