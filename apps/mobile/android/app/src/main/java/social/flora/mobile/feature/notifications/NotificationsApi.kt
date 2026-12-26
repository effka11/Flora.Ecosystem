package social.flora.mobile.feature.notifications

import java.net.URLEncoder
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import social.flora.ffi.FloraApiClient
import social.flora.i18n.FloraStrings
import social.flora.i18n.format

/** Token-free notification item parsed from the authenticated notifications endpoint. */
data class NotificationItem(
    val uuid: String,
    val type: String,
    val category: String,
    val text: String,
    val createdAt: String,
    val isRead: Boolean,
    val postUuid: String?,
    val commentUuid: String?,
)

/** Notification API over the `api.request` proxy; returns null/false on any failure. */
class NotificationsApi(private val api: FloraApiClient) {
    suspend fun list(category: String, search: String, take: Int = 100): List<NotificationItem>? {
        val query = buildList {
            if (category != "all") add("category=" + encode(category))
            if (search.isNotBlank()) add("search=" + encode(search.trim()))
            add("take=$take")
        }.joinToString("&")
        val result = api.get("/api/auth/notifications?$query")
        if (!result.isSuccess) return null
        return parseNotifications(result.body)
    }

    suspend fun markRead(uuid: String): Boolean =
        api.patch("/api/auth/notifications/${encode(uuid)}/read").isSuccess

    suspend fun markAllRead(): Boolean =
        api.post("/api/auth/notifications/read", buildJsonObject {}).isSuccess

    suspend fun deleteAll(): Boolean =
        api.delete("/api/auth/notifications/all").isSuccess

    private fun encode(value: String): String = URLEncoder.encode(value, "UTF-8")
}

internal fun parseNotifications(body: JsonElement?): List<NotificationItem> {
    val array = when (body) {
        is JsonArray -> body
        is JsonObject -> (body["items"] ?: body["Items"]) as? JsonArray ?: JsonArray(emptyList())
        else -> JsonArray(emptyList())
    }
    return array.mapNotNull { parseNotification(it) }
}

private fun parseNotification(raw: JsonElement): NotificationItem? {
    val obj = raw as? JsonObject ?: return null
    val uuid = obj.readString("notificationUuid") ?: return null
    val category = obj.readString("category")?.lowercase(Locale.US) ?: "social"
    return NotificationItem(
        uuid = uuid,
        type = obj.readString("type") ?: "default",
        category = if (category == "developer") "developer" else "social",
        text = obj.readString("text") ?: "",
        createdAt = obj.readString("createdAt") ?: "",
        isRead = obj.readBoolean("isRead") ?: false,
        postUuid = obj.readString("postUuid"),
        commentUuid = obj.readString("commentUuid"),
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

/** RN `formatNotificationTimeAgoRu` in the active locale. */
internal fun formatNotificationTime(
    iso: String,
    nowMs: Long,
    strings: FloraStrings,
    locale: Locale,
): String {
    val millis = parseIsoMillis(iso) ?: return ""
    val diffMs = nowMs - millis
    val mins = diffMs / 60_000L
    if (mins < 1) return strings.get("mobile.notifications.time.now")
    if (mins < 60) {
        return strings.format("mobile.notifications.time.minutes_ago", "count" to mins.toString())
    }
    val hrs = mins / 60
    if (hrs < 24) {
        return strings.format("mobile.notifications.time.hours_ago", "count" to hrs.toString())
    }
    val days = hrs / 24
    if (days == 1L) return strings.get("mobile.notifications.time.yesterday")
    if (days < 7) {
        return strings.format("mobile.notifications.time.days_ago", "count" to days.toString())
    }
    return SimpleDateFormat("d MMM", locale).format(Date(millis))
}

internal fun parseIsoMillis(iso: String): Long? {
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
                timeZone = java.util.TimeZone.getTimeZone("UTC")
            }.parse(iso)
        }.getOrNull()
        if (parsed != null) return parsed.time
    }
    return null
}

/** RN `parseAppUpdateVersionFromText`: everything after `Android -` in the broadcast text. */
internal fun parseAppUpdateVersion(notificationText: String): String? {
    val match = ANDROID_VERSION_PATTERN.find(notificationText) ?: return null
    return match.groupValues[1].trim().takeIf { it.isNotEmpty() }
}

/** RN `isAppUpdateNotificationInstalled`: installed build >= version named in the notification. */
internal fun isUpdateInstalled(notificationText: String, currentVersion: String): Boolean {
    val target = parseAppUpdateVersion(notificationText) ?: return false
    return compareVersions(currentVersion, target) >= 0
}

private val ANDROID_VERSION_PATTERN = Regex("(?i)Android\\s*-\\s*(.+)$")

/** RN `compareFloraSocialVersions`: core semver, then prerelease (none > suffix, else lexicographic). */
private fun compareVersions(a: String, b: String): Int {
    val (aNums, aPre) = splitVersion(a)
    val (bNums, bPre) = splitVersion(b)
    for (i in 0 until 3) {
        val x = aNums[i]
        val y = bNums[i]
        if (x != y) return x.compareTo(y)
    }
    if (aPre == bPre) return 0
    if (aPre == null) return 1
    if (bPre == null) return -1
    return aPre.compareTo(bPre)
}

private fun splitVersion(version: String): Pair<List<Int>, String?> {
    val trimmed = version.trim()
    val dash = trimmed.indexOf('-')
    val core = if (dash >= 0) trimmed.substring(0, dash) else trimmed
    val pre = if (dash >= 0) trimmed.substring(dash + 1) else ""
    val nums = core.split('.').take(3).map { part ->
        part.takeWhile { it.isDigit() }.toIntOrNull() ?: 0
    }.toMutableList()
    while (nums.size < 3) nums.add(0)
    return nums to pre.takeIf { it.isNotEmpty() }
}
