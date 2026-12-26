package social.flora.platform

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PushNotificationTest {
    private val conversationUuid = "01900000-0000-7000-8000-000000000001"
    private val senderUuid = "01900000-0000-7000-8000-000000000002"
    private val notificationUuid = "01900000-0000-7000-8000-000000000003"
    private val persistedUuid = "01900000-0000-7000-8000-000000000005"
    private val fixedNow = 1_700_000_000_000L

    private class FakeMaterial(
        var enabled: Boolean = true,
        var capability: SecurePushCapability? = SecurePushCapability("install-1", "key-1", "pub-1"),
        var owner: String? = "owner-1",
        var privateKey: String? = "private-key-1",
    ) : SecurePushMaterial {
        override fun previewsEnabled(): Boolean = enabled
        override fun capability(): SecurePushCapability? = capability
        override fun ownerUserUuid(): String? = owner
        override fun readPrivateKey(): String? = privateKey
    }

    private class FakeDecoder(
        override var available: Boolean = true,
        var result: String? = "Привет из превью",
        var throwError: Boolean = false,
    ) : SecurePushPreviewDecoder {
        var calls = 0
        var lastArgs: List<String>? = null

        override fun openPreview(
            envelope: String,
            recipientUserUuid: String,
            installationUuid: String,
            previewKeyId: String,
            privateKeyBase64Url: String,
        ): String? {
            calls += 1
            lastArgs = listOf(
                envelope,
                recipientUserUuid,
                installationUuid,
                previewKeyId,
                privateKeyBase64Url,
            )
            if (throwError) error("decrypt failed")
            return result
        }
    }

    private class MemoryDedupe : PushDedupe {
        val seen = LinkedHashSet<String>()
        override fun isDuplicate(key: String): Boolean = key in seen
        override fun remember(key: String) {
            seen.add(key)
        }
    }

    private fun planner(
        decoder: SecurePushPreviewDecoder = FakeDecoder(),
        copy: PushCopy = PushCopy(),
    ) = PushNotificationPlanner(decoder, copy, nowMs = { fixedNow })

    private fun messageData(extra: Map<String, Any?> = emptyMap()): Map<String, Any?> = buildMap {
        put("type", "message")
        put("conversationUuid", conversationUuid)
        put("senderUserUuid", senderUuid)
        putAll(extra)
    }

    private fun secureData(extra: Map<String, Any?> = emptyMap()): Map<String, Any?> = buildMap {
        put("type", "secure_message_v1")
        put("conversationUuid", conversationUuid)
        put("senderUserUuid", senderUuid)
        put("persistedMessageUuid", persistedUuid)
        put("encryptedPreview", "fscpnp1:envelope")
        putAll(extra)
    }

    private fun show(plan: PushPlan): PushNotificationRequest {
        assertTrue("expected Show, got $plan", plan is PushPlan.Show)
        return (plan as PushPlan.Show).request
    }

    @Test
    fun `channels mirror RN ids importance and vibration`() {
        val copy = PushCopy()
        val specs = PushChannels.specs(copy)
        assertEquals(2, specs.size)
        val messages = specs.first { it.id == "messages" }
        assertEquals("Сообщения", messages.name)
        assertEquals(4, messages.importance)
        assertEquals(listOf(0L, 250L, 250L, 250L), messages.vibrationPatternMs)
        val notifications = specs.first { it.id == "notifications" }
        assertEquals("Уведомления", notifications.name)
        assertEquals(3, notifications.importance)
        assertNull(notifications.vibrationPatternMs)
    }

    @Test
    fun `legacy message plan uses allowlisted copy and groups by conversation`() {
        val data = messageData(
            mapOf(
                "title" to "Константин",
                "body" to "Привет",
                "senderAvatarUrl" to "https://cdn.flora-s.net/a.png",
                "persistedMessageUuid" to persistedUuid,
            ),
        )
        val plan = planner().plan(
            PushPayload.parse(data),
            data,
            PushContext(),
        )
        val request = show(plan)
        assertEquals(PushChannels.MESSAGES, request.channelId)
        assertEquals(conversationUuid, request.notificationKey)
        assertEquals(conversationUuid.hashCode(), request.notificationId)
        assertEquals(conversationUuid, request.groupKey)
        assertEquals("Константин", request.title)
        assertEquals("Привет", request.body)
        assertEquals(senderUuid, request.senderUserUuid)
        assertEquals(conversationUuid, request.conversationUuid)
        assertEquals(persistedUuid, request.persistedMessageUuid)
        assertEquals("https://cdn.flora-s.net/a.png", request.avatarUrl)
        assertEquals(PushNotificationKind.MESSAGE, request.kind)
        assertNull(request.previewState)
        assertEquals("flora://messages/$conversationUuid", request.deepLink)
        assertEquals(fixedNow, request.timestampMs)
    }

    @Test
    fun `legacy message defaults and ignored plaintext keys`() {
        val data = mapOf(
            "type" to "message",
            "conversationUuid" to conversationUuid,
            "messagePreview" to "secret preview",
            "text" to "secret text",
            "preview" to "secret preview",
            "title" to "   ",
            "body" to "x".repeat(PushDisplayFields.BODY_MAX_LENGTH + 1),
            "senderAvatarUrl" to "http://cdn.flora-s.net/a.png",
        )
        val intent = PushPayload.parse(data)
        val request = show(planner().plan(intent, data, PushContext()))
        assertEquals("Flora", request.title)
        assertEquals("Новое сообщение", request.body)
        assertNull(request.avatarUrl)
        assertFalse(request.toString().contains("secret"))
        assertFalse(request.toString().contains("Новое сообщение"))
    }

    @Test
    fun `active conversation is suppressed only in foreground`() {
        val data = messageData(mapOf("body" to "hi"))
        val intent = PushPayload.parse(data)
        val foreground = planner().plan(
            intent,
            data,
            PushContext(appForeground = true, activeConversationUuid = conversationUuid.uppercase()),
            MemoryDedupe(),
        )
        assertEquals(PushPlan.Dismiss(listOf(conversationUuid)), foreground)

        val background = show(
            planner().plan(
                intent,
                data,
                PushContext(appForeground = false, activeConversationUuid = conversationUuid),
                MemoryDedupe(),
            ),
        )
        assertEquals("hi", background.body)

        val otherThread = show(
            planner().plan(
                intent,
                data,
                PushContext(
                    appForeground = true,
                    activeConversationUuid = "01900000-0000-7000-8000-0000000000ff",
                ),
                MemoryDedupe(),
            ),
        )
        assertEquals("hi", otherThread.body)
    }

    @Test
    fun `secure preview decrypts with capability owner and private key`() {
        val decoder = FakeDecoder()
        val material = FakeMaterial()
        val request = show(
            planner(decoder).plan(
                PushPayload.parse(secureData()),
                secureData(),
                PushContext(secureMaterial = material),
                MemoryDedupe(),
            ),
        )
        assertEquals(PushNotificationKind.SECURE_MESSAGE, request.kind)
        assertEquals(PushPreviewState.READY, request.previewState)
        assertEquals("Привет из превью", request.body)
        assertEquals(1, decoder.calls)
        assertEquals(
            listOf(
                "fscpnp1:envelope",
                "owner-1",
                "install-1",
                "key-1",
                "private-key-1",
            ),
            decoder.lastArgs,
        )
        assertFalse(request.toString().contains("Привет"))
        assertFalse(request.toString().contains("private-key-1"))
    }

    @Test
    fun `secure preview falls back when disabled missing key or decoder unavailable`() {
        val cases = listOf(
            Triple(FakeMaterial(enabled = false), FakeDecoder(), PushPreviewState.DISABLED),
            Triple(FakeMaterial(capability = null), FakeDecoder(), PushPreviewState.NO_CAPABILITY),
            Triple(FakeMaterial(owner = null), FakeDecoder(), PushPreviewState.NO_CAPABILITY),
            Triple(FakeMaterial(privateKey = null), FakeDecoder(), PushPreviewState.NO_KEY),
            Triple(FakeMaterial(), FakeDecoder(available = false), PushPreviewState.UNAVAILABLE),
        )
        for ((material, decoder, expectedState) in cases) {
            val data = secureData(mapOf("body" to "Новое сообщение"))
            val request = show(
                planner(decoder).plan(
                    PushPayload.parse(data),
                    data,
                    PushContext(secureMaterial = material),
                    MemoryDedupe(),
                ),
            )
            assertEquals(expectedState, request.previewState)
            assertEquals("Новое сообщение", request.body)
            assertEquals(0, decoder.calls)
        }
    }

    @Test
    fun `secure preview failure or blank uses generic encrypted text when body absent`() {
        val failing = FakeDecoder(throwError = true)
        val data = secureData()
        val failed = show(
            planner(failing).plan(
                PushPayload.parse(data),
                data,
                PushContext(secureMaterial = FakeMaterial()),
                MemoryDedupe(),
            ),
        )
        assertEquals(PushPreviewState.FAILED, failed.previewState)
        assertEquals("Зашифрованное сообщение", failed.body)

        val blank = FakeDecoder(result = "   ")
        val blankRequest = show(
            planner(blank).plan(
                PushPayload.parse(data),
                data,
                PushContext(secureMaterial = FakeMaterial()),
                MemoryDedupe(),
            ),
        )
        assertEquals(PushPreviewState.FAILED, blankRequest.previewState)
        assertEquals("Зашифрованное сообщение", blankRequest.body)

        val disabledMaterial = FakeMaterial(enabled = false)
        val disabled = show(
            planner().plan(
                PushPayload.parse(data),
                data,
                PushContext(secureMaterial = disabledMaterial),
                MemoryDedupe(),
            ),
        )
        assertEquals(PushPreviewState.DISABLED, disabled.previewState)
        assertEquals("Зашифрованное сообщение", disabled.body)
    }

    @Test
    fun `secure message without envelope or persisted id is handled safely`() {
        val noEnvelope = mapOf(
            "type" to "secure_message_v1",
            "conversationUuid" to conversationUuid,
            "persistedMessageUuid" to persistedUuid,
        )
        val request = show(
            planner().plan(
                PushPayload.parse(noEnvelope),
                noEnvelope,
                PushContext(secureMaterial = FakeMaterial()),
                MemoryDedupe(),
            ),
        )
        assertEquals(PushPreviewState.NO_ENVELOPE, request.previewState)
        assertEquals("Новое сообщение", request.body)

        val noId = mapOf(
            "type" to "secure_message_v1",
            "conversationUuid" to conversationUuid,
            "encryptedPreview" to "fscpnp1:envelope",
        )
        assertEquals(
            PushPlan.Ignore(PushPlanReason.MISSING_PERSISTED_MESSAGE_ID),
            planner().plan(
                PushPayload.parse(noId),
                noId,
                PushContext(secureMaterial = FakeMaterial()),
                MemoryDedupe(),
            ),
        )

        val oversizedEnvelope = secureData(
            mapOf("encryptedPreview" to "e".repeat(PushDisplayFields.ENVELOPE_MAX_LENGTH + 1)),
        )
        val oversized = show(
            planner().plan(
                PushPayload.parse(oversizedEnvelope),
                oversizedEnvelope,
                PushContext(secureMaterial = FakeMaterial()),
                MemoryDedupe(),
            ),
        )
        assertEquals(PushPreviewState.NO_ENVELOPE, oversized.previewState)
    }

    @Test
    fun `message dedupe forgets duplicates but not suppressed active conversation`() {
        val dedupe = MemoryDedupe()
        val data = messageData(mapOf("body" to "hi", "persistedMessageUuid" to persistedUuid))
        val intent = PushPayload.parse(data)
        val first = show(planner().plan(intent, data, PushContext(), dedupe))
        assertEquals(persistedUuid, first.persistedMessageUuid)
        assertEquals(
            PushPlan.Ignore(PushPlanReason.DUPLICATE_MESSAGE),
            planner().plan(intent, data, PushContext(), dedupe),
        )

        val suppressed = planner().plan(
            intent,
            data,
            PushContext(appForeground = true, activeConversationUuid = conversationUuid),
            dedupe,
        )
        assertTrue(suppressed is PushPlan.Dismiss)

        val legacyData = mapOf(
            "type" to "message",
            "conversationUuid" to conversationUuid,
            "title" to "T",
            "body" to "B",
        )
        val legacy = MemoryDedupe()
        val firstLegacy = planner().plan(
            PushPayload.parse(legacyData),
            legacyData,
            PushContext(),
            legacy,
        )
        assertTrue(firstLegacy is PushPlan.Show)
        assertEquals(
            PushPlan.Ignore(PushPlanReason.DUPLICATE_MESSAGE),
            planner().plan(PushPayload.parse(legacyData), legacyData, PushContext(), legacy),
        )
    }

    @Test
    fun `notification plan routes to notifications and notification dismiss cancels keys`() {
        val data = mapOf(
            "type" to "notification",
            "notificationUuid" to notificationUuid,
            "title" to "Новый лайк",
            "body" to "Кто-то лайкнул пост",
        )
        val request = show(
            planner().plan(
                PushPayload.parse(data),
                data,
                PushContext(scheme = "flora-dev"),
            ),
        )
        assertEquals(PushChannels.NOTIFICATIONS, request.channelId)
        assertEquals(notificationUuid, request.notificationKey)
        assertEquals("Новый лайк", request.title)
        assertEquals("Кто-то лайкнул пост", request.body)
        assertEquals(PushNotificationKind.NOTIFICATION, request.kind)
        assertEquals("flora-dev://notifications", request.deepLink)
        assertEquals(notificationUuid.hashCode(), request.notificationId)
        assertTrue(
            request.deepLink != null &&
                DeepLinkRouter.resolve(request.deepLink!!)?.surfaceId == "notifications",
        )

        val dismissData = mapOf(
            "type" to "notification_dismiss",
            "tag" to "Like:Tag",
            "notificationUuid" to notificationUuid,
        )
        val dismiss = planner().plan(
            PushPayload.parse(dismissData),
            dismissData,
            PushContext(),
        )
        assertEquals(
            PushPlan.Dismiss(listOf("Like:Tag", "like:tag", notificationUuid)),
            dismiss,
        )
    }

    @Test
    fun `app update stays inbox only and invalid payloads map reasons`() {
        val update = mapOf("type" to "app_update", "version" to "0.7.0")
        assertEquals(
            PushPlan.Ignore(PushPlanReason.APP_UPDATE_INBOX_ONLY),
            planner().plan(PushPayload.parse(update), update, PushContext()),
        )
        assertEquals(
            PushPlan.Ignore(PushPlanReason.INVALID_PAYLOAD),
            planner().plan(PushPayload.parse(null), emptyMap<String, Any?>(), PushContext()),
        )
        assertEquals(
            PushPlan.Ignore(PushPlanReason.UNKNOWN_TYPE),
            planner().plan(
                PushPayload.parse(mapOf("type" to "secure_message_v2")),
                mapOf("type" to "secure_message_v2"),
                PushContext(),
            ),
        )
        assertEquals(
            PushPlan.Ignore(PushPlanReason.INVALID_FIELD),
            planner().plan(
                PushPayload.parse(mapOf("type" to "message")),
                mapOf("type" to "message"),
                PushContext(),
            ),
        )
    }

    @Test
    fun `untrusted avatar urls and invalid scheme are rejected`() {
        assertTrue(PushDisplayFields.isTrustedAvatarUrl("https://flora-s.net/avatar.png"))
        assertTrue(PushDisplayFields.isTrustedAvatarUrl("https://cdn.flora-s.net/avatar.png"))
        assertTrue(PushDisplayFields.isTrustedAvatarUrl("https://cdn.flora-s.net:443/avatar.png"))
        assertFalse(PushDisplayFields.isTrustedAvatarUrl("http://cdn.flora-s.net/avatar.png"))
        assertFalse(PushDisplayFields.isTrustedAvatarUrl("https://evil.example/avatar.png"))
        assertFalse(PushDisplayFields.isTrustedAvatarUrl("https://cdn.flora-s.net.evil/avatar.png"))
        assertFalse(PushDisplayFields.isTrustedAvatarUrl("https://user@cdn.flora-s.net/avatar.png"))
        assertFalse(PushDisplayFields.isTrustedAvatarUrl("https://cdn.flora-s.net:8443/avatar.png"))
        assertFalse(PushDisplayFields.isTrustedAvatarUrl("https://cdn.flora-s.net/a b.png"))
        assertFalse(PushDisplayFields.isTrustedAvatarUrl(null))

        val data = secureData()
        val request = show(
            planner().plan(
                PushPayload.parse(data),
                data,
                PushContext(
                    secureMaterial = FakeMaterial(),
                    scheme = "evil",
                ),
            ),
        )
        assertEquals("flora://messages/$conversationUuid", request.deepLink)
    }
}
