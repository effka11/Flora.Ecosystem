package social.flora.platform

import java.util.Locale

sealed interface PushPayloadIntent {
    data class Message(
        val conversationUuid: String,
        val senderUserUuid: String?,
    ) : PushPayloadIntent

    data class Notification(val notificationUuid: String?) : PushPayloadIntent

    data class NotificationDismiss(
        val tag: String?,
        val notificationUuid: String?,
    ) : PushPayloadIntent

    data class AppUpdate(val version: String?) : PushPayloadIntent

    data class Ignore(val reason: PushIgnoreReason) : PushPayloadIntent
}

enum class PushIgnoreReason { NOT_OBJECT, UNKNOWN_TYPE, INVALID_FIELD }

/**
 * FCM/APNs data-message payload allowlist (port of
 * `apps/mobile/lib/push_payload.ts`).
 *
 * Only routing identifiers and a bounded version/tag cross this boundary.
 * User-visible message content (`messagePreview`, `body`, `text`, `preview`,
 * `encryptedPreview`) and any legacy/foreign key are dropped. Malformed input
 * never throws: it yields [PushPayloadIntent.Ignore].
 */
object PushPayload {
    const val TAG_MAX_LENGTH = 128
    const val VERSION_MAX_LENGTH = 40

    private val UUID_PATTERN = Regex(
        "^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$",
        RegexOption.IGNORE_CASE,
    )
    private val CONTROL_CHAR_PATTERN = Regex("[\\u0000-\\u001F\\u007F]")

    fun parse(data: Any?): PushPayloadIntent {
        if (data !is Map<*, *>) return ignore(PushIgnoreReason.NOT_OBJECT)

        val typeField = readField(data, "type")
        if (typeField !is FieldRead.Value) return ignore(PushIgnoreReason.UNKNOWN_TYPE)

        return when (typeField.value.lowercase(Locale.ROOT)) {
            "message", "secure_message_v1" -> {
                val conversation = readUuid(data, "conversationUuid", required = true)
                if (conversation is UuidRead.Invalid) return ignore(PushIgnoreReason.INVALID_FIELD)
                val conversationUuid = (conversation as UuidRead.Valid).value
                    ?: return ignore(PushIgnoreReason.INVALID_FIELD)
                val sender = readUuid(data, "senderUserUuid", required = false)
                if (sender is UuidRead.Invalid) return ignore(PushIgnoreReason.INVALID_FIELD)
                PushPayloadIntent.Message(
                    conversationUuid = conversationUuid,
                    senderUserUuid = (sender as UuidRead.Valid).value,
                )
            }
            "notification" -> {
                val notification = readUuid(data, "notificationUuid", required = false)
                if (notification is UuidRead.Invalid) return ignore(PushIgnoreReason.INVALID_FIELD)
                PushPayloadIntent.Notification((notification as UuidRead.Valid).value)
            }
            "notification_dismiss" -> {
                val tag = readBoundedString(data, "tag", TAG_MAX_LENGTH)
                if (tag is BoundedRead.Invalid) return ignore(PushIgnoreReason.INVALID_FIELD)
                val notification = readUuid(data, "notificationUuid", required = false)
                if (notification is UuidRead.Invalid) return ignore(PushIgnoreReason.INVALID_FIELD)
                val tagValue = (tag as BoundedRead.Valid).value
                val notificationValue = (notification as UuidRead.Valid).value
                if (tagValue == null && notificationValue == null) {
                    return ignore(PushIgnoreReason.INVALID_FIELD)
                }
                PushPayloadIntent.NotificationDismiss(tagValue, notificationValue)
            }
            "app_update" -> {
                val version = readBoundedString(data, "version", VERSION_MAX_LENGTH)
                if (version is BoundedRead.Invalid) return ignore(PushIgnoreReason.INVALID_FIELD)
                PushPayloadIntent.AppUpdate((version as BoundedRead.Valid).value)
            }
            else -> ignore(PushIgnoreReason.UNKNOWN_TYPE)
        }
    }

    /** Type of a payload after the same allowlist trim/case normalization as [parse]. */
    fun rawType(data: Any?): String? {
        if (data !is Map<*, *>) return null
        val field = readField(data, "type")
        return (field as? FieldRead.Value)?.value?.lowercase(Locale.ROOT)
    }

    fun isSecureMessage(data: Any?): Boolean = rawType(data) == "secure_message_v1"

    private fun ignore(reason: PushIgnoreReason): PushPayloadIntent =
        PushPayloadIntent.Ignore(reason)

    private fun readField(record: Map<*, *>, key: String): FieldRead {
        if (!record.containsKey(key)) return FieldRead.Absent
        val raw = record[key]
        if (raw !is String) return FieldRead.Invalid
        val value = raw.trim()
        return if (value.isNotEmpty()) FieldRead.Value(value) else FieldRead.Invalid
    }

    private fun normalizeUuid(value: String): String? =
        if (UUID_PATTERN.matches(value)) value.lowercase(Locale.ROOT) else null

    private fun readUuid(record: Map<*, *>, key: String, required: Boolean): UuidRead {
        val field = readField(record, key)
        return when (field) {
            FieldRead.Absent -> if (required) UuidRead.Invalid else UuidRead.Valid(null)
            FieldRead.Invalid -> UuidRead.Invalid
            is FieldRead.Value -> {
                val uuid = normalizeUuid(field.value) ?: return UuidRead.Invalid
                UuidRead.Valid(uuid)
            }
        }
    }

    private fun readBoundedString(
        record: Map<*, *>,
        key: String,
        maxLength: Int,
    ): BoundedRead {
        val field = readField(record, key)
        return when (field) {
            FieldRead.Absent -> BoundedRead.Valid(null)
            FieldRead.Invalid -> BoundedRead.Invalid
            is FieldRead.Value -> {
                if (field.value.length > maxLength ||
                    CONTROL_CHAR_PATTERN.containsMatchIn(field.value)
                ) {
                    BoundedRead.Invalid
                } else {
                    BoundedRead.Valid(field.value)
                }
            }
        }
    }

    private sealed interface FieldRead {
        data object Absent : FieldRead
        data object Invalid : FieldRead
        data class Value(val value: String) : FieldRead
    }

    private sealed interface UuidRead {
        data class Valid(val value: String?) : UuidRead
        data object Invalid : UuidRead
    }

    private sealed interface BoundedRead {
        data class Valid(val value: String?) : BoundedRead
        data object Invalid : BoundedRead
    }
}
