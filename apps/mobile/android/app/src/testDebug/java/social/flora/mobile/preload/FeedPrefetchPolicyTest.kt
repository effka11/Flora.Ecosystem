package social.flora.mobile.preload

import org.junit.Assert.*
import org.junit.Test

class FeedPrefetchPolicyTest {
    @Test fun startGateMatrix() {
        val allow = PrefetchGateInput(true, false, true, false, false, false, true)
        assertTrue(shouldStartPrefetch(allow))
        listOf(allow.copy(isActivePane = false), allow.copy(isSearching = true),
            allow.copy(hasNextPage = false), allow.copy(isFetching = true),
            allow.copy(isStaging = true), allow.copy(hasStagedForTail = true),
            allow.copy(networkAllowsPrefetch = false)).forEach { assertFalse(shouldStartPrefetch(it)) }
        assertEquals(2.5, PREFETCH_END_THRESHOLD_VIEWPORTS, 0.0)
    }

    @Test fun stagedAttachGateMatrix() {
        for (hasPage in listOf(false, true)) for (settled in listOf(false, true)) {
            for (force in listOf(false, true)) {
                assertEquals(hasPage && (settled || force), shouldAttachStaged(hasPage, settled, force))
            }
        }
    }

    @Test fun tailMustStillMatchAndHaveCursor() {
        assertTrue(canAttachToTail("one", "one"))
        assertFalse(canAttachToTail("two", "one"))
        assertFalse(canAttachToTail(null, "one"))
        assertFalse(canAttachToTail("one", null))
        assertFalse(canAttachToTail("", ""))
    }

    @Test fun prewarmGateMatrix() {
        for (active in listOf(false, true)) for (searching in listOf(false, true)) {
            for (network in listOf(false, true)) {
                assertEquals(active && !searching && network,
                    shouldPrewarmStagedPage(PrewarmGateInput(active, searching, network)))
            }
        }
    }
}
