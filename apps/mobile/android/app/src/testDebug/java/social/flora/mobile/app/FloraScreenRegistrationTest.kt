package social.flora.mobile.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test
import social.flora.navigation.FloraSurface

class FloraScreenRegistrationTest {

    @Test
    fun `runtime registers real providers for implemented surfaces`() {
        val registry = FloraScreenRegistry()
        FloraRuntime.registerDefaultScreens(registry)

        val implemented = setOf(
            FloraSurface.LOGIN,
            FloraSurface.REGISTER,
            FloraSurface.COMPLETE_PROFILE,
            FloraSurface.UPGRADE_REQUIRED,
            FloraSurface.NOT_FOUND,
            FloraSurface.CONTRIBUTE,
            FloraSurface.COMMUNITIES,
            FloraSurface.COMMUNITY,
            FloraSurface.COMMUNITY_SETTINGS,
            FloraSurface.FEED,
            FloraSurface.FEED_COMPOSE,
            FloraSurface.MESSAGES,
            FloraSurface.MESSAGES_THREAD,
            FloraSurface.MUSIC,
            FloraSurface.MUSIC_GENRE,
            FloraSurface.MUSIC_SUBGENRE,
            FloraSurface.MUSIC_ARTIST,
            FloraSurface.MUSIC_PLAYLIST,
            FloraSurface.NOTIFICATIONS,
            FloraSurface.PEOPLE,
            FloraSurface.PROFILE,
            FloraSurface.PROFILE_USERNAME,
            FloraSurface.SETTINGS,
            FloraSurface.SETTINGS_ACCOUNT,
            FloraSurface.SETTINGS_CUSTOMIZATION,
            FloraSurface.SETTINGS_FEED,
            FloraSurface.SETTINGS_NOTIFICATIONS,
            FloraSurface.SETTINGS_PRIVACY,
            FloraSurface.SETTINGS_SECURITY,
            FloraSurface.SETTINGS_UPDATES,
        )
        assertEquals(implemented, registry.registeredSurfaces())
        for (surface in implemented) {
            assertNotNull("$surface must have a real provider", registry.providerFor(surface))
        }
        for (surface in FloraSurface.ALL) {
            if (surface !in implemented) {
                assertNull("$surface keeps the placeholder", registry.providerFor(surface))
            }
        }
        assertEquals(30, FloraSurface.ALL.size)
    }
}
