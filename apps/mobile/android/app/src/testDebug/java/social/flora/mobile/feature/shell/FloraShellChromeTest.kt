package social.flora.mobile.feature.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraDrawerItem

class FloraShellChromeTest {

    @Test
    fun `tab bar box exists only on tab surfaces`() {
        assertTrue(surfaceDeclaresMobileBox(FloraSurface.FEED, "tab_bar"))
        assertTrue(surfaceDeclaresMobileBox(FloraSurface.MUSIC, "tab_bar"))
        assertTrue(surfaceDeclaresMobileBox(FloraSurface.MESSAGES, "tab_bar"))
        assertTrue(surfaceDeclaresMobileBox(FloraSurface.NOTIFICATIONS, "tab_bar"))
        assertTrue(surfaceDeclaresMobileBox(FloraSurface.PROFILE, "tab_bar"))
        assertFalse(surfaceDeclaresMobileBox(FloraSurface.LOGIN, "tab_bar"))
        assertFalse(surfaceDeclaresMobileBox(FloraSurface.REGISTER, "tab_bar"))
        assertFalse(surfaceDeclaresMobileBox(FloraSurface.UPGRADE_REQUIRED, "tab_bar"))
        assertFalse(surfaceDeclaresMobileBox(FloraSurface.NOT_FOUND, "tab_bar"))
    }

    @Test
    fun `drawer entries navigate to their top-level surfaces`() {
        assertEquals(FloraSurface.PEOPLE, surfaceForDrawer(FloraDrawerItem.PEOPLE))
        assertEquals(FloraSurface.COMMUNITIES, surfaceForDrawer(FloraDrawerItem.COMMUNITIES))
        assertEquals(FloraSurface.SETTINGS, surfaceForDrawer(FloraDrawerItem.SETTINGS))
        assertEquals(FloraSurface.CONTRIBUTE, surfaceForDrawer(FloraDrawerItem.CONTRIBUTE))
    }

    @Test
    fun `drawer highlights the matching section for nested surfaces`() {
        assertEquals(FloraDrawerItem.PEOPLE, drawerItemFor(FloraSurface.PEOPLE))
        assertEquals(FloraDrawerItem.COMMUNITIES, drawerItemFor(FloraSurface.COMMUNITIES))
        assertEquals(FloraDrawerItem.COMMUNITIES, drawerItemFor(FloraSurface.COMMUNITY))
        assertEquals(FloraDrawerItem.COMMUNITIES, drawerItemFor(FloraSurface.COMMUNITY_SETTINGS))
        assertEquals(FloraDrawerItem.SETTINGS, drawerItemFor(FloraSurface.SETTINGS))
        assertEquals(FloraDrawerItem.SETTINGS, drawerItemFor(FloraSurface.SETTINGS_ACCOUNT))
        assertEquals(FloraDrawerItem.SETTINGS, drawerItemFor(FloraSurface.SETTINGS_UPDATES))
        assertEquals(FloraDrawerItem.CONTRIBUTE, drawerItemFor(FloraSurface.CONTRIBUTE))
        assertNull(drawerItemFor(FloraSurface.FEED))
        assertNull(drawerItemFor(FloraSurface.LOGIN))
    }

    @Test
    fun `drawer panel width clamps to the RN 20 grid limit`() {
        assertEquals(281, drawerPanelWidthDp(360, 300))
        assertEquals(250, drawerPanelWidthDp(320, 300))
        assertEquals(300, drawerPanelWidthDp(500, 300))
        assertEquals(234, drawerPanelWidthDp(300, 450))
    }

    @Test
    fun `drawer account description matches the RN label`() {
        assertEquals("Настройки аккаунта: Эфа", drawerAccountDescription("Эфа", "Аккаунт"))
        assertEquals("Настройки аккаунта: Эфа", drawerAccountDescription(" Эфа ", "Аккаунт"))
        assertEquals("Аккаунт", drawerAccountDescription(null, "Аккаунт"))
        assertEquals("Аккаунт", drawerAccountDescription("  ", "Аккаунт"))
    }

    @Test
    fun `menu state toggles open and closed`() {
        val state = FloraShellMenuState()
        assertFalse(state.isOpen)
        state.open()
        assertTrue(state.isOpen)
        state.toggle()
        assertFalse(state.isOpen)
        state.open()
        state.close()
        assertFalse(state.isOpen)
    }
}
