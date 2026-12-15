package social.flora.mobile.shell.chrome

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * JVM smoke test for the chrome glyphs. `addPathNodes` parses the SVG path
 * strings lazily on the first access of [FloraChromeIcons]; building every
 * vector here turns a malformed path from a device crash into a red unit test.
 * Viewports pin the source geometry: tab/sidebar glyphs on 24, music and
 * communities on 512.
 */
class FloraChromeIconsTest {

    @Test
    fun `every glyph parses and builds`() {
        val icons = listOf(
            FloraChromeIcons.Feed,
            FloraChromeIcons.Music,
            FloraChromeIcons.Messages,
            FloraChromeIcons.Notifications,
            FloraChromeIcons.Profile,
            FloraChromeIcons.Menu,
            FloraChromeIcons.Search,
            FloraChromeIcons.Add,
            FloraChromeIcons.Close,
            FloraChromeIcons.ChevronDown,
            FloraChromeIcons.People,
            FloraChromeIcons.Communities,
            FloraChromeIcons.Settings,
            FloraChromeIcons.Heart,
            FloraChromeIcons.Check,
        )
        for (icon in icons) {
            assertTrue("${icon.name} has no size", icon.defaultWidth.value > 0f)
            assertTrue("${icon.name} has no viewport", icon.viewportWidth > 0f)
        }
    }

    @Test
    fun `viewports follow the source icons`() {
        assertEquals(24f, FloraChromeIcons.Feed.viewportWidth)
        assertEquals(24f, FloraChromeIcons.Messages.viewportWidth)
        assertEquals(24f, FloraChromeIcons.Notifications.viewportWidth)
        assertEquals(24f, FloraChromeIcons.Profile.viewportWidth)
        assertEquals(512f, FloraChromeIcons.Music.viewportWidth)
        assertEquals(512f, FloraChromeIcons.Communities.viewportWidth)
    }
}
