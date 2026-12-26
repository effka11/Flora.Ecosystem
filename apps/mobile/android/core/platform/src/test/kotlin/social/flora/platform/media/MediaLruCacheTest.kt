package social.flora.platform.media

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class MediaLruCacheTest {
    @Test
    fun `evicts least recently used entry over count limit`() {
        val evicted = mutableListOf<String>()
        val cache = MediaLruCache<String, String>(
            maxEntries = 2,
            maxWeightBytes = 100L,
            weigh = { 1L },
            onEvict = { key, _ -> evicted.add(key) },
        )
        cache.put("a", "1")
        cache.put("b", "2")
        assertEquals("1", cache.get("a"))
        cache.put("c", "3")
        assertNull(cache.get("b"))
        assertEquals("1", cache.get("a"))
        assertEquals("3", cache.get("c"))
        assertEquals(listOf("b"), evicted)
        assertEquals(2, cache.size())
        assertEquals(2L, cache.totalWeightBytes())
    }

    @Test
    fun `evicts by weight budget and keeps single oversized value out`() {
        val cache = MediaLruCache<String, Long>(
            maxEntries = 10,
            maxWeightBytes = 10L,
            weigh = { it },
        )
        cache.put("a", 4L)
        cache.put("b", 4L)
        cache.put("c", 4L)
        assertNull(cache.get("a"))
        assertEquals(4L, cache.get("b"))
        assertEquals(4L, cache.get("c"))
        assertEquals(8L, cache.totalWeightBytes())
        cache.put("huge", 50L)
        assertNull(cache.get("huge"))
        assertNull(cache.get("b"))
        assertNull(cache.get("c"))
        assertEquals(0L, cache.totalWeightBytes())
    }

    @Test
    fun `replacing a key updates weight and does not evict twice`() {
        val evicted = mutableListOf<String>()
        val cache = MediaLruCache<String, Long>(
            maxEntries = 2,
            maxWeightBytes = 100L,
            weigh = { it },
            onEvict = { key, _ -> evicted.add(key) },
        )
        cache.put("a", 10L)
        cache.put("b", 20L)
        cache.put("a", 30L)
        assertEquals(50L, cache.totalWeightBytes())
        assertEquals(2, cache.size())
        assertEquals(30L, cache.get("a"))
        assertEquals(emptyList<String>(), evicted)
    }

    @Test
    fun `remove clear and non-positive entries behave safely`() {
        val cache = MediaLruCache<String, Int>(
            maxEntries = 0,
            maxWeightBytes = 100L,
            weigh = { it.toLong() },
        )
        cache.put("a", 1)
        assertNull(cache.get("a"))
        assertEquals(0, cache.size())

        val normal = MediaLruCache<String, Int>(
            maxEntries = 3,
            maxWeightBytes = 100L,
            weigh = { it.toLong() },
        )
        normal.put("a", 5)
        normal.put("b", 6)
        assertEquals(5, normal.remove("a"))
        assertNull(normal.remove("a"))
        assertEquals(6L, normal.totalWeightBytes())
        normal.clear()
        assertEquals(0, normal.size())
        assertEquals(0L, normal.totalWeightBytes())
    }
}
