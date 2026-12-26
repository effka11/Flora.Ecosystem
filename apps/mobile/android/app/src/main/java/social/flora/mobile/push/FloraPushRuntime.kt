package social.flora.mobile.push

import android.content.Context
import java.util.Locale
import social.flora.mobile.feature.messages.FscpPreviewStatus
import social.flora.platform.PlatformFscpPreviewDecoder
import social.flora.platform.PushContext
import social.flora.platform.PushCopy
import social.flora.platform.PushDeepLinks
import social.flora.platform.PushDedupeStore
import social.flora.platform.PushNotificationPlanner
import social.flora.platform.PushPreviewState
import social.flora.platform.PushTokenStore
import social.flora.platform.SecurePushKeyStore
import social.flora.i18n.FloraI18nLoader
import social.flora.i18n.FloraI18nStrings

/**
 * Process-scoped push state shared by the debug shell activity, the messages
 * thread and [FloraPushMessagingService]. Presence lives in memory so a cold
 * start triggered by FCM never reuses a stale "foreground"/"active chat" flag
 * persisted before the process died; the key store mirrors the same values for
 * the platform contract.
 */
object FloraPushRuntime {
    @Volatile private var appContext: Context? = null
    @Volatile private var keyStore: SecurePushKeyStore? = null
    @Volatile private var dedupeStore: PushDedupeStore? = null
    @Volatile private var tokenStore: PushTokenStore? = null

    @Volatile private var appForeground: Boolean = false
    @Volatile private var activeConversationUuid: String? = null
    @Volatile private var lastThreadPreview: FscpPreviewStatus? = null
    @Volatile private var lastPushPreview: PushPreviewState? = null

    private val copyLock = Any()
    private var cachedCopy: Pair<String, PushCopy>? = null

    fun attach(context: Context) {
        val app = context.applicationContext ?: context
        appContext = app
        if (keyStore != null) return
        synchronized(this) {
            if (keyStore == null) {
                keyStore = SecurePushKeyStore.android(app)
                dedupeStore = PushDedupeStore.android(app)
                tokenStore = PushTokenStore.android(app)
            }
        }
    }

    fun setAppForeground(context: Context, foreground: Boolean) {
        attach(context)
        appForeground = foreground
        keyStore?.setAppForeground(foreground)
    }

    fun isAppForeground(): Boolean = appForeground

    fun setActiveConversation(conversationUuid: String?) {
        val normalized = conversationUuid?.trim()?.lowercase(Locale.ROOT).orEmpty()
        val next = normalized.takeIf { it.isNotEmpty() }
        activeConversationUuid = next
        keyStore?.setActiveConversation(next)
    }

    /**
     * Drops session-scoped push state and the per-owner preview key material on
     * sign-out / account switch (RN `clearSecurePushMaterial` + presence reset).
     */
    fun clearSessionState(context: Context) {
        attach(context)
        activeConversationUuid = null
        lastThreadPreview = null
        lastPushPreview = null
        keyStore?.clear()
    }

    fun clearActiveConversation(expected: String?) {
        val normalized = expected?.trim()?.lowercase(Locale.ROOT).orEmpty()
        if (normalized.isNotEmpty() && activeConversationUuid == normalized) {
            setActiveConversation(null)
        }
    }

    fun activeConversationUuid(): String? = activeConversationUuid

    /** Preview status observed in the open thread (`FscpController` vocabulary). */
    fun setFscpPreviewStatus(status: FscpPreviewStatus?) {
        lastThreadPreview = status
    }

    fun fscpPreviewStatus(): FscpPreviewStatus? = lastThreadPreview

    /** Preview outcome of the last secure push handled by the service. */
    fun recordPushPreviewState(state: PushPreviewState?) {
        lastPushPreview = state
    }

    fun pushPreviewState(): PushPreviewState? = lastPushPreview

    fun fscpStatusFor(state: PushPreviewState?): FscpPreviewStatus? = when (state) {
        null -> null
        PushPreviewState.READY -> FscpPreviewStatus.READY
        PushPreviewState.FAILED -> FscpPreviewStatus.FAILED
        PushPreviewState.DISABLED,
        PushPreviewState.NO_CAPABILITY,
        PushPreviewState.NO_KEY,
        PushPreviewState.NO_ENVELOPE,
        PushPreviewState.UNAVAILABLE,
        -> FscpPreviewStatus.UNAVAILABLE
    }

    fun pushContext(context: Context): PushContext {
        attach(context)
        val app = context.applicationContext ?: context
        return PushContext(
            appForeground = appForeground,
            activeConversationUuid = activeConversationUuid,
            secureMaterial = keyStore,
            scheme = PushDeepLinks.schemeForPackage(app.packageName),
        )
    }

    fun planner(context: Context): PushNotificationPlanner {
        val app = context.applicationContext ?: context
        return PushNotificationPlanner(
            decoder = PlatformFscpPreviewDecoder,
            copy = pushCopy(app),
        )
    }

    fun dedupe(context: Context): PushDedupeStore {
        attach(context)
        return dedupeStore ?: PushDedupeStore.android(context)
    }

    fun tokenStore(context: Context): PushTokenStore {
        attach(context)
        return tokenStore ?: PushTokenStore.android(context)
    }

    fun keyStore(context: Context): SecurePushKeyStore {
        attach(context)
        return keyStore ?: SecurePushKeyStore.android(context)
    }

    @Suppress("unused")
    fun appContext(): Context? = appContext

    fun pushCopy(context: Context): PushCopy {
        val app = context.applicationContext ?: context
        val language = when (Locale.getDefault().language.lowercase(Locale.ROOT)) {
            "en" -> "en"
            "ar" -> "ar"
            else -> "ru"
        }
        cachedCopy?.let { (cachedLanguage, copy) ->
            if (cachedLanguage == language) return copy
        }
        val i18n = runCatching { FloraI18nLoader.fromAssets(app) }.getOrNull()
            ?: return PushCopy().also { cacheCopy(language, it) }
        val strings = FloraI18nStrings(i18n, language)
        fun text(key: String, fallback: String): String =
            strings.get(key).let { if (it == key) fallback else it }
        val copy = PushCopy(
            appName = text("site.name", "Flora"),
            newMessage = text("mobile.push.new_message", "Новое сообщение"),
            encryptedMessage = text(
                "messaging.chat.locked_preview",
                "Зашифрованное сообщение",
            ),
            messagesChannelName = text("mobile.messages.title", "Сообщения"),
            notificationsChannelName = text("mobile.notifications.title", "Уведомления"),
            localUserName = text("mobile.common.you", "Вы"),
        )
        cacheCopy(language, copy)
        return copy
    }

    private fun cacheCopy(language: String, copy: PushCopy) {
        synchronized(copyLock) { cachedCopy = language to copy }
    }
}
