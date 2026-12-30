package social.flora.platform

import java.net.URI
import java.util.Locale

/** User-visible fallback strings; the app resolves them from i18n catalogs. */
data class PushCopy(
    val appName: String = "Flora",
    val newMessage: String = "Новое сообщение",
    val encryptedMessage: String = "Зашифрованное сообщение",
    val messagesChannelName: String = "Сообщения",
    val notificationsChannelName: String = "Уведомления",
    val localUserName: String = "Вы",
)

data class PushChannelSpec(
    val id: String,
    val name: String,
    val importance: Int,
    val vibrationPatternMs: List<Long>?,
)

/** Android notification channels (`messages` high, `notifications` default). */
object PushChannels {
    const val MESSAGES = "messages"
    const val NOTIFICATIONS = "notifications"

    const val IMPORTANCE_HIGH = 4
    const val IMPORTANCE_DEFAULT = 3

    val MESSAGE_VIBRATION_PATTERN: List<Long> = listOf(0L, 250L, 250L, 250L)

    fun specs(copy: PushCopy): List<PushChannelSpec> = listOf(
        PushChannelSpec(
            id = MESSAGES,
            name = copy.messagesChannelName,
            importance = IMPORTANCE_HIGH,
            vibrationPatternMs = MESSAGE_VIBRATION_PATTERN,
        ),
        PushChannelSpec(
            id = NOTIFICATIONS,
            name = copy.notificationsChannelName,
            importance = IMPORTANCE_DEFAULT,
            vibrationPatternMs = null,
        ),
    )
}

enum class PushPreviewState {
    READY,
    DISABLED,
    NO_CAPABILITY,
    NO_KEY,
    NO_ENVELOPE,
    UNAVAILABLE,
    FAILED,
}

/**
 * Seam for decrypting a secure push preview before display. The Android
 * implementation delegates to the packaged FSCP native preview helper; when it
 * is unavailable the notification falls back to generic text.
 */
interface SecurePushPreviewDecoder {
    val available: Boolean

    fun openPreview(
        envelope: String,
        recipientUserUuid: String,
        installationUuid: String,
        previewKeyId: String,
        privateKeyBase64Url: String,
    ): String?
}

object UnavailableSecurePushPreviewDecoder : SecurePushPreviewDecoder {
    override val available: Boolean = false

    override fun openPreview(
        envelope: String,
        recipientUserUuid: String,
        installationUuid: String,
        previewKeyId: String,
        privateKeyBase64Url: String,
    ): String? = null
}

/** Bounded, allowlisted display fields for a push payload (never keys/secrets). */
data class PushMessageDisplay(
    val title: String?,
    val body: String?,
    val persistedMessageUuid: String?,
    val encryptedPreview: String?,
    val avatarUrl: String?,
    val tag: String?,
)

/**
 * Reads only display-safe, bounded fields from a push payload. Legacy or
 * foreign preview fields (`messagePreview`, `text`, `preview`) are ignored;
 * `encryptedPreview` is only passed to the native decoder.
 */
object PushDisplayFields {
    const val TITLE_MAX_LENGTH = 128
    const val BODY_MAX_LENGTH = 1024
    const val ENVELOPE_MAX_LENGTH = 4096
    const val AVATAR_URL_MAX_LENGTH = 512

    private val CONTROL_CHAR_PATTERN = Regex("[\\u0000-\\u001F\\u007F]")
    private val UUID_PATTERN = Regex(
        "^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$",
        RegexOption.IGNORE_CASE,
    )

    fun readMessageDisplay(data: Map<*, *>): PushMessageDisplay = PushMessageDisplay(
        title = bounded(data, "title", TITLE_MAX_LENGTH),
        body = bounded(data, "body", BODY_MAX_LENGTH),
        persistedMessageUuid = normalizedUuid(data["persistedMessageUuid"]),
        encryptedPreview = bounded(data, "encryptedPreview", ENVELOPE_MAX_LENGTH),
        avatarUrl = bounded(data, "senderAvatarUrl", AVATAR_URL_MAX_LENGTH)
            ?.takeIf { isTrustedAvatarUrl(it) },
        tag = readTag(data),
    )

    fun readTag(data: Map<*, *>): String? = bounded(data, "tag", PushPayload.TAG_MAX_LENGTH)

    /**
     * Same trusted-host rule as the native module: HTTPS, no userinfo, no
     * custom port, host `flora-s.net` or a subdomain.
     */
    fun isTrustedAvatarUrl(raw: String?): Boolean {
        if (raw == null) return false
        if (raw.isEmpty() || raw.length > AVATAR_URL_MAX_LENGTH) return false
        if (raw.trim() != raw) return false
        if (raw.any { it.code < 0x20 || it.code == 0x7F || it.isWhitespace() }) return false
        val uri = runCatching { URI(raw) }.getOrNull() ?: return false
        if (uri.scheme != "https") return false
        if (uri.rawUserInfo != null) return false
        if (uri.port != -1 && uri.port != 443) return false
        val host = uri.host?.lowercase(Locale.ROOT) ?: return false
        return host == "flora-s.net" || host.endsWith(".flora-s.net")
    }

    private fun bounded(data: Map<*, *>, key: String, maxLength: Int): String? {
        val raw = data[key] ?: return null
        if (raw !is String) return null
        val value = raw.trim()
        if (value.isEmpty() || value.length > maxLength) return null
        if (CONTROL_CHAR_PATTERN.containsMatchIn(value)) return null
        return value
    }

    private fun normalizedUuid(raw: Any?): String? {
        if (raw !is String) return null
        val value = raw.trim()
        if (!UUID_PATTERN.matches(value)) return null
        return value.lowercase(Locale.ROOT)
    }
}

enum class PushNotificationKind { MESSAGE, SECURE_MESSAGE, NOTIFICATION }

/**
 * Notification content handed to the Android notification manager. `toString`
 * intentionally omits title/body/sender so payload content cannot leak into
 * logs through string interpolation.
 */
data class PushNotificationRequest(
    val channelId: String,
    val notificationKey: String,
    val notificationId: Int,
    val groupKey: String?,
    val title: String,
    val body: String,
    val senderUserUuid: String?,
    val conversationUuid: String?,
    val persistedMessageUuid: String?,
    val avatarUrl: String?,
    val deepLink: String?,
    val kind: PushNotificationKind,
    val previewState: PushPreviewState?,
    val timestampMs: Long,
) {
    override fun toString(): String =
        "PushNotificationRequest(channelId=$channelId, notificationKey=$notificationKey, " +
            "kind=$kind, previewState=$previewState)"
}

enum class PushPlanReason {
    INVALID_PAYLOAD,
    UNKNOWN_TYPE,
    INVALID_FIELD,
    DUPLICATE_MESSAGE,
    MISSING_PERSISTED_MESSAGE_ID,
    APP_UPDATE_INBOX_ONLY,
}

sealed interface PushPlan {
    data class Show(val request: PushNotificationRequest) : PushPlan
    data class Dismiss(val keys: List<String>) : PushPlan
    data class Ignore(val reason: PushPlanReason) : PushPlan
}

/** Process state near the notification decision point. */
data class PushContext(
    val appForeground: Boolean = false,
    val activeConversationUuid: String? = null,
    val secureMaterial: SecurePushMaterial? = null,
    val scheme: String = DeepLinkRouter.SCHEME,
)

/** Deep links built by the push service (same allowlist as inbound links). */
object PushDeepLinks {
    fun schemeForPackage(packageName: String): String =
        if (packageName.endsWith(".dev")) DeepLinkRouter.DEV_SCHEME else DeepLinkRouter.SCHEME

    fun messageThread(packageName: String, conversationUuid: String): String =
        messageThreadForScheme(schemeForPackage(packageName), conversationUuid)

    fun messageThreadForScheme(scheme: String, conversationUuid: String): String =
        "${allowedScheme(scheme)}://messages/${conversationUuid.lowercase(Locale.ROOT)}"

    fun notifications(packageName: String): String =
        notificationsForScheme(schemeForPackage(packageName))

    fun notificationsForScheme(scheme: String): String = "${allowedScheme(scheme)}://notifications"

    private fun allowedScheme(scheme: String): String =
        if (scheme in DeepLinkValidator.FLORA_DEEP_LINK_SCHEMES) scheme else DeepLinkRouter.SCHEME
}

/**
 * Pure notification planner (port of the native messaging service + RN
 * foreground policy):
 * - message pushes for the active conversation while foreground are dropped;
 * - message pushes are deduped by persisted message id (or a content hash for
 *   legacy payloads) and grouped by conversation;
 * - secure previews are decrypted only when capability, owner key and the
 *   native decoder are available; otherwise a generic fallback is shown;
 * - notification_dismiss cancels, app_update stays inbox-only.
 */
class PushNotificationPlanner(
    private val decoder: SecurePushPreviewDecoder,
    private val copy: PushCopy = PushCopy(),
    private val nowMs: () -> Long = { System.currentTimeMillis() },
) {
    fun plan(
        intent: PushPayloadIntent,
        data: Map<*, *>,
        context: PushContext,
        dedupe: PushDedupe? = null,
    ): PushPlan = when (intent) {
        is PushPayloadIntent.Message -> planMessage(intent, data, context, dedupe)
        is PushPayloadIntent.Notification -> planNotification(intent, data, context)
        is PushPayloadIntent.NotificationDismiss -> planDismiss(intent)
        is PushPayloadIntent.AppUpdate -> PushPlan.Ignore(PushPlanReason.APP_UPDATE_INBOX_ONLY)
        is PushPayloadIntent.Ignore -> PushPlan.Ignore(
            when (intent.reason) {
                PushIgnoreReason.NOT_OBJECT -> PushPlanReason.INVALID_PAYLOAD
                PushIgnoreReason.UNKNOWN_TYPE -> PushPlanReason.UNKNOWN_TYPE
                PushIgnoreReason.INVALID_FIELD -> PushPlanReason.INVALID_FIELD
            },
        )
    }

    private fun planMessage(
        intent: PushPayloadIntent.Message,
        data: Map<*, *>,
        context: PushContext,
        dedupe: PushDedupe?,
    ): PushPlan {
        val conversation = intent.conversationUuid
        val active = context.activeConversationUuid
            ?.trim()
            ?.lowercase(Locale.ROOT)
            ?.takeIf { it.isNotEmpty() }
        if (context.appForeground && active == conversation) {
            return PushPlan.Dismiss(listOf(conversation))
        }

        val secure = PushPayload.isSecureMessage(data)
        val display = PushDisplayFields.readMessageDisplay(data)
        val dedupeId = if (secure) {
            display.persistedMessageUuid
                ?: return PushPlan.Ignore(PushPlanReason.MISSING_PERSISTED_MESSAGE_ID)
        } else {
            display.persistedMessageUuid
                ?: "$conversation:${display.title.orEmpty()}:${display.body.orEmpty()}"
        }
        if (dedupe?.isDuplicate(dedupeId) == true) {
            return PushPlan.Ignore(PushPlanReason.DUPLICATE_MESSAGE)
        }

        val title = display.title ?: copy.appName
        val body: String
        val previewState: PushPreviewState?
        if (secure) {
            val resolved = resolveSecurePreview(display, context.secureMaterial)
            body = resolved.first
            previewState = resolved.second
        } else {
            body = display.body ?: copy.newMessage
            previewState = null
        }

        val request = PushNotificationRequest(
            channelId = PushChannels.MESSAGES,
            notificationKey = conversation,
            notificationId = conversation.hashCode(),
            groupKey = conversation,
            title = title,
            body = body,
            senderUserUuid = intent.senderUserUuid,
            conversationUuid = conversation,
            persistedMessageUuid = display.persistedMessageUuid,
            avatarUrl = display.avatarUrl,
            deepLink = PushDeepLinks.messageThreadForScheme(context.scheme, conversation),
            kind = if (secure) PushNotificationKind.SECURE_MESSAGE else PushNotificationKind.MESSAGE,
            previewState = previewState,
            timestampMs = nowMs(),
        )
        dedupe?.remember(dedupeId)
        return PushPlan.Show(request)
    }

    private fun resolveSecurePreview(
        display: PushMessageDisplay,
        material: SecurePushMaterial?,
    ): Pair<String, PushPreviewState> {
        val envelope = display.encryptedPreview
        if (envelope == null) {
            return (display.body ?: copy.newMessage) to PushPreviewState.NO_ENVELOPE
        }
        val fallback = display.body ?: copy.encryptedMessage
        if (material == null || !material.previewsEnabled()) {
            return fallback to PushPreviewState.DISABLED
        }
        val capability = material.capability()
            ?: return fallback to PushPreviewState.NO_CAPABILITY
        val owner = material.ownerUserUuid()
            ?: return fallback to PushPreviewState.NO_CAPABILITY
        val privateKey = material.readPrivateKey()
            ?: return fallback to PushPreviewState.NO_KEY
        if (!decoder.available) return fallback to PushPreviewState.UNAVAILABLE
        val plaintext = runCatching {
            decoder.openPreview(
                envelope = envelope,
                recipientUserUuid = owner,
                installationUuid = capability.installationUuid,
                previewKeyId = capability.previewKeyId,
                privateKeyBase64Url = privateKey,
            )
        }.getOrNull()?.trim().orEmpty()
        if (plaintext.isEmpty()) return fallback to PushPreviewState.FAILED
        return plaintext to PushPreviewState.READY
    }

    private fun planNotification(
        intent: PushPayloadIntent.Notification,
        data: Map<*, *>,
        context: PushContext,
    ): PushPlan {
        val display = PushDisplayFields.readMessageDisplay(data)
        val key = intent.notificationUuid ?: display.tag ?: "flora_social"
        val request = PushNotificationRequest(
            channelId = PushChannels.NOTIFICATIONS,
            notificationKey = key,
            notificationId = key.hashCode(),
            groupKey = "social",
            title = display.title ?: copy.appName,
            body = display.body.orEmpty(),
            senderUserUuid = null,
            conversationUuid = null,
            persistedMessageUuid = null,
            avatarUrl = display.avatarUrl,
            deepLink = PushDeepLinks.notificationsForScheme(context.scheme),
            kind = PushNotificationKind.NOTIFICATION,
            previewState = null,
            timestampMs = nowMs(),
        )
        return PushPlan.Show(request)
    }

    private fun planDismiss(intent: PushPayloadIntent.NotificationDismiss): PushPlan {
        val keys = LinkedHashSet<String>()
        intent.tag?.let {
            keys.add(it)
            keys.add(it.lowercase(Locale.ROOT))
        }
        intent.notificationUuid?.let { keys.add(it) }
        return if (keys.isEmpty()) {
            PushPlan.Ignore(PushPlanReason.INVALID_FIELD)
        } else {
            PushPlan.Dismiss(keys.toList())
        }
    }
}
