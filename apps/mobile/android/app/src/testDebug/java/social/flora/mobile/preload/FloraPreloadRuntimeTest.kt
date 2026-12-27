package social.flora.mobile.preload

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
}
