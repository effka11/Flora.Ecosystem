package social.flora.mobile.preload

import social.flora.mobile.feature.profile.ProfileApi
import social.flora.mobile.feature.profile.ProfileMe

/**
 * Shared `auth:me` loader: fresh cache first, network through the cache on a
 * stale/miss; falls back to the last cached value when the refresh fails.
 */
internal suspend fun loadFloraAuthMe(
    cache: FloraDataCache?,
    api: ProfileApi,
    force: Boolean = false,
): ProfileMe? = cache.fetchOrLoad(
    FloraPreloadKeys.AUTH_ME,
    force = force,
    fallbackToStale = true,
) { api.getMe() }

/**
 * Cached `messages:viewer-uuid`, derived from the shared `auth:me` payload
 * when the dedicated key is cold. Without a cache the caller's direct loader
 * is used so fixture/disabled paths stay unchanged.
 */
internal suspend fun loadFloraViewerUuid(
    cache: FloraDataCache?,
    profileApi: ProfileApi,
    fallback: suspend () -> String?,
): String? {
    if (cache == null) return fallback()
    cache.peek<String>(FloraPreloadKeys.MESSAGES_VIEWER_UUID)?.let { return it }
    val loaded = cache.fetch(
        key = FloraPreloadKeys.MESSAGES_VIEWER_UUID,
        ttlMs = FloraPreloadTtl.DEFAULT_MS,
    ) {
        loadFloraAuthMe(cache, profileApi)?.userUuid?.takeIf(String::isNotBlank)
    }
    return loaded ?: cache.peek(FloraPreloadKeys.MESSAGES_VIEWER_UUID)
}
