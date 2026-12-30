package social.flora.mobile.preload

/** Shared debounce of server search inputs across all search surfaces. */
const val SEARCH_DEBOUNCE_MS: Long = 250L

/** Fixed tie order and maximum scope count of the idle `SEARCH` stage. */
val SEARCH_PRELOAD_SCOPES: List<String> = listOf("feed", "people", "communities", "music")
const val SEARCH_PRELOAD_MAX_SCOPES: Int = 3

/**
 * Picks up to [maxScopes] scopes with the most recent successful query that
 * are missing from the cache or older than [ttlMs] (RN `search_preload`).
 * Ties keep the fixed [SEARCH_PRELOAD_SCOPES] order; `lastSuccess` maps a
 * scope to its normalized query and last success timestamp.
 */
internal fun selectSearchPreloadCandidates(
    lastSuccess: Map<String, Pair<String, Long>>,
    ageMs: (scope: String, query: String) -> Long?,
    ttlMs: Long = FloraPreloadTtl.SEARCH_MS,
    maxScopes: Int = SEARCH_PRELOAD_MAX_SCOPES,
): List<Pair<String, String>> {
    val order = SEARCH_PRELOAD_SCOPES.withIndex().associate { it.value to it.index }
    return SEARCH_PRELOAD_SCOPES
        .mapNotNull { scope -> lastSuccess[scope]?.let { scope to it } }
        .sortedWith(
            compareByDescending<Pair<String, Pair<String, Long>>> { it.second.second }
                .thenBy { order[it.first] ?: Int.MAX_VALUE },
        )
        .take(maxScopes)
        .filter { (scope, last) ->
            ageMs(scope, last.first)?.let { it >= ttlMs } ?: true
        }
        .map { (scope, last) -> scope to last.first }
}

/**
 * Cache-first search loader: returns the fresh cached page, refreshes stale
 * entries quietly, records the successful query for idle preload, and keeps
 * the last cached page when the network refresh fails.
 */
internal suspend fun <T : Any> searchThroughCache(
    cache: FloraDataCache?,
    scope: String,
    query: String,
    force: Boolean = false,
    loader: suspend () -> List<T>?,
): List<T>? {
    val normalized = FloraPreloadKeys.normalizeSearchQuery(query)
    if (normalized.isEmpty()) return emptyList()
    if (cache == null) return loader()
    val key = FloraPreloadKeys.search(scope, normalized)
    val result = cache.fetch(key, FloraPreloadTtl.SEARCH_MS, force = force, loader = loader)
        ?: cache.peek(key)
    if (result != null) cache.recordSearchSuccess(scope, query)
    return result
}
