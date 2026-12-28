package social.flora.mobile.preload

import java.security.MessageDigest
import java.util.Locale

/**
 * Pure background preload policy (documents/preload/android.md §7): work
 * names/tags, per-run request budget and the bounded retry rule.
 */
object BackgroundPreloadPolicy {
    const val TAG = "flora-preload"
    const val PERIODIC_WORK_NAME = "flora-preload-periodic"
    const val CHAT_WARM_PREFIX = "flora-chat-warm:"
    const val MAX_REQUESTS_PER_RUN = 8
    const val RUN_TIMEOUT_MS = 15_000L
    const val PERIOD_HOURS = 6L
    const val FLEX_MINUTES = 30L
    const val MAX_ATTEMPTS = 2

    /** Periodic refresh order: chats, then feed, people, communities, music. */
    val periodicKeyOrder: List<String> = listOf(
        FloraPreloadKeys.MESSAGES_CONVERSATIONS,
        FloraPreloadKeys.MESSAGES_GROUPS,
        FloraPreloadKeys.MESSAGES_OVERLAY,
        FloraPreloadKeys.feed("recommendations"),
        FloraPreloadKeys.feed("subscriptions"),
        FloraPreloadKeys.PEOPLE_RECOMMENDED,
        FloraPreloadKeys.COMMUNITIES_RECOMMENDED,
        FloraPreloadKeys.COMMUNITIES_OWNED,
        FloraPreloadKeys.MUSIC_LIBRARY,
        FloraPreloadKeys.MUSIC_PLAYLISTS,
    )

    /** Only D1 snapshots that already exist are refreshed; hard cap per run. */
    fun periodicRefreshKeys(existing: Set<String>): List<String> =
        periodicKeyOrder.filter { it in existing }.take(MAX_REQUESTS_PER_RUN)

    /** Unique chat-warm work name without exposing the raw conversation uuid. */
    fun chatWarmWorkName(conversationUuid: String): String {
        val normalized = conversationUuid.trim().lowercase(Locale.ROOT)
        val digest = MessageDigest.getInstance("SHA-256").digest(normalized.toByteArray(Charsets.UTF_8))
        val hex = StringBuilder(16)
        for (index in 0 until 8) {
            val value = digest[index].toInt() and 0xFF
            hex.append(HEX[value shr 4])
            hex.append(HEX[value and 0x0F])
        }
        return CHAT_WARM_PREFIX + hex
    }

    /** Only one retry on a transient failure (`runAttemptCount < 2`). */
    fun shouldRetry(runAttemptCount: Int): Boolean = runAttemptCount < MAX_ATTEMPTS

    private const val HEX = "0123456789abcdef"
}
