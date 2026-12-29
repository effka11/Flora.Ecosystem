package social.flora.mobile.preload

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FloraPreloadRuntimeTest {
    @Test fun sessionResetsOnlyWhenAuthenticationBoundaryChanges() {
        assertFalse(preloadSessionShouldReset(wasAuthenticated = false, nowAuthenticated = false))
        assertTrue(preloadSessionShouldReset(wasAuthenticated = false, nowAuthenticated = true))
        assertFalse(preloadSessionShouldReset(wasAuthenticated = true, nowAuthenticated = true))
        assertTrue(preloadSessionShouldReset(wasAuthenticated = true, nowAuthenticated = false))
    }

    @Test fun independentStageCacheFetchesStartBeforeTheFirstCompletes() = runBlocking {
        val cache = FloraDataCache()
        val secondStarted = CompletableDeferred<Unit>()
        val events = mutableListOf<String>()
        val result = preloadStageLoaders(
            listOf<suspend () -> Any?>(
                {
                    cache.fetch("stage:first") {
                        events += "first-started"
                        // A sequential loop would never start the second loader and would
                        // time out here instead of completing the stage.
                        withTimeout(2_000) { secondStarted.await() }
                        events += "first-completed"
                        "first"
                    }
                },
                {
                    cache.fetch("stage:second") {
                        events += "second-started"
                        secondStarted.complete(Unit)
                        "second"
                    }
                },
            ),
        )
        assertTrue(result)
        assertEquals(listOf("first-started", "second-started", "first-completed"), events)
        assertEquals("first", cache.peek<String>("stage:first"))
        assertEquals("second", cache.peek<String>("stage:second"))
    }

    @Test fun stageLoadersSucceedOnlyWhenEveryLoaderReturnsValue() = runBlocking {
        var calls = 0
        assertTrue(preloadStageLoaders(listOf<suspend () -> Any?>(
            { calls++; "one" },
            { calls++; "two" },
        )))
        assertFalse(preloadStageLoaders(listOf<suspend () -> Any?>(
            { calls++; "one" },
            { calls++; null },
        )))
        assertTrue(preloadStageLoaders(emptyList()))
        assertEquals(4, calls)
    }
}
