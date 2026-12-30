package social.flora.platform.system.cache

import java.util.Locale

/** One thread-index row persisted by the chat disk snapshot. */
data class ThreadIndexEntry(
    val conversationUuid: String,
    val kind: String,
    val touchedAt: Long,
)

/**
 * Pure port of the LRU/TTL helpers of `apps/mobile/lib/chat_disk_cache_core.ts`:
 * 64 threads max, 14-day snapshot freshness, case-insensitive conversation
 * UUID dedup keeping the newest `touchedAt`.
 */
object ChatDiskCachePolicy {
    const val MAX_CONVERSATIONS = DiskCachePolicy.CHAT_DISK_MAX_CONVERSATIONS
    const val MAX_GROUPS = DiskCachePolicy.CHAT_DISK_MAX_GROUPS
    const val MAX_THREADS = DiskCachePolicy.CHAT_DISK_MAX_THREADS
    const val MAX_THREAD_MESSAGES = DiskCachePolicy.CHAT_DISK_MAX_THREAD_MESSAGES
    const val THREAD_TTL_MS = DiskCachePolicy.CHAT_DISK_THREAD_TTL_MS

    data class PrunedThreads(
        val keep: List<ThreadIndexEntry>,
        val evict: List<ThreadIndexEntry>,
    )

    fun isThreadSnapshotFresh(
        updatedAt: Long,
        nowMs: Long,
        ttlMs: Long = THREAD_TTL_MS,
    ): Boolean = updatedAt > 0L && nowMs - updatedAt <= ttlMs

    fun pruneThreadIndex(
        entries: List<ThreadIndexEntry>,
        maxThreads: Int = MAX_THREADS,
    ): PrunedThreads {
        val best = LinkedHashMap<String, ThreadIndexEntry>()
        for (entry in entries) {
            val key = entry.conversationUuid.trim().lowercase(Locale.ROOT)
            if (key.isEmpty()) continue
            val previous = best[key]
            if (previous == null || entry.touchedAt > previous.touchedAt) {
                best[key] = entry
            }
        }
        val sorted = best.values.sortedByDescending { it.touchedAt }
        return PrunedThreads(
            keep = sorted.take(maxThreads),
            evict = sorted.drop(maxThreads),
        )
    }

    fun touchThreadIndex(
        entries: List<ThreadIndexEntry>,
        entry: ThreadIndexEntry,
        maxThreads: Int = MAX_THREADS,
    ): PrunedThreads = pruneThreadIndex(entries + entry, maxThreads)

    fun sanitizeThreadTail(items: List<String>, maxItems: Int = MAX_THREAD_MESSAGES): List<String> {
        if (items.size <= maxItems) return items
        return items.takeLast(maxItems)
    }

    fun sanitizeConversations(items: List<String>, maxItems: Int = MAX_CONVERSATIONS): List<String> =
        items.take(maxItems)

    fun sanitizeGroups(items: List<String>, maxItems: Int = MAX_GROUPS): List<String> =
        items.take(maxItems)
}
