package social.flora.platform.system.cache

import java.security.MessageDigest

/** Bounded disk cache configuration. */
data class DiskCacheLimits(
    val maxBytes: Long = DiskCachePolicy.DEFAULT_MAX_BYTES,
    val maxEntries: Int = DiskCachePolicy.DEFAULT_MAX_ENTRIES,
    val maxAgeMs: Long = DiskCachePolicy.DEFAULT_MAX_AGE_MS,
)

/** One tracked cache file. */
data class DiskCacheEntry(
    val key: String,
    val sizeBytes: Long,
    val lastUsedMs: Long,
)

data class DiskCacheStats(
    val entries: Int,
    val totalBytes: Long,
    val maxBytes: Long,
    val maxEntries: Int,
)

/**
 * Pure disk-cache policy (P5-5), porting the limits used by the RN caches:
 * `frc_image_cache.ts` (`DEFAULT_MAX_BYTES = 192 MiB`,
 * `DEFAULT_MAX_ENTRIES = 2000`, oldest `lastUsed` eviction with leased/pinned
 * protection) and `chat_disk_cache_core.ts` (thread index LRU cap 64, snapshot
 * freshness TTL 14 days, conversations/groups/messages caps).
 */
object DiskCachePolicy {
    const val DEFAULT_CACHE_DIRECTORY = "flora_disk_cache"

    /** D1 preload snapshots (server-visible data, private cacheDir). */
    const val DATA_CACHE_DIRECTORY = "flora_data_cache"

    /** `frc_image_cache.ts` defaults. */
    const val DEFAULT_MAX_BYTES = 192L * 1024L * 1024L
    const val DEFAULT_MAX_ENTRIES = 2000

    /** `chat_disk_cache_core.ts` caps. */
    const val CHAT_DISK_SCHEMA_VERSION = 1
    const val CHAT_DISK_MAX_CONVERSATIONS = 60
    const val CHAT_DISK_MAX_GROUPS = 40
    const val CHAT_DISK_MAX_THREADS = 64
    const val CHAT_DISK_MAX_THREAD_MESSAGES = 40
    const val CHAT_DISK_THREAD_TTL_MS = 14L * 24 * 60 * 60 * 1000L

    const val DEFAULT_MAX_AGE_MS = CHAT_DISK_THREAD_TTL_MS

    /** Cache directories cleared on logout / local wipe (all transient by definition). */
    val WIPE_CACHE_DIRECTORIES: List<String> = listOf(
        DEFAULT_CACHE_DIRECTORY,
        DATA_CACHE_DIRECTORY,
        "flora_media",
        "flora_files",
        "flora_camera",
    )

    /** SHA-256 based file name: keys are URLs/paths, never trusted as path segments. */
    fun storageFileName(key: String): String {
        val digest = MessageDigest.getInstance("SHA-256")
        val bytes = digest.digest(key.toByteArray(Charsets.UTF_8))
        val hex = StringBuilder(bytes.size * 2)
        for (byte in bytes) {
            val value = byte.toInt() and 0xFF
            hex.append(HEX[value shr 4])
            hex.append(HEX[value and 0x0F])
        }
        return hex.toString() + ".bin"
    }

    private const val HEX = "0123456789abcdef"
}

/**
 * In-memory LRU index of on-disk files: tracks size and `lastUsedMs`, evicts
 * expired entries (TTL) first, then the least recently used entries while over
 * the entry or byte budget. Pinned entries (leased/on-screen files in RN) are
 * never evicted. All methods are thread-safe; callers map keys back to files.
 */
class DiskCacheIndex(limits: DiskCacheLimits = DiskCacheLimits()) {
    private val entries = LinkedHashMap<String, DiskCacheEntry>()
    private var limits: DiskCacheLimits = limits

    var totalBytes: Long = 0L
        private set

    @Synchronized
    fun size(): Int = entries.size

    @Synchronized
    fun entries(): List<DiskCacheEntry> = entries.values.toList()

    @Synchronized
    fun entry(key: String): DiskCacheEntry? = entries[key]

    @Synchronized
    fun limits(): DiskCacheLimits = limits

    @Synchronized
    fun updateLimits(next: DiskCacheLimits) {
        limits = next
    }

    /** Replaces the index from a directory scan without pruning. */
    @Synchronized
    fun restore(restored: List<DiskCacheEntry>) {
        entries.clear()
        totalBytes = 0L
        for (entry in restored) {
            val safeSize = entry.sizeBytes.coerceAtLeast(0L)
            entries[entry.key] = entry.copy(sizeBytes = safeSize)
            totalBytes += safeSize
        }
    }

    @Synchronized
    fun touch(key: String, nowMs: Long): Boolean {
        val current = entries[key] ?: return false
        entries[key] = current.copy(lastUsedMs = nowMs)
        return true
    }

    /**
     * Inserts or replaces [key] and prunes to the budget. Returns the evicted
     * keys in eviction order so the caller can delete their files.
     */
    @Synchronized
    fun put(
        key: String,
        sizeBytes: Long,
        nowMs: Long,
        pinnedKeys: Set<String> = emptySet(),
    ): List<String> {
        val safeSize = sizeBytes.coerceAtLeast(0L)
        entries.remove(key)?.let { totalBytes -= it.sizeBytes }
        entries[key] = DiskCacheEntry(key, safeSize, nowMs)
        totalBytes += safeSize
        return prune(nowMs, pinnedKeys)
    }

    @Synchronized
    fun remove(key: String): DiskCacheEntry? {
        val removed = entries.remove(key) ?: return null
        totalBytes -= removed.sizeBytes
        return removed
    }

    @Synchronized
    fun clear() {
        entries.clear()
        totalBytes = 0L
    }

    /**
     * Evicts entries older than `maxAgeMs` (when positive), then entries in
     * least-recently-used order until both caps hold. Pinned keys are skipped;
     * when every remaining entry is pinned the prune stops early, matching the
     * RN `if (victimKey === null) break` behaviour.
     */
    @Synchronized
    fun prune(
        nowMs: Long,
        pinnedKeys: Set<String> = emptySet(),
    ): List<String> {
        val evicted = mutableListOf<String>()
        if (limits.maxAgeMs > 0L) {
            val cutoff = nowMs - limits.maxAgeMs
            val expired = entries.values
                .filter { it.key !in pinnedKeys && it.lastUsedMs < cutoff }
                .sortedBy { it.lastUsedMs }
            for (entry in expired) {
                entries.remove(entry.key)
                totalBytes -= entry.sizeBytes
                evicted.add(entry.key)
            }
        }
        while (entries.size > limits.maxEntries || totalBytes > limits.maxBytes) {
            var victim: DiskCacheEntry? = null
            for (entry in entries.values) {
                if (entry.key in pinnedKeys) continue
                if (victim == null || entry.lastUsedMs < victim.lastUsedMs) {
                    victim = entry
                }
            }
            if (victim == null) break
            entries.remove(victim.key)
            totalBytes -= victim.sizeBytes
            evicted.add(victim.key)
        }
        return evicted
    }

    @Synchronized
    fun stats(): DiskCacheStats = DiskCacheStats(
        entries = entries.size,
        totalBytes = totalBytes,
        maxBytes = limits.maxBytes,
        maxEntries = limits.maxEntries,
    )
}
