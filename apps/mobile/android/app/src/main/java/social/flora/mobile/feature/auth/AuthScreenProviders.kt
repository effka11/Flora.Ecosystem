package social.flora.mobile.feature.auth

import androidx.compose.runtime.Composable
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.app.FloraScreenProvider
import social.flora.mobile.app.FloraScreenRegistry
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface

/**
 * Registers the auth-flow and auxiliary surfaces on [registry]: `login`,
 * `register`, `complete_profile`, `upgrade_required` and `not_found`. Every
 * other surface keeps the measurable placeholder until its feature lands
 * (P3–P5).
 */
fun registerAuthScreens(registry: FloraScreenRegistry) {
    registry.register(
        FloraSurface.LOGIN,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                LoginScreen(runtime)
            }
        },
    )
    registry.register(
        FloraSurface.REGISTER,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                RegisterScreen(runtime)
            }
        },
    )
    registry.register(
        FloraSurface.COMPLETE_PROFILE,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                CompleteProfileScreen(runtime)
            }
        },
    )
    registry.register(
        FloraSurface.UPGRADE_REQUIRED,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                UpgradeRequiredScreen(runtime)
            }
        },
    )
    registry.register(
        FloraSurface.NOT_FOUND,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                NotFoundScreen(runtime)
            }
        },
    )
}
