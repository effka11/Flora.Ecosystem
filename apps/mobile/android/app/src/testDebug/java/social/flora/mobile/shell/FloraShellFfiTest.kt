package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Test

class FloraShellFfiTest {

    @Test
    fun `ui build id prefixes the version name`() {
        assertEquals("native-debug-0.16.0-alpha", shellUiBuildId("0.16.0-alpha"))
        assertEquals("native-debug-", shellUiBuildId(""))
    }
}
