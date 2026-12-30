package social.flora.mobile.preload

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive

/** Receives successful L1 mutations so D1 snapshots can write through. */
interface FloraDataCacheListener {
    fun onPut(key: String, value: Any) {}
    fun onInvalidate(key: String) {}
    fun onInvalidatePrefix(prefix: String) {}
    fun onClear() {}
}

/** In-memory, session-scoped LRU. A flight belongs to its initiating coroutine. */
class FloraDataCache private constructor(
    private val clock: () -> Long,
    private val enabled: Boolean,
    private val listener: FloraDataCacheListener?,
) {
    constructor(clock: () -> Long = { System.currentTimeMillis() }) : this(clock, true, null)

    private data class Entry(val value: Any, val at: Long)
    private val lock = Any()
    private val entries = LinkedHashMap<String, Entry>(MAX_ENTRIES, 0.75f, true)
    private val searchEntries = LinkedHashMap<String, Entry>(MAX_SEARCH_ENTRIES, 0.75f, true)
    private val flights = mutableMapOf<String, CompletableDeferred<Any?>>()
    private val searchHistory = mutableMapOf<String, LinkedHashSet<String>>()
    private val lastSearch = mutableMapOf<String, Pair<String, Long>>()

    suspend fun <T : Any> fetch(
        key: String,
        ttlMs: Long = FloraPreloadTtl.DEFAULT_MS,
        force: Boolean = false,
        loader: suspend () -> T?,
    ): T? {
        currentCoroutineContext().ensureActive()
        // Disabled cache is a passthrough: callers still get the loader result,
        // without caching or single-flight sharing.
        if (!enabled) {
            return try {
                loader()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                null
            }
        }
        var ownsFlight = false
        val flight = synchronized(lock) {
            // Join a forced refresh even when the previous value is still fresh.
            flights[key] ?: run {
                val cached = mapFor(key)[key]
                if (!force && cached != null && elapsed(cached.at) < ttlMs) {
                    return cast(cached.value)
                }
                CompletableDeferred<Any?>().also {
                    flights[key] = it
                    ownsFlight = true
                }
            }
        }
        if (!ownsFlight) return cast(flight.await())
        try {
            val value = loader()
            currentCoroutineContext().ensureActive()
            var stored = false
            synchronized(lock) {
                // An invalidation detaches this flight, including its eventual write.
                if (flights[key] === flight) {
                    if (value != null) {
                        store(key, value)
                        stored = true
                    }
                    flights.remove(key)
                    flight.complete(value)
                }
            }
            if (stored && value != null) listener?.onPut(key, value)
        } catch (cancelled: CancellationException) {
            synchronized(lock) {
                if (flights[key] === flight) flights.remove(key)
                flight.cancel(cancelled)
            }
            throw cancelled
        } catch (_: Exception) {
            synchronized(lock) {
                if (flights[key] === flight) flights.remove(key)
                flight.complete(null)
            }
        }
        return cast(flight.await())
    }

    fun <T : Any> peek(key: String): T? = synchronized(lock) { cast(mapFor(key)[key]?.value) }

    fun <T : Any> put(key: String, value: T) {
        val stored = synchronized(lock) {
            if (!enabled) {
                false
            } else {
                detach(key)
                store(key, value)
                true
            }
        }
        if (stored) listener?.onPut(key, value)
    }

    /**
     * Seeds a value with its original timestamp (D1 hydration). It supersedes an
     * in-flight load but never triggers write-through to disk.
     */
    fun <T : Any> putAt(key: String, value: T, at: Long) {
        synchronized(lock) {
            if (!enabled) return
            detach(key)
            store(key, value, at)
        }
    }

    fun invalidate(key: String) {
        synchronized(lock) {
            entries.remove(key)
            searchEntries.remove(key)
            detach(key)
        }
        listener?.onInvalidate(key)
    }

    fun invalidatePrefix(prefix: String) {
        synchronized(lock) {
            entries.keys.removeAll { it.startsWith(prefix) }
            searchEntries.keys.removeAll { it.startsWith(prefix) }
            flights.keys.filter { it.startsWith(prefix) }.forEach(::detach)
        }
        listener?.onInvalidatePrefix(prefix)
    }

    fun clear() {
        synchronized(lock) {
            entries.clear()
            searchEntries.clear()
            searchHistory.clear()
            lastSearch.clear()
            flights.values.forEach { it.complete(null) }
            flights.clear()
        }
        listener?.onClear()
    }

    fun ageMs(key: String): Long? = synchronized(lock) {
        mapFor(key)[key]?.let { elapsed(it.at) }
    }

    /**
     * Records a successful search query for idle `SEARCH` preload and for the
     * in-memory per-scope history (last [MAX_SEARCH_HISTORY_PER_SCOPE] entries).
     */
    fun recordSearchSuccess(scope: String, query: String) {
        if (!enabled) return
        val display = query.trim().replace(WHITESPACE, " ").take(FloraPreloadKeys.SEARCH_QUERY_MAX_LENGTH)
        val normalized = FloraPreloadKeys.normalizeSearchQuery(query)
        if (display.isEmpty() || normalized.isEmpty()) return
        synchronized(lock) {
            val history = searchHistory.getOrPut(scope) { LinkedHashSet() }
            history.removeAll { FloraPreloadKeys.normalizeSearchQuery(it) == normalized }
            history.add(display)
            while (history.size > MAX_SEARCH_HISTORY_PER_SCOPE) history.remove(history.first())
            lastSearch[scope] = normalized to clock()
        }
    }

    fun searchHistory(scope: String): List<String> = synchronized(lock) {
        searchHistory[scope]?.toList().orEmpty()
    }

    fun lastSearchSuccess(): Map<String, Pair<String, Long>> = synchronized(lock) {
        lastSearch.toMap()
    }

    private fun elapsed(at: Long): Long = (clock() - at).coerceAtLeast(0)

    private fun detach(key: String) {
        flights.remove(key)?.complete(null)
    }

    private fun mapFor(key: String): LinkedHashMap<String, Entry> =
        if (key.startsWith(FloraPreloadKeys.SEARCH_PREFIX)) searchEntries else entries

    private fun store(key: String, value: Any, at: Long = clock()) {
        val map = mapFor(key)
        map[key] = Entry(value, at)
        val limit = if (map === searchEntries) MAX_SEARCH_ENTRIES else MAX_ENTRIES
        while (map.size > limit) map.remove(map.keys.first())
    }

    @Suppress("UNCHECKED_CAST")
    private fun <T : Any> cast(value: Any?): T? = value as T?

    companion object {
        internal const val MAX_ENTRIES = 64
        internal const val MAX_SEARCH_ENTRIES = 16
        internal const val MAX_SEARCH_HISTORY_PER_SCOPE = 5
        private val WHITESPACE = Regex("\\s+")
        fun withListener(
            listener: FloraDataCacheListener,
            clock: () -> Long = { System.currentTimeMillis() },
        ): FloraDataCache = FloraDataCache(clock, true, listener)
        internal fun noOp(): FloraDataCache = FloraDataCache({ 0L }, false, null)
    }
}

/**
 * Fetches through [cache] when present, or calls [loader] directly when there is no cache.
 * With [fallbackToStale] the last cached value is returned when the refresh fails.
 */
suspend fun <T : Any> FloraDataCache?.fetchOrLoad(
    key: String,
    force: Boolean = false,
    fallbackToStale: Boolean = false,
    loader: suspend () -> T?,
): T? {
    val cache = this ?: return loader()
    val value = cache.fetch(
        key = key,
        ttlMs = FloraPreloadTtl.DEFAULT_MS,
        force = force,
        loader = loader,
    )
    return value ?: if (fallbackToStale) cache.peek(key) else null
}
