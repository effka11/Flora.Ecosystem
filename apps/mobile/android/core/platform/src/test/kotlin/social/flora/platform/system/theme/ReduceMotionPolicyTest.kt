package social.flora.platform.system.theme

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ReduceMotionPolicyTest {
    @Test
    fun `animation scale parser accepts dot and comma decimals`() {
        assertEquals(0f, ReduceMotionPolicy.parseAnimationScale("0")!!, 0f)
        assertEquals(0f, ReduceMotionPolicy.parseAnimationScale("0,0")!!, 0f)
        assertEquals(1f, ReduceMotionPolicy.parseAnimationScale(" 1.0 ")!!, 0f)
        assertEquals(0.5f, ReduceMotionPolicy.parseAnimationScale("0,5")!!, 0f)
        assertNull(ReduceMotionPolicy.parseAnimationScale(null))
        assertNull(ReduceMotionPolicy.parseAnimationScale("fast"))
    }

    @Test
    fun `reduce motion follows animation scale and disabled animators`() {
        assertTrue(ReduceMotionPolicy.isReduceMotionEnabled("0", true))
        assertTrue(ReduceMotionPolicy.isReduceMotionEnabled("0,0", null))
        assertTrue(ReduceMotionPolicy.isReduceMotionEnabled("1", false))
        assertFalse(ReduceMotionPolicy.isReduceMotionEnabled("1", true))
        assertFalse(ReduceMotionPolicy.isReduceMotionEnabled(null, null))
        assertFalse(ReduceMotionPolicy.isReduceMotionEnabled("garbage", true))
    }

    @Test
    fun `flora reduce motion hook skips motion until false is known`() {
        assertTrue(ReduceMotionPolicy.shouldSkipFloraMotion(null))
        assertTrue(ReduceMotionPolicy.shouldSkipFloraMotion(true))
        assertFalse(ReduceMotionPolicy.shouldSkipFloraMotion(false))
    }
}
