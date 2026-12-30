package social.flora.mobile.app

import androidx.compose.runtime.Composable
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface

/**
 * Screen provider contract for feature modules (P2–P5). A registered provider
 * replaces the debug placeholder for one [FloraSurface]; params are already
 * validated by the deep-link parser or the navigator.
 */
interface FloraScreenProvider {
    @Composable
    fun Content(route: FloraRoute, runtime: FloraRuntime)
}

/**
 * Registry of real screens keyed by surface id. Unregistered surfaces keep
 * [FloraPlaceholderScreen] so every surface stays renderable and measurable.
 */
class FloraScreenRegistry {
    private val lock = Any()
    private val providers = LinkedHashMap<FloraSurface, FloraScreenProvider>()

    fun register(surface: FloraSurface, provider: FloraScreenProvider) {
        synchronized(lock) {
            providers[surface] = provider
        }
    }

    fun unregister(surface: FloraSurface) {
        synchronized(lock) {
            providers.remove(surface)
        }
    }

    fun providerFor(surface: FloraSurface): FloraScreenProvider? =
        synchronized(lock) { providers[surface] }

    fun registeredSurfaces(): Set<FloraSurface> =
        synchronized(lock) { providers.keys.toSet() }
}
