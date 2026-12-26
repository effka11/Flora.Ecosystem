package social.flora.design

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Test

class FloraMotionTest {

    @Test
    fun `base timings match the RN motion reference`() {
        assertEquals(150, FloraMotion.BASE_MS)
        assertEquals(450, FloraMotion.TAB_TRANSITION_DURATION_MS)
        assertEquals(20, FloraMotion.TAB_TRANSITION_DELAY_MS)
        assertEquals(450, FloraMotion.OPEN_MS)
        assertEquals(300, FloraMotion.CLOSE_MS)
        assertEquals(150, FloraMotion.SETTLE_MIN_MS)
        assertEquals(450, FloraMotion.SETTLE_MAX_MS)
        assertEquals(180f, FloraMotion.SETTLE_MIN_VELOCITY_PX_PER_SEC, 0f)
        assertEquals(0.32f, FloraMotion.SHEET_DIM_ALPHA, 0f)
        assertEquals(240, FloraMotion.THEME_CROSSFADE_MS)
        assertEquals(1500, FloraMotion.THEME_CROSSFADE_WATCHDOG_MS)
        assertEquals(300, FloraMotion.LIGHTBOX_FADE_MS)
        assertEquals(150, FloraMotion.AUTH_EXIT_MS)
        assertEquals(850, FloraMotion.AUTH_ENTER_MS)
        assertEquals(260, FloraMotion.AUTH_TOAST_ENTER_MS)
        assertEquals(180, FloraMotion.AUTH_TOAST_EXIT_MS)
        assertEquals(4500, FloraMotion.AUTH_TOAST_DURATION_MS)
        assertEquals(700, FloraMotion.AUTH_LAYOUT_MS)
        assertEquals(1200, FloraMotion.CHAT_CLAIM_TIMEOUT_MS)
        assertEquals(180, FloraMotion.COMPOSE_GROW_MS)
    }

    @Test
    fun `open and close durations derive from baseMs`() {
        assertEquals(FloraMotion.BASE_MS * 3, FloraMotion.OPEN_MS)
        assertEquals(FloraMotion.BASE_MS * 2, FloraMotion.CLOSE_MS)
        assertEquals(FloraMotion.BASE_MS * 3, FloraMotion.TAB_TRANSITION_DURATION_MS)
        assertEquals(FloraMotion.BASE_MS * 2, FloraMotion.LIGHTBOX_FADE_MS)
    }

    @Test
    fun `bezier specs match the RN easing curves`() {
        assertEquals(FloraBezier(0.33f, 1f, 0.2f, 1f), FloraEasing.OpenSpec)
        assertEquals(FloraBezier(0.36f, 0f, 0.64f, 1f), FloraEasing.CloseSpec)
        assertEquals(FloraBezier(0.4f, 0f, 1f, 1f), FloraEasing.AuthExitSpec)
        assertEquals(FloraBezier(0.22f, 1f, 0.36f, 1f), FloraEasing.AuthEnterSpec)
        assertNotNull(FloraEasing.Open)
        assertNotNull(FloraEasing.Close)
        assertNotNull(FloraEasing.AuthExit)
        assertNotNull(FloraEasing.AuthEnter)
        assertNotNull(FloraEasing.Linear)
    }
}
