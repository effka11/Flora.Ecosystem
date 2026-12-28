package social.flora.mobile.preload

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class BackgroundPreloadPolicyTest {
    @Test
    fun chatWarmWorkNameHashesUuidWithoutLeakingIt() {
        val uuid = "01900000-0000-7000-8000-000000000001"
        val name = BackgroundPreloadPolicy.chatWarmWorkName(uuid)
        assertTrue(name.startsWith(BackgroundPreloadPolicy.CHAT_WARM_PREFIX))
        assertEquals(BackgroundPreloadPolicy.CHAT_WARM_PREFIX.length + 16, name.length)
        assertFalse(name.contains(uuid))
        assertEquals(name, BackgroundPreloadPolicy.chatWarmWorkName("  ${uuid.uppercase()}  "))
        assertNotEquals(name, BackgroundPreloadPolicy.chatWarmWorkName("01900000-0000-7000-8000-000000000002"))
    }

    @Test
    fun periodicRefreshOnlyUsesExistingKeysInPriorityOrderAndCapsRequests() {
        val existing = setOf(
            FloraPreloadKeys.MUSIC_LIBRARY,
            FloraPreloadKeys.COMMUNITIES_OWNED,
            FloraPreloadKeys.MESSAGES_OVERLAY,
            FloraPreloadKeys.feed("recommendations"),
            "search:feed:query",
            "settings:me",
        )
        val keys = BackgroundPreloadPolicy.periodicRefreshKeys(existing)
        assertEquals(
            listOf(
                FloraPreloadKeys.MESSAGES_OVERLAY,
                FloraPreloadKeys.feed("recommendations"),
                FloraPreloadKeys.COMMUNITIES_OWNED,
                FloraPreloadKeys.MUSIC_LIBRARY,
            ),
            keys,
        )
        assertTrue(keys.none { it.startsWith("search:") || it.startsWith("settings:") })
        val all = BackgroundPreloadPolicy.periodicKeyOrder.toSet()
        assertEquals(
            BackgroundPreloadPolicy.MAX_REQUESTS_PER_RUN,
            BackgroundPreloadPolicy.periodicRefreshKeys(all).size,
        )
        assertTrue(BackgroundPreloadPolicy.periodicKeyOrder.size > BackgroundPreloadPolicy.MAX_REQUESTS_PER_RUN)
    }

    @Test
    fun retryIsBoundedToOneRetry() {
        assertTrue(BackgroundPreloadPolicy.shouldRetry(0))
        assertTrue(BackgroundPreloadPolicy.shouldRetry(1))
        assertFalse(BackgroundPreloadPolicy.shouldRetry(2))
        assertFalse(BackgroundPreloadPolicy.shouldRetry(5))
        assertEquals("flora-preload", BackgroundPreloadPolicy.TAG)
        assertEquals("flora-preload-periodic", BackgroundPreloadPolicy.PERIODIC_WORK_NAME)
    }
}
