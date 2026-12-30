package social.flora.mobile.feature.profile

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ProfileMotionTest {

    @Test
    fun `online dot resting values mirror RN OnlineStatusDot`() {
        val online = profileOnlineDotValues(online = true)
        assertEquals(1f, online.opacity, 0.001f)
        assertEquals(1f, online.scale, 0.001f)

        val offline = profileOnlineDotValues(online = false)
        assertEquals(0f, offline.opacity, 0.001f)
        assertEquals(0.55f, offline.scale, 0.001f)
    }

    @Test
    fun `online dot snaps on identity change and reduce motion`() {
        assertTrue(profileOnlineDotShouldSnap(identityChanged = true, reduceMotion = false))
        assertTrue(profileOnlineDotShouldSnap(identityChanged = false, reduceMotion = true))
        assertTrue(profileOnlineDotShouldSnap(identityChanged = false, reduceMotion = null))
        assertFalse(profileOnlineDotShouldSnap(identityChanged = false, reduceMotion = false))
    }
}
