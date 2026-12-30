package social.flora.mobile.preload

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SearchPreloadPolicyTest {
    @Test fun searchKeysNormalizeLikeSpec() {
        assertEquals(
            "search:feed:hello world",
            FloraPreloadKeys.search("feed", "  Hello   World  "),
        )
        assertEquals(80, FloraPreloadKeys.normalizeSearchQuery("a".repeat(100)).length)
        assertEquals("search:feed:", FloraPreloadKeys.search("feed", "   "))
    }

    @Test fun searchNamespaceIsBoundedAndLeavesRootEntries() {
        val cache = FloraDataCache { 0 }
        repeat(64) { cache.put("root$it", it) }
        repeat(20) { cache.put(FloraPreloadKeys.search("feed", "q$it"), "v$it") }
        assertEquals(64, (0 until 64).count { cache.peek<Int>("root$it") != null })
        assertNull(cache.peek<String>(FloraPreloadKeys.search("feed", "q0")))
        assertEquals(
            16,
            (0 until 20).count {
                cache.peek<String>(FloraPreloadKeys.search("feed", "q$it")) != null
            },
        )
        assertNotNull(cache.peek<String>(FloraPreloadKeys.search("feed", "q19")))
    }

    @Test fun searchHistoryKeepsLastFivePerScopeAndClears() {
        val cache = FloraDataCache { 0 }
        repeat(7) { cache.recordSearchSuccess("people", "q$it") }
        cache.recordSearchSuccess("people", " Q6 ")
        assertEquals(listOf("q2", "q3", "q4", "q5", "Q6"), cache.searchHistory("people"))
        assertEquals(emptyList<String>(), cache.searchHistory("feed"))
        cache.clear()
        assertEquals(emptyList<String>(), cache.searchHistory("people"))
        assertTrue(cache.lastSearchSuccess().isEmpty())
    }

    @Test fun selectionPrefersRecentScopesNeedingRefreshAndCapsAtThree() {
        val last = mapOf(
            "feed" to ("f" to 100L),
            "people" to ("p" to 500L),
            "communities" to ("c" to 500L),
            "music" to ("m" to 400L),
        )
        assertEquals(
            listOf("people" to "p", "communities" to "c", "music" to "m"),
            selectSearchPreloadCandidates(last, ageMs = { _, _ -> null }),
        )
        assertEquals(
            listOf("communities" to "c", "music" to "m"),
            selectSearchPreloadCandidates(
                last,
                ageMs = { scope, _ -> if (scope == "people") 59_999L else null },
            ),
        )
        assertEquals(
            listOf("communities" to "c"),
            selectSearchPreloadCandidates(
                last,
                ageMs = { scope, _ -> if (scope == "communities") 60_000L else 0L },
            ),
        )
        assertTrue(selectSearchPreloadCandidates(emptyMap(), { _, _ -> null }).isEmpty())
    }

    @Test fun cachedSearchReturnsFreshValueAndRecordsSuccess() = runBlocking {
        val cache = FloraDataCache { 0 }
        var calls = 0
        val first = searchThroughCache(cache, "feed", "Hello") { calls++; listOf("a") }
        assertEquals(listOf("a"), first)
        val second = searchThroughCache(cache, "feed", " hello ") { calls++; listOf("b") }
        assertEquals(listOf("a"), second)
        assertEquals(1, calls)
        assertEquals(listOf("hello"), cache.searchHistory("feed"))
        val forced = searchThroughCache(cache, "feed", "hello", force = true) {
            calls++
            listOf("b")
        }
        assertEquals(listOf("b"), forced)
        assertEquals(2, calls)
        cache.invalidatePrefix("search:feed:")
        assertNull(cache.peek<List<String>>(FloraPreloadKeys.search("feed", "hello")))
        assertEquals(emptyList<String>(), searchThroughCache(cache, "feed", "   ") { listOf("x") })
    }
}
