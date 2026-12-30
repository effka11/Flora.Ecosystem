package social.flora.platform

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PushPayloadTest {
    private val conversationUuid = "01900000-0000-7000-8000-000000000001"
    private val senderUuid = "01900000-0000-7000-8000-000000000002"
    private val notificationUuid = "01900000-0000-7000-8000-000000000003"
    private val wireMessageUuid = "01900000-0000-7000-8000-000000000004"
    private val persistedMessageUuid = "01900000-0000-7000-8000-000000000005"

    @Test
    fun `message intent normalizes uuids and allows absent sender`() {
        assertEquals(
            PushPayloadIntent.Message(conversationUuid, senderUuid),
            PushPayload.parse(
                mapOf(
                    "type" to "message",
                    "conversationUuid" to conversationUuid.uppercase(),
                    "senderUserUuid" to senderUuid.uppercase(),
                ),
            ),
        )
        assertEquals(
            PushPayloadIntent.Message(conversationUuid, null),
            PushPayload.parse(mapOf("type" to "message", "conversationUuid" to conversationUuid)),
        )
    }

    @Test
    fun `message intent drops plaintext and non-allowlisted keys`() {
        val intent = PushPayload.parse(
            mapOf(
                "type" to "message",
                "conversationUuid" to conversationUuid,
                "senderUserUuid" to senderUuid,
                "messagePreview" to "secret text",
                "body" to "secret text",
                "text" to "secret text",
                "preview" to "secret text",
                "tag" to conversationUuid,
            ),
        )
        assertEquals(
            PushPayloadIntent.Message(conversationUuid, senderUuid),
            intent,
        )
        val serialized = intent.toString()
        assertFalse(serialized.contains("secret text"))
        assertFalse(serialized.contains("messagePreview"))
    }

    @Test
    fun `invalid message routing fields are ignored`() {
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.INVALID_FIELD),
            PushPayload.parse(mapOf("type" to "message", "senderUserUuid" to senderUuid)),
        )
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.INVALID_FIELD),
            PushPayload.parse(
                mapOf("type" to "message", "conversationUuid" to "not-a-uuid"),
            ),
        )
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.INVALID_FIELD),
            PushPayload.parse(
                mapOf("type" to "message", "conversationUuid" to "01900000-0000-7000"),
            ),
        )
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.INVALID_FIELD),
            PushPayload.parse(
                mapOf(
                    "type" to "message",
                    "conversationUuid" to conversationUuid,
                    "senderUserUuid" to "user@example.com",
                ),
            ),
        )
    }

    @Test
    fun `secure_message_v1 maps to message and accepts case-insensitive type`() {
        assertEquals(
            PushPayloadIntent.Message(conversationUuid, senderUuid),
            PushPayload.parse(
                mapOf(
                    "type" to "secure_message_v1",
                    "conversationUuid" to conversationUuid.uppercase(),
                    "senderUserUuid" to senderUuid.uppercase(),
                ),
            ),
        )
        assertEquals(
            PushPayloadIntent.Message(conversationUuid, null),
            PushPayload.parse(
                mapOf(
                    "type" to "SECURE_MESSAGE_V1",
                    "conversationUuid" to conversationUuid,
                ),
            ),
        )
    }

    @Test
    fun `secure_message_v1 drops alert text and envelope fields`() {
        val intent = PushPayload.parse(
            mapOf(
                "type" to "secure_message_v1",
                "conversationUuid" to conversationUuid,
                "senderUserUuid" to senderUuid,
                "body" to "secret body",
                "title" to "secret title",
                "messagePreview" to "secret preview",
                "encryptedPreview" to "fscpnp1:secret envelope",
                "wireMessageUuid" to wireMessageUuid,
                "persistedMessageUuid" to persistedMessageUuid,
                "tag" to "secret tag",
            ),
        )
        assertEquals(PushPayloadIntent.Message(conversationUuid, senderUuid), intent)
        val serialized = intent.toString()
        for (secret in listOf(
            "secret body",
            "secret title",
            "secret preview",
            "fscpnp1:secret envelope",
            wireMessageUuid,
            persistedMessageUuid,
            "secret tag",
        )) {
            assertFalse(serialized.contains(secret))
        }
    }

    @Test
    fun `secure push requires a valid conversation and sender`() {
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.INVALID_FIELD),
            PushPayload.parse(mapOf("type" to "secure_message_v1", "senderUserUuid" to senderUuid)),
        )
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.INVALID_FIELD),
            PushPayload.parse(
                mapOf("type" to "secure_message_v1", "conversationUuid" to "not-a-uuid"),
            ),
        )
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.INVALID_FIELD),
            PushPayload.parse(
                mapOf(
                    "type" to "secure_message_v1",
                    "conversationUuid" to conversationUuid,
                    "senderUserUuid" to "user@example.com",
                ),
            ),
        )
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.INVALID_FIELD),
            PushPayload.parse(
                mapOf(
                    "type" to "secure_message_v1",
                    "conversationUuid" to conversationUuid,
                    "senderUserUuid" to 42,
                ),
            ),
        )
    }

    @Test
    fun `notification intent parses uuid and drops extras`() {
        assertEquals(
            PushPayloadIntent.Notification(notificationUuid),
            PushPayload.parse(
                mapOf(
                    "type" to "notification",
                    "notificationUuid" to notificationUuid.uppercase(),
                ),
            ),
        )
        assertEquals(
            PushPayloadIntent.Notification(null),
            PushPayload.parse(
                mapOf(
                    "type" to "notification",
                    "inboxType" to "like",
                    "text" to "someone liked your post",
                ),
            ),
        )
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.INVALID_FIELD),
            PushPayload.parse(
                mapOf("type" to "notification", "notificationUuid" to "../messages"),
            ),
        )
    }

    @Test
    fun `notification_dismiss accepts tag uuid or both and validates bounds`() {
        assertEquals(
            PushPayloadIntent.NotificationDismiss("follow", null),
            PushPayload.parse(mapOf("type" to "notification_dismiss", "tag" to "follow")),
        )
        assertEquals(
            PushPayloadIntent.NotificationDismiss(null, notificationUuid),
            PushPayload.parse(
                mapOf(
                    "type" to "notification_dismiss",
                    "notificationUuid" to notificationUuid,
                ),
            ),
        )
        assertEquals(
            PushPayloadIntent.NotificationDismiss("like:$conversationUuid", notificationUuid),
            PushPayload.parse(
                mapOf(
                    "type" to "notification_dismiss",
                    "tag" to "like:$conversationUuid",
                    "notificationUuid" to notificationUuid,
                ),
            ),
        )
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.INVALID_FIELD),
            PushPayload.parse(mapOf("type" to "notification_dismiss")),
        )
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.INVALID_FIELD),
            PushPayload.parse(mapOf("type" to "notification_dismiss", "tag" to "a".repeat(129))),
        )
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.INVALID_FIELD),
            PushPayload.parse(
                mapOf("type" to "notification_dismiss", "tag" to "follow\u0000"),
            ),
        )
    }

    @Test
    fun `app_update parses bounded version and allows absence`() {
        assertEquals(
            PushPayloadIntent.AppUpdate("1.2.3"),
            PushPayload.parse(mapOf("type" to "app_update", "version" to "1.2.3")),
        )
        assertEquals(
            PushPayloadIntent.AppUpdate(null),
            PushPayload.parse(mapOf("type" to "app_update")),
        )
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.INVALID_FIELD),
            PushPayload.parse(mapOf("type" to "app_update", "version" to "   ")),
        )
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.INVALID_FIELD),
            PushPayload.parse(mapOf("type" to "app_update", "version" to "1".repeat(41))),
        )
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.INVALID_FIELD),
            PushPayload.parse(mapOf("type" to "app_update", "version" to 3)),
        )
    }

    @Test
    fun `closed allowlist ignores unknown missing and non-object payloads`() {
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.UNKNOWN_TYPE),
            PushPayload.parse(
                mapOf("type" to "secure_message_v2", "conversationUuid" to conversationUuid),
            ),
        )
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.UNKNOWN_TYPE),
            PushPayload.parse(mapOf("conversationUuid" to conversationUuid)),
        )
        assertEquals(
            PushPayloadIntent.Ignore(PushIgnoreReason.UNKNOWN_TYPE),
            PushPayload.parse(mapOf("type" to 42)),
        )
        for (value in listOf(null, "", "message", 7, listOf(conversationUuid))) {
            assertEquals(
                PushPayloadIntent.Ignore(PushIgnoreReason.NOT_OBJECT),
                PushPayload.parse(value),
            )
        }
        assertTrue(PushPayload.isSecureMessage(mapOf("type" to "SECURE_MESSAGE_V1")))
        assertFalse(PushPayload.isSecureMessage(mapOf("type" to "message")))
    }
}
