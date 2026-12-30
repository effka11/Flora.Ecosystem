package social.flora.ui

import org.junit.Assert.assertEquals
import org.junit.Test

class FloraSearchSwapTest {

    @Test
    fun `search chrome progress keeps idle opaque until search is active`() {
        assertEquals(0f, floraSearchChromeProgress(false), 0f)
        assertEquals(1f, floraSearchChromeProgress(true), 0f)
    }
}
