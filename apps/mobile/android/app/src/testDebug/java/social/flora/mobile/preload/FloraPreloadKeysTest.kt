package social.flora.mobile.preload

import org.junit.Assert.*
import org.junit.Test

class FloraPreloadKeysTest {
    @Test fun defaultNotificationsSharePreloadKey() {
        assertEquals(FloraPreloadKeys.NOTIFICATIONS_ALL, FloraPreloadKeys.notifications("all", "  "))
        assertNotEquals(FloraPreloadKeys.NOTIFICATIONS_ALL, FloraPreloadKeys.notifications("all", "query"))
        assertNotEquals(FloraPreloadKeys.notifications("ab", "c"), FloraPreloadKeys.notifications("a", "bc"))
    }

    @Test fun handlesAndConversationIdsAreCanonical() {
        assertEquals(FloraPreloadKeys.profile("alice"), FloraPreloadKeys.profile(" @@Alice "))
        assertEquals(FloraPreloadKeys.profilePosts("alice"), FloraPreloadKeys.profilePosts("@ALICE"))
        assertEquals(FloraPreloadKeys.peopleFollowers("alice"), FloraPreloadKeys.peopleFollowers("@ALICE"))
        assertEquals(FloraPreloadKeys.peopleFollowing("alice"), FloraPreloadKeys.peopleFollowing("@ALICE"))
        assertEquals(FloraPreloadKeys.communitiesSubscriptions("alice"),
            FloraPreloadKeys.communitiesSubscriptions("@ALICE"))
        assertEquals(FloraPreloadKeys.threadFirst("uuid"), FloraPreloadKeys.threadFirst(" UUID "))
        assertEquals(FloraPreloadKeys.groupDetail("uuid"), FloraPreloadKeys.groupDetail(" UUID "))
    }

    @Test fun logicalResourcesHaveDistinctKeys() {
        val keys = listOf(FloraPreloadKeys.AUTH_ME, FloraPreloadKeys.MESSAGES_CONVERSATIONS,
            FloraPreloadKeys.MESSAGES_GROUPS, FloraPreloadKeys.MESSAGES_OVERLAY,
            FloraPreloadKeys.MESSAGES_VIEWER_UUID, FloraPreloadKeys.NOTIFICATIONS_ALL,
            FloraPreloadKeys.MUSIC_LIBRARY, FloraPreloadKeys.MUSIC_PLAYLISTS,
            FloraPreloadKeys.PEOPLE_RECOMMENDED, FloraPreloadKeys.COMMUNITIES_RECOMMENDED,
            FloraPreloadKeys.COMMUNITIES_OWNED, FloraPreloadKeys.SETTINGS_ME,
            FloraPreloadKeys.SETTINGS_SECURITY, FloraPreloadKeys.SETTINGS_FEED,
            FloraPreloadKeys.SETTINGS_PRIVACY, FloraPreloadKeys.profile("alice"),
            FloraPreloadKeys.profilePosts("alice"), FloraPreloadKeys.peopleFollowers("alice"),
            FloraPreloadKeys.peopleFollowing("alice"), FloraPreloadKeys.communitiesSubscriptions("alice"),
            FloraPreloadKeys.feed("recommended"), FloraPreloadKeys.threadFirst("uuid"),
            FloraPreloadKeys.groupDetail("uuid"), FloraPreloadKeys.search("feed", "q"))
        assertEquals(keys.size, keys.toSet().size)
    }

    @Test fun ttlContract() {
        assertEquals(15_000L, FloraPreloadTtl.DEFAULT_MS)
        assertEquals(30_000L, FloraPreloadTtl.NOTIFICATIONS_MS)
        assertEquals(60_000L, FloraPreloadTtl.THREAD_SCREEN_MS)
        assertEquals(15_000L, FloraPreloadTtl.THREAD_PREFETCH_REFRESH_MS)
        assertEquals(30_000L, FloraPreloadTtl.GROUP_DETAIL_PREFETCH_REFRESH_MS)
        assertEquals(60_000L, FloraPreloadTtl.SEARCH_MS)
    }
}
