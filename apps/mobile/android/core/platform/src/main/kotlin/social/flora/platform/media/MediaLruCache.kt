package social.flora.platform.media

/**
 * Small access-order LRU with optional weight budget. Pure JVM so the media
 * loader's memory cache is testable without Android's `LruCache`.
 */
class MediaLruCache<K : Any, V : Any>(
    private val maxEntries: Int,
    private val maxWeightBytes: Long,
    private val weigh: (V) -> Long = { 0L },
    private val onEvict: ((K, V) -> Unit)? = null,
) {
    private val entries = LinkedHashMap<K, V>(16, 0.75f, true)
    private var totalWeightBytes: Long = 0L

    @Synchronized
    fun get(key: K): V? = entries[key]

    @Synchronized
    fun put(key: K, value: V) {
        if (maxEntries <= 0) return
        entries.remove(key)?.let { previous ->
            totalWeightBytes -= weigh(previous).coerceAtLeast(0L)
        }
        entries[key] = value
        totalWeightBytes += weigh(value).coerceAtLeast(0L)
        while (entries.isNotEmpty() && (entries.size > maxEntries || totalWeightBytes > maxWeightBytes)) {
            val iterator = entries.entries.iterator()
            val eldest = iterator.next()
            iterator.remove()
            totalWeightBytes -= weigh(eldest.value).coerceAtLeast(0L)
            onEvict?.invoke(eldest.key, eldest.value)
        }
    }

    @Synchronized
    fun remove(key: K): V? {
        val removed = entries.remove(key) ?: return null
        totalWeightBytes -= weigh(removed).coerceAtLeast(0L)
        return removed
    }

    @Synchronized
    fun clear() {
        entries.clear()
        totalWeightBytes = 0L
    }

    @Synchronized
    fun size(): Int = entries.size

    @Synchronized
    fun totalWeightBytes(): Long = totalWeightBytes
}
