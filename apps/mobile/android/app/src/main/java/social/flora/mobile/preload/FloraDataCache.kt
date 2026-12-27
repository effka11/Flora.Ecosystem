package social.flora.mobile.preload

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive

/** In-memory, session-scoped LRU. A flight belongs to its initiating coroutine. */
class FloraDataCache private constructor(
    private val clock: () -> Long,
    private val enabled: Boolean,
) {
    constructor(clock: () -> Long = { System.currentTimeMillis() }) : this(clock, true)

    private data class Entry(val value: Any, val at: Long)
    private val lock = Any()
    private val entries = LinkedHashMap<String, Entry>(MAX_ENTRIES, 0.75f, true)
    private val flights = mutableMapOf<String, CompletableDeferred<Any?>>()

    suspend fun <T : Any> fetch(
        key: String,
        ttlMs: Long = FloraPreloadTtl.DEFAULT_MS,
        force: Boolean = false,
        loader: suspend () -> T?,
    ): T? {
        currentCoroutineContext().ensureActive()
        if (!enabled) return null
        var ownsFlight = false
        val flight = synchronized(lock) {
            // Join a forced refresh even when the previous value is still fresh.
            flights[key] ?: run {
                val cached = entries[key]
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
            synchronized(lock) {
                // An invalidation detaches this flight, including its eventual write.
                if (flights[key] === flight) {
                    if (value != null) store(key, value)
                    flights.remove(key)
                    flight.complete(value)
                }
            }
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

    fun <T : Any> peek(key: String): T? = synchronized(lock) { cast(entries[key]?.value) }

    fun <T : Any> put(key: String, value: T) = synchronized(lock) {
        if (enabled) {
            detach(key)
            store(key, value)
        }
    }

    fun invalidate(key: String) = synchronized(lock) {
        entries.remove(key)
        detach(key)
    }

    fun invalidatePrefix(prefix: String) = synchronized(lock) {
        entries.keys.removeAll { it.startsWith(prefix) }
        flights.keys.filter { it.startsWith(prefix) }.forEach(::detach)
    }

    fun clear() = synchronized(lock) {
        entries.clear()
        flights.values.forEach { it.complete(null) }
        flights.clear()
    }

    fun ageMs(key: String): Long? = synchronized(lock) { entries[key]?.let { elapsed(it.at) } }

    private fun elapsed(at: Long): Long = (clock() - at).coerceAtLeast(0)

    private fun detach(key: String) {
        flights.remove(key)?.complete(null)
    }

    private fun store(key: String, value: Any) {
        entries[key] = Entry(value, clock())
        if (entries.size > MAX_ENTRIES) entries.remove(entries.keys.first())
    }

    @Suppress("UNCHECKED_CAST")
    private fun <T : Any> cast(value: Any?): T? = value as T?

    companion object {
        internal const val MAX_ENTRIES = 64
        internal fun noOp(): FloraDataCache = FloraDataCache({ 0L }, false)
    }
}
