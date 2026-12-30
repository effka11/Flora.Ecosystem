package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Test

class FloraShellScreenTest {

    @Test
    fun `debug extra key matches the shell contract`() {
        assertEquals("flora_shell_screen", FLORA_SHELL_SCREEN_EXTRA)
    }
}
