package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Test

class FloraShellScreenTest {

    @Test
    fun `debug start extra maps to its surface`() {
        assertEquals(FloraShellScreen.NotFound, floraShellScreenFromExtra("not_found"))
        assertEquals("not_found", FloraShellScreen.NotFound.surface)
    }

    @Test
    fun `missing and unknown extras open not found`() {
        assertEquals(FloraShellScreen.NotFound, floraShellScreenFromExtra(null))
        assertEquals(FloraShellScreen.NotFound, floraShellScreenFromExtra(""))
        assertEquals(FloraShellScreen.NotFound, floraShellScreenFromExtra("not-found"))
        assertEquals(FloraShellScreen.NotFound, floraShellScreenFromExtra("NOT_FOUND"))
        assertEquals(FloraShellScreen.NotFound, floraShellScreenFromExtra("upgrade_required"))
    }

    @Test
    fun `debug extra key matches the shell contract`() {
        assertEquals("flora_shell_screen", FLORA_SHELL_SCREEN_EXTRA)
    }
}
