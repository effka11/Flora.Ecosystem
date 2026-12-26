package social.flora.mobile.feature.people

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

/** Token-free people row parsed from the authenticated users endpoints. */
data class PeopleUser(
    val username: String,
    val displayName: String,
    val avatarUuid: String?,
    val followerCount: Int,
    val isFollowing: Boolean,
    val accountBlocked: Boolean,
    val userUuid: String?,
    val isOnline: Boolean,
)

/** People API over the `api.request` proxy; returns null/false on any failure. */
class PeopleApi(private val api: FloraApiClient) {
    suspend fun recommended(take: Int = 40): List<PeopleUser>? =
        getUsers("/api/auth/users/recommended?take=$take")

    suspend fun search(query: String, take: Int = 40, skip: Int = 0): List<PeopleUser>? =
        getUsers("/api/auth/users/search?q=${encode(query.trim())}&skip=$skip&take=$take")

    suspend fun followers(username: String, take: Int = 50, skip: Int = 0): List<PeopleUser>? =
        getUsers("/api/auth/profile/${encode(handleForPath(username))}/followers?skip=$skip&take=$take")

    suspend fun following(username: String, take: Int = 50, skip: Int = 0): List<PeopleUser>? =
        getUsers(
            "/api/auth/profile/${encode(handleForPath(username))}/following?skip=$skip&take=$take",
            fallbackFollowing = true,
        )

    suspend fun follow(username: String): Boolean =
        api.post("/api/auth/profile/${encode(handleForPath(username))}/follow", buildJsonObject {}).isSuccess

    suspend fun unfollow(username: String): Boolean =
        api.delete("/api/auth/profile/${encode(handleForPath(username))}/follow").isSuccess

    /** Signed-in username from `/api/auth/me`; null when the request fails. */
    suspend fun myUsername(): String? {
        val result = api.get("/api/auth/me")
        if (!result.isSuccess) return null
        val obj = result.body as? JsonObject ?: return null
        return obj.readString("username")?.replace(USERNAME_AT_PREFIX, "")?.takeIf { it.isNotEmpty() }
    }

    private suspend fun getUsers(path: String, fallbackFollowing: Boolean = false): List<PeopleUser>? {
        val result = api.get(path)
        if (!result.isSuccess) return null
        return parsePeopleUsersList(result.body, fallbackFollowing)
    }

    private fun handleForPath(username: String): String =
        username.trim().replace(USERNAME_AT_PREFIX, "").lowercase(Locale.ROOT)

    private fun encode(value: String): String = URLEncoder.encode(value, "UTF-8")

    private companion object {
        val USERNAME_AT_PREFIX = Regex("^@+")
    }
}

internal fun parsePeopleUsersList(body: JsonElement?, fallbackFollowing: Boolean = false): List<PeopleUser> {
    val array = when (body) {
        is JsonArray -> body
        is JsonObject -> (body["items"] ?: body["Items"]) as? JsonArray ?: JsonArray(emptyList())
        else -> JsonArray(emptyList())
    }
    return array.mapNotNull { parsePeopleUser(it, fallbackFollowing) }
}

private fun parsePeopleUser(raw: JsonElement, fallbackFollowing: Boolean): PeopleUser? {
    val obj = raw as? JsonObject ?: return null
    val username = obj.readString("username")?.replace(Regex("^@+"), "")?.takeIf { it.isNotEmpty() }
        ?: return null
    val displayName = obj.readString("displayName")?.takeIf { it.isNotEmpty() } ?: username
    return PeopleUser(
        username = username,
        displayName = displayName,
        avatarUuid = obj.readString("avatarUuid")?.takeIf { it.isNotEmpty() },
        followerCount = obj.readInt("followerCount")
            ?: obj.readInt("followersCount")
            ?: 0,
        isFollowing = (obj.readBoolean("isFollowing") ?: false) || fallbackFollowing,
        accountBlocked = obj.readBoolean("accountBlocked") ?: false,
        userUuid = obj.readString("userUuid")?.takeIf { it.isNotEmpty() },
        isOnline = obj.readBoolean("isOnline") ?: false,
    )
}

private fun JsonObject.field(name: String): JsonElement? {
    val pascal = name.replaceFirstChar { it.uppercase(Locale.US) }
    return this[name] ?: this[pascal]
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

private fun JsonObject.readInt(name: String): Int? {
    val value = field(name) ?: return null
    if (value is JsonNull) return null
    return (value as? JsonPrimitive)?.takeIf { !it.isString }?.content?.toDoubleOrNull()?.toInt()
}

private fun normalizedHandle(username: String): String = username.trim().replace(Regex("^@+"), "")

private fun isRenderableUsername(username: String): Boolean {
    val u = normalizedHandle(username)
    if (u.length < 2) return false
    if (u.all { it == '_' }) return false
    return true
}

/** RN `profileInitials`: two letters from the display name, else from the handle, else `?`. */
internal fun profileInitials(displayName: String, username: String): String {
    val d = displayName.trim()
    val u = normalizedHandle(username)
    val uOk = isRenderableUsername(username)
    return when {
        d.length >= 2 -> d.take(2).uppercase(Locale.ROOT)
        d.length == 1 -> (d + if (uOk) u.first().toString() else "?").take(2).uppercase(Locale.ROOT)
        !uOk -> "?"
        u.length >= 2 -> u.take(2).uppercase(Locale.ROOT)
        u.length == 1 -> u.first().uppercaseChar().toString() + "?"
        else -> "?"
    }
}
