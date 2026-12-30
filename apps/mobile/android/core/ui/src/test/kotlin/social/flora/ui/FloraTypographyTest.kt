package social.flora.ui

import org.junit.Assert.assertEquals
import org.junit.Test
import social.flora.design.kegl
import social.flora.design.sPx
import social.flora.design.tracking

class FloraTypographyTest {

    @Test
    fun `sPx kegl and tracking follow the grid formulas`() {
        assertEquals(15, sPx(15, 1.0))
        assertEquals(18, sPx(15, 1.2))
        assertEquals(56, sPx(40, 1.4))
        assertEquals(1, kegl(1, 0.4))
        assertEquals(18, kegl(15, 1.2))
        assertEquals(2.16, tracking(1.8, 1.2), 1e-9)
        assertEquals(3.6, tracking(3, 1.2), 1e-9)
    }

    @Test
    fun `initials take up to two uppercase letters`() {
        assertEquals("AS", floraInitials("Alex Smith"))
        assertEquals("A", floraInitials("alex"))
        assertEquals("А", floraInitials("алексей"))
        assertEquals("AB", floraInitials("  a   b   c  "))
        assertEquals("", floraInitials(null))
        assertEquals("", floraInitials("   "))
    }
}
