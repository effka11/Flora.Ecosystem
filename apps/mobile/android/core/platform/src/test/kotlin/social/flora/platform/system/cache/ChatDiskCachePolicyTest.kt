package social.flora.platform.system.cache

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ChatDiskCachePolicyTest {
    @Test
    fun `thread index deduplicates case-insensitively keeping the newest touch`() {
        val pruned = ChatDiskCachePolicy.pruneThreadIndex(
            listOf(
                ThreadIndexEntry("AAAAAAAA-1111", "dm", 10),
                ThreadIndexEntry("aaaaaaaa-1111", "dm", 30),
                ThreadIndexEntry("bbbbbbbb-2222", "group", 20),
            ),
            maxThreads = 2,
        )
        assertEquals(2, pruned.keep.size)
        assertEquals("aaaaaaaa-1111", pruned.keep[0].conversationUuid)
        assertEquals(30L, pruned.keep[0].touchedAt)
        assertEquals("bbbbbbbb-2222", pruned.keep[1].conversationUuid)
        assertTrue(pruned.evict.isEmpty())
    }

    @Test
    fun `thread index evicts oldest rows past max threads`() {
        val entries = (1..4).map { ThreadIndexEntry("conv-$it", "dm", it.toLong() * 10) }
        val pruned = ChatDiskCachePolicy.pruneThreadIndex(entries, maxThreads = 2)
        assertEquals(listOf("conv-4", "conv-3"), pruned.keep.map { it.conversationUuid })
        assertEquals(listOf("conv-2", "conv-1"), pruned.evict.map { it.conversationUuid })

        val touched = ChatDiskCachePolicy.touchThreadIndex(
            entries.take(2),
            ThreadIndexEntry("conv-9", "group", 99),
            maxThreads = 2,
        )
        assertEquals(listOf("conv-9", "conv-2"), touched.keep.map { it.conversationUuid })
        assertEquals(listOf("conv-1"), touched.evict.map { it.conversationUuid })
    }

    @Test
    fun `thread snapshot freshness matches the 14 day ttl`() {
        val ttl = ChatDiskCachePolicy.THREAD_TTL_MS
        assertEquals(14L * 24 * 60 * 60 * 1000, ttl)
        assertTrue(ChatDiskCachePolicy.isThreadSnapshotFresh(1000, 1000 + ttl))
        assertFalse(ChatDiskCachePolicy.isThreadSnapshotFresh(1000, 1000 + ttl + 1))
        assertFalse(ChatDiskCachePolicy.isThreadSnapshotFresh(0, 1000))
        assertFalse(ChatDiskCachePolicy.isThreadSnapshotFresh(-5, 1000))
    }

    @Test
    fun `snapshot caps mirror chat_disk_cache_core limits`() {
        assertEquals(60, ChatDiskCachePolicy.MAX_CONVERSATIONS)
        assertEquals(40, ChatDiskCachePolicy.MAX_GROUPS)
        assertEquals(64, ChatDiskCachePolicy.MAX_THREADS)
        assertEquals(40, ChatDiskCachePolicy.MAX_THREAD_MESSAGES)
        val items = (1..50).map { "m$it" }
        assertEquals(40, ChatDiskCachePolicy.sanitizeThreadTail(items).size)
        assertEquals("m11", ChatDiskCachePolicy.sanitizeThreadTail(items).first())
        assertEquals("m50", ChatDiskCachePolicy.sanitizeThreadTail(items).last())
        assertEquals(60, ChatDiskCachePolicy.sanitizeConversations((1..70).map { "c$it" }).size)
        assertEquals(40, ChatDiskCachePolicy.sanitizeGroups((1..55).map { "g$it" }).size)
    }

    @Test
    fun `wipe list covers every transient cache directory`() {
        assertTrue(DiskCachePolicy.WIPE_CACHE_DIRECTORIES.contains("flora_disk_cache"))
        assertTrue(DiskCachePolicy.WIPE_CACHE_DIRECTORIES.contains("flora_media"))
        assertTrue(DiskCachePolicy.WIPE_CACHE_DIRECTORIES.contains("flora_files"))
        assertTrue(DiskCachePolicy.WIPE_CACHE_DIRECTORIES.contains("flora_camera"))
        assertEquals(192L * 1024L * 1024L, DiskCachePolicy.DEFAULT_MAX_BYTES)
        assertEquals(2000, DiskCachePolicy.DEFAULT_MAX_ENTRIES)
    }
}
