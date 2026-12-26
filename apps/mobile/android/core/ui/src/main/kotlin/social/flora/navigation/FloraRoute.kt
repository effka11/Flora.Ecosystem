package social.flora.navigation

/** One navigable destination: the surface id plus validated route params. */
data class FloraRoute(
    val surface: FloraSurface,
    val params: Map<String, String> = emptyMap(),
) {
    fun param(name: String): String? = params[name]

    companion object {
        val FEED = FloraRoute(FloraSurface.FEED)
        val LOGIN = FloraRoute(FloraSurface.LOGIN)
        val COMPLETE_PROFILE = FloraRoute(FloraSurface.COMPLETE_PROFILE)
        val NOT_FOUND = FloraRoute(FloraSurface.NOT_FOUND)
        val UPGRADE_REQUIRED = FloraRoute(FloraSurface.UPGRADE_REQUIRED)
    }
}
