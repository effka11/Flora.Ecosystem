package social.flora.design

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FloraTypographyTest {

    @Test
    fun `sPx rounds scaled content sizes`() {
        assertEquals(15, sPx(15, 1.0))
        assertEquals(18, sPx(15, 1.2))
        assertEquals(26, sPx(22, 1.2))
        assertEquals(56, sPx(40, 1.4))
        assertEquals(0, sPx(1, 0.4))
        assertEquals(0, sPx(0, 1.2))
    }

    @Test
    fun `kegl keeps a minimum of one pixel`() {
        assertEquals(18, kegl(15, 1.2))
        assertEquals(1, kegl(1, 0.4))
        assertEquals(1, kegl(0, 1.0))
        assertEquals(18, kegl(15, 1.0 + 0.2))
    }

    @Test
    fun `tracking scales without rounding`() {
        assertEquals(1.8, tracking(1.8, 1.0), 1e-9)
        assertEquals(2.16, tracking(1.8, 1.2), 1e-9)
        assertEquals(3.6, tracking(3, 1.2), 1e-9)
        assertEquals(0.0, tracking(0, 1.4), 1e-9)
    }

    @Test
    fun `grid overloads use the template scale`() {
        val base = FloraGrid.forShortSide(360)
        val tablet = FloraGrid.forShortSide(800)

        assertEquals(15, sPx(15, base))
        assertEquals(18, sPx(15, tablet))
        assertEquals(1, kegl(1, tablet))
        assertEquals(6, kegl(5, tablet))
        assertEquals(7, kegl(6, tablet))
        assertEquals(3.6, tracking(3.0, tablet), 1e-9)
        assertEquals(3.6, tracking(3, tablet), 1e-9)
    }

    @Test
    fun `rtl helper detects arabic language tags`() {
        assertTrue(floraIsRtl("ar"))
        assertTrue(floraIsRtl("ar-EG"))
        assertTrue(floraIsRtl("ar_SA"))
        assertTrue(floraIsRtl("AR;q=0.9"))
        assertFalse(floraIsRtl("ru"))
        assertFalse(floraIsRtl("en-US"))
        assertFalse(floraIsRtl(null))
        assertFalse(floraIsRtl(""))
    }
}
