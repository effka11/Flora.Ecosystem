package social.flora.design

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class FloraGridTest {

    @Test
    fun `phone window picks the base mobile template`() {
        val grid = FloraGrid.forWindow(360.dp, 780.dp)

        assertEquals("mobile-1", grid.template.id)
        assertEquals(1.0, grid.s, 0.0)
        assertEquals(5, grid.k)
        assertEquals(5.dp, grid.kDp)
        assertEquals(72, grid.cols)
        assertEquals(156, grid.rows)
        assertEquals(360.dp, grid.frameWidth)
        assertEquals(780.dp, grid.frameHeight)
    }

    @Test
    fun `narrow phone stays on the base template`() {
        val grid = FloraGrid.forWindow(320.dp, 640.dp)

        assertEquals("mobile-1", grid.template.id)
        assertEquals(1.0, grid.s, 0.0)
        assertEquals(5, grid.k)
        assertEquals(64, grid.cols)
        assertEquals(128, grid.rows)
    }

    @Test
    fun `tablet window picks the 1_2 template`() {
        val grid = FloraGrid.forWindow(800.dp, 1280.dp)

        assertEquals("mobile-1-2", grid.template.id)
        assertEquals(1.2, grid.s, 1e-9)
        assertEquals(6, grid.k)
        assertEquals(6.dp, grid.kDp)
        assertEquals(134, grid.cols)
        assertEquals(214, grid.rows)
        assertEquals(804.dp, grid.frameWidth)
        assertEquals(1284.dp, grid.frameHeight)
    }

    @Test
    fun `template thresholds follow the generated tokens`() {
        assertEquals("mobile-1", FloraGrid.forShortSide(360).template.id)
        assertEquals("mobile-1-2", FloraGrid.forShortSide(768).template.id)
        assertEquals("mobile-1-4", FloraGrid.forShortSide(1024).template.id)

        val large = FloraGrid.forShortSide(1024)
        assertEquals(1.4, large.s, 1e-9)
        assertEquals(7, large.k)
        assertEquals(7.dp, large.kDp)
    }

    @Test
    fun `cell arithmetic is integer based`() {
        val grid = FloraGrid.forShortSide(360)

        assertEquals(0.dp, grid.cells(0))
        assertEquals(5.dp, grid.cells(1))
        assertEquals(85.dp, grid.cells(17))
        assertEquals(0.dp, grid.edge(0))
        assertEquals(85.dp, grid.edge(17))
        assertEquals(340.dp, grid.edge(68))
        assertEquals(365.dp, grid.edge(73))
    }

    @Test
    fun `inclusive span counts near and far cells`() {
        val grid = FloraGrid.forShortSide(360)

        assertEquals(320.dp, grid.span(4, 67))
        assertEquals(360.dp, grid.span(0, 71))
        assertEquals(780.dp, grid.span(0, 155))
        assertEquals(30.dp, grid.span(68, 73))
        assertEquals(50.dp, grid.span(78, 87))
    }

    @Test
    fun `scaled template spans whole cells`() {
        val grid = FloraGrid.forShortSide(800)

        assertEquals(6.dp, grid.edge(1))
        assertEquals(102.dp, grid.span(0, 16))
        assertEquals(120.dp, grid.span(4, 23))
    }

    @Test
    fun `inverted or negative cell ranges are rejected`() {
        val grid = FloraGrid.forShortSide(360)

        assertThrows(IllegalArgumentException::class.java) { grid.span(5, 4) }
        assertThrows(IllegalArgumentException::class.java) { grid.cells(-1) }
    }
}
