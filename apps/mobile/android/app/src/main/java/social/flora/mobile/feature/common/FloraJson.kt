package social.flora.mobile.feature.common

import java.util.Locale
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.intOrNull

/** First JSON-string value among [names] (the caller lists camel/Pascal spellings). */
internal fun JsonObject.floraString(vararg names: String): String? {
    for (name in names) {
        val value = this[name] ?: continue
        if (value is JsonNull) continue
        val primitive = value as? JsonPrimitive ?: continue
        if (primitive.isString) return primitive.content
    }
    return null
}

/** First JSON-boolean value among [names]. */
internal fun JsonObject.floraBoolean(vararg names: String): Boolean? {
    for (name in names) {
        val value = this[name] ?: continue
        if (value is JsonNull) continue
        val primitive = value as? JsonPrimitive ?: continue
        primitive.booleanOrNull?.let { return it }
    }
    return null
}

/** First finite JSON-number value among [names]; strings are ignored. */
internal fun JsonObject.floraNumber(vararg names: String): Double? {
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

/** First JSON-int value among [names]; strings and fractions are ignored. */
internal fun JsonObject.floraInt(vararg names: String): Int? {
    for (name in names) {
        val value = this[name] ?: continue
        if (value is JsonNull) continue
        val primitive = value as? JsonPrimitive ?: continue
        if (primitive.isString) continue
        primitive.intOrNull?.let { return it }
    }
    return null
}

/** `imageUuids`/`ImageUuids`: trimmed non-empty string items, other values skipped. */
internal fun JsonObject.floraImageUuids(): List<String> {
    val raw = (this["imageUuids"] ?: this["ImageUuids"]) as? JsonArray ?: return emptyList()
    return raw.mapNotNull { item ->
        val primitive = item as? JsonPrimitive ?: return@mapNotNull null
        if (!primitive.isString) return@mapNotNull null
        primitive.content.trim().takeIf { it.isNotEmpty() }
    }
}

/** Engagement slice shared by community and profile post DTOs. */
internal data class FloraPostEngagement(
    val commentsCount: Int,
    val likesCount: Int,
    val repostsCount: Int,
    val viewsCount: Int,
    val liked: Boolean,
    val reposted: Boolean,
    val imageUuids: List<String>,
)

/** RN `readNum`/`readBool` engagement fields of a community or profile post object. */
internal fun JsonObject.floraPostEngagement(): FloraPostEngagement = FloraPostEngagement(
    commentsCount = floraNumber("commentsCount", "CommentsCount", "commentCount", "CommentCount")
        ?.toInt() ?: 0,
    likesCount = floraNumber("likesCount", "LikesCount", "likeCount", "LikeCount")?.toInt() ?: 0,
    repostsCount = floraNumber("repostsCount", "RepostsCount", "repostCount", "RepostCount")
        ?.toInt() ?: 0,
    viewsCount = floraNumber("viewsCount", "ViewsCount", "viewCount", "ViewCount")?.toInt() ?: 0,
    liked = floraBoolean("liked", "Liked", "likedByMe", "LikedByMe") ?: false,
    reposted = floraBoolean("reposted", "Reposted", "repostedByMe", "RepostedByMe") ?: false,
    imageUuids = floraImageUuids(),
)

/** `name` or its PascalCase twin for the RN camelCase wire. */
internal fun JsonObject.floraField(name: String): JsonElement? {
    val pascal = name.replaceFirstChar { it.uppercase(Locale.US) }
    return this[name] ?: this[pascal]
}

/** String value of [floraField] when it is a JSON string. */
internal fun JsonObject.floraFieldString(name: String): String? {
    val value = floraField(name) ?: return null
    if (value is JsonNull) return null
    return (value as? JsonPrimitive)?.takeIf { it.isString }?.content
}

/** Boolean value of [floraField] when it is a JSON boolean. */
internal fun JsonObject.floraFieldBoolean(name: String): Boolean? {
    val value = floraField(name) ?: return null
    if (value is JsonNull) return null
    return (value as? JsonPrimitive)?.booleanOrNull
}
