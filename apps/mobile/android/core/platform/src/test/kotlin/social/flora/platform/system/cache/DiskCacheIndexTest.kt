package social.flora.platform.system.cache

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DiskCacheIndexTest {
    private fun limits(
        maxBytes: Long = 1000L,
        maxEntries: Int = 10,
        maxAgeMs: Long = 0L,
    ) = DiskCacheLimits(maxBytes = maxBytes, maxEntries = maxEntries, maxAgeMs = maxAgeMs)

    @Test
    fun `evicts least recently used entries over the count limit`() {
        val index = DiskCacheIndex(limits(maxEntries = 2))
        assertEquals(emptyList<String>(), index.put("a", 10, 1))
        assertEquals(emptyList<String>(), index.put("b", 10, 2))
        assertEquals(listOf("a"), index.put("c", 10, 3))
        assertEquals(2, index.size())
        assertNull(index.entry("a"))
        assertEquals(20L, index.totalBytes)
    }

    @Test
    fun `evicts oldest entries until the byte budget holds`() {
        val index = DiskCacheIndex(limits(maxBytes = 100))
        index.put("a", 40, 1)
        index.put("b", 40, 2)
        assertEquals(listOf("a"), index.put("c", 40, 3))
        assertEquals(80L, index.totalBytes)
        assertNull(index.entry("a"))
        assertTrue(index.entry("b") != null)
        assertTrue(index.entry("c") != null)
    }

    @Test
    fun `touch refreshes recency so the newly used entry survives`() {
        val index = DiskCacheIndex(limits(maxEntries = 2))
        index.put("a", 10, 1)
        index.put("b", 10, 2)
        assertTrue(index.touch("a", 5))
        assertEquals(listOf("b"), index.put("c", 10, 6))
        assertTrue(index.entry("a") != null)
        assertFalse(index.touch("missing", 7))
    }

    @Test
    fun `ttl evicts expired entries before applying size limits`() {
        val index = DiskCacheIndex(limits(maxBytes = 1000, maxEntries = 2, maxAgeMs = 100))
        index.put("oldest", 10, 0)
        index.put("fresh", 10, 50)
        val evicted = index.put("newest", 10, 200)
        assertEquals(listOf("oldest", "fresh"), evicted)
        assertEquals(10L, index.totalBytes)
        assertEquals(1, index.size())
    }

    @Test
    fun `pinned entries are skipped during eviction`() {
        val index = DiskCacheIndex(limits(maxEntries = 2))
        index.put("a", 10, 1)
        index.put("b", 10, 2)
        // "a" is pinned; the oldest unpinned entry "b" is evicted instead.
        assertEquals(listOf("b"), index.put("c", 10, 3, pinnedKeys = setOf("a")))
        assertEquals(listOf("c"), index.put("d", 10, 4, pinnedKeys = setOf("a")))
        assertEquals(2, index.size())
        assertTrue(index.entry("a") != null)
        assertTrue(index.entry("d") != null)
    }

    @Test
    fun `all pinned entries stop eviction`() {
        val index = DiskCacheIndex(limits(maxEntries = 1))
        index.put("a", 10, 1)
        assertEquals(emptyList<String>(), index.put("b", 10, 2, pinnedKeys = setOf("a", "b")))
        assertEquals(2, index.size())
    }

    @Test
    fun `single oversized entry evicts itself unless pinned`() {
        val index = DiskCacheIndex(limits(maxBytes = 100))
        assertEquals(listOf("huge"), index.put("huge", 500, 1))
        assertEquals(0, index.size())
        index.put("huge", 500, 2, pinnedKeys = setOf("huge"))
        assertEquals(1, index.size())
        assertEquals(500L, index.totalBytes)
    }

    @Test
    fun `replacing a key updates weight without leaking bytes`() {
        val index = DiskCacheIndex(limits(maxBytes = 100))
        index.put("a", 60, 1)
        index.put("a", 30, 2)
        assertEquals(1, index.size())
        assertEquals(30L, index.totalBytes)
        val removed = index.remove("a")
        assertEquals(30L, removed!!.sizeBytes)
        assertEquals(0L, index.totalBytes)
        assertNull(index.remove("a"))
    }

    @Test
    fun `restore clear and stats reflect the tracked state`() {
        val index = DiskCacheIndex(limits(maxEntries = 2, maxAgeMs = 100))
        index.restore(
            listOf(
                DiskCacheEntry("a", 10, 0),
                DiskCacheEntry("b", 20, 80),
                DiskCacheEntry("c", 30, 90),
            ),
        )
        assertEquals(listOf("a"), index.prune(150))
        val stats = index.stats()
        assertEquals(2, stats.entries)
        assertEquals(50L, stats.totalBytes)
        assertEquals(1000, stats.maxBytes)
        assertEquals(2, stats.maxEntries)
        index.clear()
        assertEquals(0, index.size())
        assertEquals(0L, index.totalBytes)
    }

    @Test
    fun `storage file names are deterministic and path safe`() {
        val first = DiskCachePolicy.storageFileName("https://cdn.example/a?b=1")
        val second = DiskCachePolicy.storageFileName("https://cdn.example/a?b=1")
        assertEquals(first, second)
        assertTrue(first.endsWith(".bin"))
        assertEquals(68, first.length)
        val traversal = DiskCachePolicy.storageFileName("../../etc/passwd")
        assertFalse(traversal.contains('/'))
        assertFalse(traversal.contains(".."))
        assertFalse(traversal.startsWith("."))
        assertTrue(traversal != DiskCachePolicy.storageFileName("etc/passwd"))
    }
}
