package social.flora.mobile.feature.feed

import java.net.URLEncoder
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import kotlin.math.floor
import kotlin.math.round
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import social.flora.ffi.FloraApiClient

/** Feed kind of the two RN pager panes. */
enum class FeedKind(val key: String) {
    RECOMMENDATIONS("recommendations"),
    SUBSCRIPTIONS("subscriptions"),
}

/** Feed API over the `api.request` proxy; returns null on any failure. */
class FeedApi(private val api: FloraApiClient) {
    suspend fun recommendations(
        cursor: String? = null,
        take: Int = if (cursor.isNullOrEmpty()) 30 else 20,
    ): FeedPage? = fetch(FeedKind.RECOMMENDATIONS, cursor, take, refresh = cursor.isNullOrEmpty())

    suspend fun subscriptions(
        cursor: String? = null,
        take: Int = if (cursor.isNullOrEmpty()) 30 else 20,
    ): FeedPage? = fetch(FeedKind.SUBSCRIPTIONS, cursor, take, refresh = false)

    suspend fun search(query: String, take: Int = 40, skip: Int = 0): List<FeedPost>? {
        val params = "q=${encode(query.trim())}&skip=$skip&take=$take"
        val result = api.get("/api/auth/feed/search?$params")
        if (!result.isSuccess) return null
        return parseFeedPostsList(result.body)
    }

    /** GET `/api/auth/feed/has-new?since=...`; false on failure or blank id. */
    suspend fun hasNew(since: String): Boolean {
        val value = since.trim()
        val query = if (value.isEmpty()) "" else "?since=${encode(value)}"
        val result = api.get("/api/auth/feed/has-new$query")
        if (!result.isSuccess) return false
        return parseFeedHasNew(result.body)
    }

    /** GET `/api/auth/posts/{id}/comments` with the RN default page; null on failure. */
    suspend fun comments(postUuid: String): List<FeedComment>? {
        val id = postUuid.trim()
        if (id.isEmpty()) return null
        val result = api.get("/api/auth/posts/${encode(id)}/comments?skip=0&take=50&includeReplies=true")
        if (!result.isSuccess) return null
        return parsePostCommentsList(result.body)
    }

    /** POST `/api/auth/posts/{id}/comments` with trimmed content; null on failure. */
    suspend fun addComment(
        postUuid: String,
        content: String,
        parentCommentUuid: String? = null,
    ): FeedComment? {
        val id = postUuid.trim()
        if (id.isEmpty()) return null
        val trimmed = content.trim()
        if (trimmed.isEmpty() || trimmed.length > MAX_COMMENT_LENGTH) return null
        val parentId = parentCommentUuid?.trim()
        val body = buildJsonObject {
            put("content", trimmed)
            if (!parentId.isNullOrEmpty()) put("parentCommentUuid", parentId)
        }
        val result = api.post("/api/auth/posts/${encode(id)}/comments", body)
        if (!result.isSuccess) return null
        return parsePostComment(result.body)
    }

    /** POST `/api/auth/posts/{id}/like`; null on failure or blank id. */
    suspend fun like(postUuid: String): FeedLikeMutation? {
        val id = postUuid.trim()
        if (id.isEmpty()) return null
        val result = api.post("/api/auth/posts/${encode(id)}/like", buildJsonObject {})
        if (!result.isSuccess) return null
        return parseLikeMutation(result.body)
    }

    /** DELETE `/api/auth/posts/{id}/like`; null on failure or blank id. */
    suspend fun unlike(postUuid: String): FeedLikeMutation? {
        val id = postUuid.trim()
        if (id.isEmpty()) return null
        val result = api.delete("/api/auth/posts/${encode(id)}/like")
        if (!result.isSuccess) return null
        return parseLikeMutation(result.body)
    }

    /** POST `/api/auth/posts/{id}/repost`; null on failure or blank id. */
    suspend fun repost(postUuid: String): FeedRepostMutation? {
        val id = postUuid.trim()
        if (id.isEmpty()) return null
        val result = api.post("/api/auth/posts/${encode(id)}/repost", buildJsonObject {})
        if (!result.isSuccess) return null
        return parseRepostMutation(result.body)
    }

    /** DELETE `/api/auth/posts/{id}/repost`; null on failure or blank id. */
    suspend fun unrepost(postUuid: String): FeedRepostMutation? {
        val id = postUuid.trim()
        if (id.isEmpty()) return null
        val result = api.delete("/api/auth/posts/${encode(id)}/repost")
        if (!result.isSuccess) return null
        return parseRepostMutation(result.body)
    }

    /** DELETE `/api/auth/posts/{id}`; true only on a successful response. */
    suspend fun deletePost(postUuid: String): Boolean {
        val id = postUuid.trim()
        if (id.isEmpty()) return false
        return api.delete("/api/auth/posts/${encode(id)}").isSuccess
    }

    /** PATCH `/api/auth/posts/{id}` with clamped content; null on failure. */
    suspend fun updatePost(postUuid: String, content: String): FeedUpdatedPost? {
        val id = postUuid.trim()
        if (id.isEmpty()) return null
        val body = buildJsonObject { put("content", clampFeedPostContent(content)) }
        val result = api.patch("/api/auth/posts/${encode(id)}", body)
        if (!result.isSuccess) return null
        return parseUpdatedPost(result.body)
    }

    /** Signed-in username from `/api/auth/me`; null when the request fails. */
    suspend fun myUsername(): String? {
        val result = api.get("/api/auth/me")
        if (!result.isSuccess) return null
        val obj = result.body as? JsonObject ?: return null
        return obj.readString("username")?.replace(Regex("^@+"), "")?.takeIf { it.isNotEmpty() }
    }

    /** GET `/api/auth/communities/owned` for the compose mode tabs; null on failure. */
    suspend fun ownedCommunities(): List<ComposeCommunity>? {
        val result = api.get("/api/auth/communities/owned")
        if (!result.isSuccess) return null
        return parseComposeCommunities(result.body)
    }

    /** GET `/api/auth/me` viewer fields of the compose author card; null on failure. */
    suspend fun myProfile(): ComposeViewer? {
        val result = api.get("/api/auth/me")
        if (!result.isSuccess) return null
        return parseComposeViewer(result.body)
    }

    /** POST `/api/auth/posts`; returns the created post uuid or null on failure. */
    suspend fun createPost(content: String, communityId: String? = null): String? {
        val result = api.post("/api/auth/posts", composeCreatePostBody(content, communityId))
        if (!result.isSuccess) return null
        return parseComposeCreatePostResponse(result.body)
    }

    /** GET `/api/auth/post-drafts[?communityId=]`; null on failure. */
    suspend fun listDrafts(communityId: String? = null): List<PostDraft>? {
        val scope = communityId?.trim().orEmpty()
        val query = if (scope.isEmpty()) "" else "?communityId=${encode(scope)}"
        val result = api.get("/api/auth/post-drafts$query")
        if (!result.isSuccess) return null
        return parsePostDraftsList(result.body)
    }

    /** POST `/api/auth/post-drafts`; null on failure. */
    suspend fun createDraft(
        content: String,
        communityId: String? = null,
        label: String? = null,
    ): PostDraft? {
        val body = composeCreateDraftBody(content, communityId, label)
        val result = api.post("/api/auth/post-drafts", body)
        if (!result.isSuccess) return null
        return parsePostDraft(result.body)
    }

    /** PATCH `/api/auth/post-drafts/{uuid}`; null on failure or blank uuid. */
    suspend fun updateDraft(
        draftUuid: String,
        label: String? = null,
        content: String? = null,
    ): PostDraft? {
        val id = draftUuid.trim()
        if (id.isEmpty()) return null
        val body = composeUpdateDraftBody(label, content)
        val result = api.patch("/api/auth/post-drafts/${encode(id)}", body)
        if (!result.isSuccess) return null
        return parsePostDraft(result.body)
    }

    /** DELETE `/api/auth/post-drafts/{uuid}`; true only on a successful response. */
    suspend fun deleteDraft(draftUuid: String): Boolean {
        val id = draftUuid.trim()
        if (id.isEmpty()) return false
        return api.delete("/api/auth/post-drafts/${encode(id)}").isSuccess
    }

    private suspend fun fetch(
        kind: FeedKind,
        cursor: String?,
        take: Int,
        refresh: Boolean,
    ): FeedPage? {
        val params = buildList {
            add("take=$take")
            if (!cursor.isNullOrEmpty()) add("cursor=${encode(cursor)}")
            if (kind == FeedKind.SUBSCRIPTIONS) add("kind=subscriptions")
            if (refresh && kind == FeedKind.RECOMMENDATIONS && cursor.isNullOrEmpty()) {
                add("refresh=true")
            }
        }.joinToString("&")
        val result = api.get("/api/auth/feed?$params")
        if (!result.isSuccess) return null
        return parseFeedPage(result.body)
    }

    private fun encode(value: String): String = URLEncoder.encode(value, "UTF-8")
}

/** RN `parseFeedPage` (`packages/flora_client_core/src/contracts/feed.ts`). */
internal fun parseFeedPage(raw: JsonElement?): FeedPage {
    val obj = raw as? JsonObject ?: return FeedPage()
    val itemsRaw = obj.field("items")
    val items = (itemsRaw as? JsonArray)?.mapNotNull { parseFeedPost(it) }.orEmpty()
    return FeedPage(
        items = items,
        nextCursor = obj.readString("nextCursor")?.takeIf { it.isNotEmpty() },
        hasMore = obj.readBoolean("hasMore") ?: false,
        generatedAt = obj.readString("generatedAt")?.takeIf { it.isNotEmpty() },
        expiresAt = obj.readString("expiresAt")?.takeIf { it.isNotEmpty() },
    )
}

/** RN `parseFeedPostsList`: a bare JSON array; object wrappers yield an empty list. */
internal fun parseFeedPostsList(raw: JsonElement?): List<FeedPost> {
    val array = raw as? JsonArray ?: return emptyList()
    return array.mapNotNull { parseFeedPost(it) }
}

/** RN `parseHasNewFeed` (`contracts/feed.ts`). */
internal fun parseFeedHasNew(raw: JsonElement?): Boolean {
    val obj = raw as? JsonObject ?: return false
    return obj.readBoolean("hasNew") ?: false
}

/** RN `parsePostCommentsList`: a bare JSON array of comments, nested replies included. */
internal fun parsePostCommentsList(raw: JsonElement?): List<FeedComment> {
    val array = raw as? JsonArray ?: return emptyList()
    return array.mapNotNull { parsePostComment(it) }
}

/** RN `parsePostComment` (`contracts/comments.ts`): recursive replies, camel/Pascal fields. */
internal fun parsePostComment(raw: JsonElement?): FeedComment? {
    val obj = raw as? JsonObject ?: return null
    val commentUuid = obj.readString("commentUuid")?.takeIf { it.isNotEmpty() } ?: return null
    val replies = (obj.field("replies") as? JsonArray)
        ?.mapNotNull { parsePostComment(it) }
        .orEmpty()
    return FeedComment(
        commentUuid = commentUuid,
        authorUsername = obj.readString("authorUsername") ?: "",
        authorDisplayName = obj.readString("authorDisplayName") ?: "",
        authorAvatarUuid = obj.readString("authorAvatarUuid")?.takeIf { it.isNotEmpty() },
        authorUserUuid = obj.readString("authorUserUuid")?.takeIf { it.isNotEmpty() },
        authorAccountBlocked = obj.readBoolean("authorAccountBlocked") ?: false,
        content = obj.readString("content") ?: obj.readString("text") ?: "",
        createdAt = obj.readString("createdAt") ?: "",
        repliesCount = obj.readInt("repliesCount") ?: 0,
        likesCount = obj.readInt("likesCount") ?: obj.readInt("likeCount") ?: 0,
        liked = obj.readBoolean("liked") ?: false,
        replies = replies,
    )
}

private fun parseFeedPost(raw: JsonElement): FeedPost? {
    val obj = raw as? JsonObject ?: return null
    val postUuid = obj.readString("postUuid")?.takeIf { it.isNotEmpty() } ?: return null
    val imageUuids = (obj.field("imageUuids") as? JsonArray)
        ?.mapNotNull { element ->
            if (element is JsonPrimitive && element.isString) element.content else null
        }
        .orEmpty()
    return FeedPost(
        postUuid = postUuid,
        authorUserUuid = obj.readString("authorUserUuid") ?: "",
        authorUsername = obj.readString("authorUsername") ?: "",
        authorDisplayName = obj.readString("authorDisplayName") ?: "",
        authorAvatarUuid = obj.readString("authorAvatarUuid")?.takeIf { it.isNotEmpty() },
        authorAccountBlocked = obj.readBoolean("authorAccountBlocked") ?: false,
        communityUuid = (obj.readString("communityUuid") ?: obj.readString("communityId"))
            ?.takeIf { it.isNotEmpty() },
        communityName = obj.readString("communityName")?.takeIf { it.isNotEmpty() },
        communitySlug = obj.readString("communitySlug")?.takeIf { it.isNotEmpty() },
        communityAvatarUuid = obj.readString("communityAvatarUuid")?.takeIf { it.isNotEmpty() },
        text = obj.readString("content") ?: obj.readString("text") ?: "",
        createdAt = obj.readString("createdAt") ?: "",
        likeCount = obj.readInt("likesCount") ?: obj.readInt("likeCount") ?: 0,
        commentCount = obj.readInt("commentsCount") ?: obj.readInt("commentCount") ?: 0,
        repostCount = obj.readInt("repostsCount") ?: obj.readInt("repostCount") ?: 0,
        viewCount = obj.readInt("viewsCount") ?: obj.readInt("viewCount") ?: 0,
        likedByMe = obj.readBoolean("liked") ?: obj.readBoolean("likedByMe") ?: false,
        repostedByMe = obj.readBoolean("reposted") ?: obj.readBoolean("repostedByMe") ?: false,
        imageUuids = imageUuids,
        videoUuid = obj.readString("videoUuid")?.takeIf { it.isNotEmpty() },
        videoStatus = obj.readString("videoStatus")?.takeIf { it.isNotEmpty() },
    )
}

/** RN `parseLikeMutation` (`packages/flora_client_core/src/contracts/engagement.ts`). */
internal fun parseLikeMutation(raw: JsonElement?): FeedLikeMutation {
    val obj = raw as? JsonObject ?: return FeedLikeMutation(liked = false, likesCount = 0)
    return FeedLikeMutation(
        liked = obj.readBoolean("liked") ?: false,
        likesCount = obj.readInt("likesCount") ?: obj.readInt("likeCount") ?: 0,
    )
}

/** RN `parseRepostMutation` (`packages/flora_client_core/src/contracts/engagement.ts`). */
internal fun parseRepostMutation(raw: JsonElement?): FeedRepostMutation {
    val obj = raw as? JsonObject ?: return FeedRepostMutation(reposted = false, repostsCount = 0)
    return FeedRepostMutation(
        reposted = obj.readBoolean("reposted") ?: obj.readBoolean("repostedByMe") ?: false,
        repostsCount = obj.readInt("repostsCount") ?: obj.readInt("repostCount") ?: 0,
    )
}

/** RN `parseUpdatedPost` (`packages/flora_client_core/src/api/social.ts`). */
internal fun parseUpdatedPost(raw: JsonElement?): FeedUpdatedPost? {
    val obj = raw as? JsonObject ?: return null
    val postUuid = obj.readString("postUuid")?.takeIf { it.isNotEmpty() } ?: return null
    val imageUuids = (obj.field("imageUuids") as? JsonArray)
        ?.mapNotNull { element ->
            if (element is JsonPrimitive && element.isString && element.content.trim().isNotEmpty()) {
                element.content
            } else {
                null
            }
        }
        .orEmpty()
    val video = obj.field("video") as? JsonObject
    val videoUuid = if (video != null) {
        video.readString("videoUuid")?.takeIf { it.isNotEmpty() }
    } else {
        obj.readString("videoUuid")?.takeIf { it.isNotEmpty() }
    }
    val videoStatus = if (video != null) {
        (video.readString("status") ?: video.readString("videoStatus"))?.takeIf { it.isNotEmpty() }
    } else {
        obj.readString("videoStatus")?.takeIf { it.isNotEmpty() }
    }
    return FeedUpdatedPost(
        postUuid = postUuid,
        content = obj.readString("content") ?: "",
        createdAt = obj.readString("createdAt") ?: "",
        imageUuids = imageUuids,
        videoUuid = videoUuid,
        videoStatus = videoStatus,
    )
}

private fun JsonObject.field(name: String): JsonElement? {
    val pascal = name.replaceFirstChar { it.uppercase(Locale.US) }
    return this[name] ?: this[pascal]
}

/** RN `apiCreatePost` body: trimmed clamped content plus an optional community id. */
internal fun composeCreatePostBody(content: String, communityId: String?): JsonObject {
    val trimmed = clampComposeContent(content.trim())
    return buildJsonObject {
        put("content", trimmed)
        val id = communityId?.trim()
        if (!id.isNullOrEmpty()) put("communityId", id)
    }
}

/** RN `apiCreatePost` response: `{postUuid}` with Pascal fallback; null when absent. */
internal fun parseComposeCreatePostResponse(raw: JsonElement?): String? {
    val obj = raw as? JsonObject ?: return null
    return obj.readString("postUuid")?.trim()?.takeIf { it.isNotEmpty() }
}

/** RN `parsePostDraft` (`contracts/post_drafts.ts`): camel/Pascal fields, non-empty uuid. */
internal fun parsePostDraft(raw: JsonElement?): PostDraft? {
    val obj = raw as? JsonObject ?: return null
    val draftUuid = obj.readString("draftUuid")?.takeIf { it.isNotEmpty() } ?: return null
    val communityId = obj.readString("communityId")?.takeIf { it.isNotEmpty() }
    return PostDraft(
        draftUuid = draftUuid,
        label = obj.readString("label") ?: "",
        content = obj.readString("content") ?: "",
        communityId = communityId,
        createdAt = obj.readString("createdAt") ?: "",
        updatedAt = obj.readString("updatedAt") ?: "",
    )
}

/** RN `parsePostDraftsList`: a bare JSON array; invalid items are skipped. */
internal fun parsePostDraftsList(raw: JsonElement?): List<PostDraft> {
    val array = raw as? JsonArray ?: return emptyList()
    return array.mapNotNull { parsePostDraft(it) }
}

/** RN `apiCreatePostDraft` body: label only when provided, raw content, optional community. */
internal fun composeCreateDraftBody(
    content: String,
    communityId: String?,
    label: String? = null,
): JsonObject = buildJsonObject {
    if (label != null) put("label", label)
    put("content", content)
    val id = communityId?.trim()
    if (!id.isNullOrEmpty()) put("communityId", id)
}

/** RN `apiUpdatePostDraft` body: only the provided fields are sent. */
internal fun composeUpdateDraftBody(label: String?, content: String?): JsonObject =
    buildJsonObject {
        if (label != null) put("label", label)
        if (content != null) put("content", content)
    }

/** RN `parseCommunityList` for `/api/auth/communities/owned`. */
internal fun parseComposeCommunities(raw: JsonElement?): List<ComposeCommunity> {
    val items = when (raw) {
        is JsonArray -> raw
        is JsonObject -> raw.field("items") as? JsonArray
        else -> null
    } ?: return emptyList()
    val out = ArrayList<ComposeCommunity>(items.size)
    for (item in items) {
        val obj = item as? JsonObject ?: continue
        val communityId = obj.readString("communityId")
            ?: (obj["community_id"] as? JsonPrimitive)?.takeIf { it.isString }?.content
        val slug = obj.readString("slug").orEmpty()
        if (communityId.isNullOrEmpty() || slug.isEmpty()) continue
        val name = obj.readString("name")?.takeIf { it.isNotEmpty() } ?: slug
        val avatarUuid = obj.readString("avatarUuid")
            ?: (obj["avatar_uuid"] as? JsonPrimitive)?.takeIf { it.isString }?.content
        out.add(
            ComposeCommunity(
                communityId = communityId,
                name = name,
                slug = slug,
                avatarUuid = avatarUuid?.takeIf { it.isNotEmpty() },
            ),
        )
    }
    return out
}

/** `/api/auth/me` viewer fields of the compose author card; null for non-objects. */
internal fun parseComposeViewer(raw: JsonElement?): ComposeViewer? {
    val obj = raw as? JsonObject ?: return null
    return ComposeViewer(
        displayName = obj.readString("displayName").orEmpty(),
        username = obj.readString("username")?.replace(Regex("^@+"), "").orEmpty(),
        avatarUuid = obj.readString("avatarUuid")?.takeIf { it.isNotEmpty() },
    )
}

private fun JsonObject.readString(name: String): String? {
    val value = field(name) ?: return null
    if (value is JsonNull) return null
    return (value as? JsonPrimitive)?.takeIf { it.isString }?.content
}

private fun JsonObject.readBoolean(name: String): Boolean? {
    val value = field(name) ?: return null
    if (value is JsonNull) return null
    return (value as? JsonPrimitive)?.booleanOrNull
}

/** Numeric fields accept JSON numbers and numeric strings (RN `readNum`). */
private fun JsonObject.readInt(name: String): Int? {
    val value = field(name) ?: return null
    if (value is JsonNull) return null
    val primitive = value as? JsonPrimitive ?: return null
    return primitive.content.toDoubleOrNull()?.toInt()
}

/** RN `formatCompactCount`: 3921 -> «3к», 12847 -> «12к», 1500000 -> «1м». */
internal fun formatCompactCount(value: Int): String {
    val n = value.coerceAtLeast(0)
    return when {
        n < 1_000 -> n.toString()
        n < 1_000_000 -> "${n / 1_000}к"
        else -> "${n / 1_000_000}м"
    }
}

/**
 * RN `formatRelativeTime` in `post_card.tsx`: relative Russian labels for the
 * first week, then `dd MMM` in ru-RU with the trailing dot stripped.
 */
internal fun formatFeedTime(iso: String, nowMs: Long): String {
    val millis = parseFeedIsoMillis(iso) ?: return ""
    val diffSeconds = ((nowMs - millis) / 1_000L).coerceAtLeast(0L)
    if (diffSeconds < 60) return "сейчас"
    val diffMinutes = diffSeconds / 60
    if (diffMinutes < 60) return "$diffMinutes мин"
    val diffHours = diffMinutes / 60
    if (diffHours < 24) return "$diffHours ч"
    val diffDays = diffHours / 24
    if (diffDays < 7) return "$diffDays д"
    val formatted = SimpleDateFormat("dd MMM", Locale.forLanguageTag("ru-RU"))
        .format(Date(millis))
    return formatted.removeSuffix(".")
}

/**
 * RN `formatRelativeTime` in `feed_post_comments.tsx`: relative Russian labels
 * for the first week, then `dd MMM` in ru-RU keeping the month dot.
 */
internal fun formatCommentRelativeTime(iso: String, nowMs: Long): String {
    val millis = parseFeedIsoMillis(iso) ?: return ""
    val diffSeconds = ((nowMs - millis) / 1_000L).coerceAtLeast(0L)
    if (diffSeconds < 60) return "сейчас"
    val diffMinutes = diffSeconds / 60
    if (diffMinutes < 60) return "$diffMinutes мин"
    val diffHours = diffMinutes / 60
    if (diffHours < 24) return "$diffHours ч"
    val diffDays = diffHours / 24
    if (diffDays < 7) return "$diffDays д"
    return SimpleDateFormat("dd MMM", Locale.forLanguageTag("ru-RU")).format(Date(millis))
}

internal fun parseFeedIsoMillis(iso: String): Long? {
    if (iso.isBlank()) return null
    val patterns = listOf(
        "yyyy-MM-dd'T'HH:mm:ss.SSSXXX",
        "yyyy-MM-dd'T'HH:mm:ssXXX",
        "yyyy-MM-dd'T'HH:mm:ss.SSS'Z'",
        "yyyy-MM-dd'T'HH:mm:ss'Z'",
    )
    for (pattern in patterns) {
        val parsed = runCatching {
            SimpleDateFormat(pattern, Locale.US).apply {
                isLenient = false
                timeZone = TimeZone.getTimeZone("UTC")
            }.parse(iso)
        }.getOrNull()
        if (parsed != null) return parsed.time
    }
    return null
}

/** RN `trimTrailingEmptyLines` in `expandable_post_text.tsx`. */
internal fun trimTrailingEmptyPostLines(value: String): String =
    value.replace(Regex("(?:\\r?\\n[ \\t]*)+$"), "")

/**
 * RN collapsed post text: keep the first [collapsedLines] visual lines, drop
 * the last (possibly partial) word and append `...`. Returns null when the
 * text fits in the collapsed line budget. [lineEnds] are character offsets of
 * each visual line end (inclusive of trailing whitespace/newlines).
 */
internal fun truncatePostText(
    value: String,
    lineEnds: List<Int>,
    collapsedLines: Int,
): String? {
    if (collapsedLines <= 0 || lineEnds.size <= collapsedLines) return null
    val end = lineEnds.getOrNull(collapsedLines - 1)?.coerceIn(0, value.length) ?: return null
    var body = value.substring(0, end).trimEnd()
    if (body.isEmpty()) return null
    val boundary = Regex("\\s+\\S*$").find(body)
    if (boundary != null && boundary.range.first > 0) {
        body = body.substring(0, boundary.range.first).trimEnd()
    }
    if (body.isEmpty() || body.length >= value.trimEnd().length) return null
    return body + "..."
}

/** RN `FeedPostImages` single-photo placeholder size in dp. */
internal data class FeedImageSizeDp(val widthDp: Float, val heightDp: Float)

/** RN `PixelRatio.roundToNearestPixel` expressed in dp at [density] px/dp. */
internal fun feedRoundToNearestPixelDp(valueDp: Float, density: Float): Float =
    if (density <= 0f) valueDp else round(valueDp * density) / density

/**
 * RN `shapeFromRatio` + `computeSingleImageSize` (`feed_post_images.tsx`):
 * narrow 240×330, portrait 300×360, square 390×390, wide 540×300; the image
 * fills the 260 dp content column and is clamped to its shape box. A null ratio
 * keeps the square 1:1 default (260×260 dp on a 360 dp screen).
 */
internal fun feedSingleImageSizeDp(
    containerWidthDp: Float,
    ratio: Float?,
    density: Float,
): FeedImageSizeDp {
    val effectiveRatio = ratio ?: 1f
    val maxWidthDp: Float
    val maxHeightDp: Float
    when {
        effectiveRatio < 0.72f -> {
            maxWidthDp = 16f * 15f
            maxHeightDp = 22f * 15f
        }

        effectiveRatio < 0.95f -> {
            maxWidthDp = 20f * 15f
            maxHeightDp = 24f * 15f
        }

        effectiveRatio > 1.35f -> {
            maxWidthDp = 36f * 15f
            maxHeightDp = 20f * 15f
        }

        else -> {
            maxWidthDp = 26f * 15f
            maxHeightDp = 26f * 15f
        }
    }
    var widthDp = minOf(containerWidthDp, maxWidthDp)
    var heightDp = widthDp / effectiveRatio
    if (heightDp > maxHeightDp) {
        heightDp = maxHeightDp
        widthDp = heightDp * effectiveRatio
    }
    return FeedImageSizeDp(
        widthDp = feedRoundToNearestPixelDp(widthDp, density),
        heightDp = feedRoundToNearestPixelDp(heightDp, density),
    )
}

/** RN `collageCellWidth`: `floor((total - gap * (columns - 1)) / columns)`. */
internal fun feedCollageCellWidthDp(totalWidthDp: Float, columns: Int, gapDp: Float): Float {
    require(columns > 0) { "columns must be positive" }
    return floor((totalWidthDp - gapDp * (columns - 1)) / columns)
}
