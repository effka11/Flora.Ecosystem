package social.flora.mobile.feature.notifications

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.preload.FloraDataCache
import social.flora.mobile.preload.FloraPreloadKeys

class NotificationsCacheTest {

    private fun item(uuid: String, isRead: Boolean) = NotificationItem(
        uuid = uuid,
        type = "like",
        category = "social",
        text = "text-$uuid",
        createdAt = "2025-11-16T12:00:00Z",
        isRead = isRead,
        postUuid = null,
        commentUuid = null,
    )

    @Test
    fun `all read patch flips only unread entries`() {
        val list = listOf(item("a", false), item("b", true))
        val patched = notificationsAllRead(list)
        assertEquals(listOf(true, true), patched.map { it.isRead })
        assertEquals(list.map { it.uuid }, patched.map { it.uuid })
    }

    @Test
    fun `mark read patches only the matching uuid`() {
        val list = listOf(item("a", false), item("b", false))
        assertEquals(
            listOf(true, false),
            notificationsMarkRead(list, "a").map { it.isRead },
        )
        assertEquals(list, notificationsMarkRead(list, "missing"))
    }

    @Test
    fun `patch notifications cache updates listed keys and ignores misses`() {
        val cache = FloraDataCache { 0L }
        val allKey = FloraPreloadKeys.NOTIFICATIONS_ALL
        val currentKey = FloraPreloadKeys.notifications("social", "mike")
        val otherKey = FloraPreloadKeys.notifications("developer", "")
        cache.put(allKey, listOf(item("a", false)))
        cache.put(otherKey, listOf(item("z", false)))

        patchNotificationsCache(cache, listOf(currentKey, allKey), ::notificationsAllRead)

        assertEquals(listOf(true), cache.peek<List<NotificationItem>>(allKey)?.map { it.isRead })
        assertNull(cache.peek<List<NotificationItem>>(currentKey))
        assertEquals(listOf(false), cache.peek<List<NotificationItem>>(otherKey)?.map { it.isRead })
    }

    @Test
    fun `clear notifications cache empties known keys and drops other notification keys`() {
        val cache = FloraDataCache { 0L }
        val allKey = FloraPreloadKeys.NOTIFICATIONS_ALL
        val searchKey = FloraPreloadKeys.notifications("social", "mike")
        val profileKey = FloraPreloadKeys.profile("alice")
        cache.put(allKey, listOf(item("a", false)))
        cache.put(searchKey, listOf(item("b", false)))
        cache.put(profileKey, "keep")

        clearNotificationsCache(cache, listOf(allKey))

        assertTrue(cache.peek<List<NotificationItem>>(allKey)?.isEmpty() == true)
        assertNull(cache.peek<List<NotificationItem>>(searchKey))
        assertEquals("keep", cache.peek<String>(profileKey))
    }
}
