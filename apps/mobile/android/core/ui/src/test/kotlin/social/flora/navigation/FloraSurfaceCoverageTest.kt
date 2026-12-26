package social.flora.navigation

import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.design.FLORA_MOBILE_PLATFORM
import social.flora.tokens.FloraTrellis
import social.flora.ui.FloraTab

class FloraSurfaceCoverageTest {
    private val layoutDir: File
        get() {
            val path = System.getProperty("floraLayoutDir")
                ?: error("floraLayoutDir system property is not set")
            return File(path)
        }

    private fun readJson(file: File): JsonObject =
        Json.parseToJsonElement(file.readText(Charsets.UTF_8)).jsonObject

    private fun JsonObject.string(name: String): String? =
        this[name]?.jsonPrimitive?.contentOrNull

    private val surfaces: List<JsonObject>
        get() = readJson(File(layoutDir, "surfaces.json"))
            .getValue("surfaces").jsonArray.map { it.jsonObject }

    private val mobileSurfaces: List<JsonObject>
        get() = surfaces.filter { it.string("platform") == FLORA_MOBILE_PLATFORM }

    private val mapping: List<JsonObject>
        get() = readJson(File(layoutDir, "surfaces.json"))
            .getValue("mapping").jsonArray.map { it.jsonObject }

    private val mobileMapping: List<JsonObject>
        get() = mapping.filter { it.string("platform") == FLORA_MOBILE_PLATFORM }

    private val committedMobile: List<JsonObject>
        get() = readJson(File(layoutDir, "committed_routes.json"))
            .getValue("entries").jsonArray.map { it.jsonObject }
            .filter { it.string("platform") == FLORA_MOBILE_PLATFORM }

    @Test
    fun `all 30 mobile surfaces match the layout inventory ids`() {
        val layoutIds = mobileSurfaces.map { requireNotNull(it.string("surface")) }
        assertEquals(30, layoutIds.size)
        assertEquals(30, layoutIds.toSet().size)
        assertEquals(layoutIds.toSet(), FloraSurface.ALL.map { it.id }.toSet())
        assertEquals(30, FloraSurface.ALL.size)

        val roots = FloraSurface.ALL.filter { it.isTabRoot }
        assertEquals(FloraTab.entries.size, roots.size)
        for (tab in FloraTab.entries) {
            assertEquals(tab, tab.rootSurface.tab)
            assertTrue(tab.rootSurface.isTabRoot)
            assertEquals(tab.rootSurface, roots.first { it.tab == tab })
        }
    }

    @Test
    fun `auth and root surfaces do not require a session`() {
        val public = FloraSurface.ALL.filter { !it.requiresAuth }.map { it.id }.toSet()
        assertEquals(
            setOf(
                "login",
                "register",
                "complete_profile",
                "not_found",
                "upgrade_required",
            ),
            public,
        )
        for (surface in FloraSurface.ALL) {
            if (surface.tab != null) assertTrue(surface.requiresAuth)
        }
    }

    @Test
    fun `every mobile surface has its layout file and generated trellis boxes`() {
        for (entry in mobileSurfaces) {
            val surfaceId = requireNotNull(entry.string("surface"))
            val layoutPath = requireNotNull(entry.string("layout"))
            // layoutDir is `<repo>/design/layout`; layout paths are repo-relative.
            val designDir = requireNotNull(layoutDir.parentFile)
            val repoRoot = requireNotNull(designDir.parentFile)
            val layoutFile = File(repoRoot, layoutPath)
            assertTrue("missing layout file $layoutPath for $surfaceId", layoutFile.isFile)
            val layoutBoxes = readJson(layoutFile).getValue("boxes").jsonArray.map { it.jsonObject }
            val generated = FloraTrellis.boxes.filter {
                it.platform == FLORA_MOBILE_PLATFORM && it.surface == surfaceId
            }
            assertTrue("no generated boxes for $surfaceId", generated.isNotEmpty())
            assertEquals(
                "box count drift for $surfaceId",
                layoutBoxes.map { requireNotNull(it.string("id")) }.toSet(),
                generated.map { it.id }.toSet(),
            )
            assertEquals("box count drift for $surfaceId", layoutBoxes.size, generated.size)
        }
        val generatedSurfaces = FloraTrellis.boxes
            .filter { it.platform == FLORA_MOBILE_PLATFORM }
            .map { it.surface }
            .toSet()
        assertEquals(
            "generated surfaces must equal the 30 layout surfaces",
            mobileSurfaces.map { requireNotNull(it.string("surface")) }.toSet(),
            generatedSurfaces,
        )
    }

    @Test
    fun `committed inventory keeps 47 entries with 36 screens and 11 N A`() {
        val entries = committedMobile
        assertEquals(47, entries.size)
        val withRoute = entries.filter { it.string("route") != null }
        val withoutRoute = entries.filter { it.string("route") == null }
        assertEquals(36, withRoute.size)
        assertEquals(11, withoutRoute.size)

        val mappedPaths = mobileMapping.mapNotNull { it.string("path") }.toSet()
        assertEquals(entries.mapNotNull { it.string("path") }.toSet(), mappedPaths)
        assertEquals(47, mobileMapping.size)

        val surfaceEntries = mobileMapping.filter { it.string("surface") != null }
        val naEntries = mobileMapping.filter { it.string("na") != null }
        assertEquals(36, surfaceEntries.size)
        assertEquals(11, naEntries.size)
        for (na in naEntries) {
            assertTrue(
                "N/A entry must carry a reason: ${na.string("path")}",
                !na.string("reason").isNullOrBlank(),
            )
        }
        val mappedSurfaces = surfaceEntries.mapNotNull { it.string("surface") }.toSet()
        assertEquals(FloraSurface.ALL.map { it.id }.toSet(), mappedSurfaces)
        assertEquals(30, mappedSurfaces.size)
    }

    @Test
    fun `every committed screen route parses into its mapped surface`() {
        val pathToSurface = mobileMapping.mapNotNull { entry ->
            val surface = entry.string("surface") ?: return@mapNotNull null
            val path = entry.string("path") ?: return@mapNotNull null
            path to surface
        }.toMap()

        val routeToSurface = mutableMapOf<String, String>()
        for (entry in committedMobile) {
            val path = requireNotNull(entry.string("path"))
            val route = entry.string("route") ?: continue
            val expected = pathToSurface[path]
            if (expected == null) {
                // `/` is the entry redirect mapped as N/A (`entry`), not a screen.
                assertEquals("/", route)
                continue
            }
            routeToSurface[route] = expected
        }

        val substitutions = mapOf(
            "[slug]" to "flora-team",
            "[username]" to "alice",
            "[conversationUuid]" to "01900000-0000-7000-8000-0000000000aa",
            "[genreId]" to "rock",
            "[subgenreId]" to "lofi",
            "[artistUuid]" to "0190b1a0-8d3f-7a4b-8c5d-7b6c1f2a3b4c",
            "[playlistId]" to "playlist-1",
        )
        for ((routePattern, expectedSurface) in routeToSurface) {
            var path = routePattern
            for ((token, value) in substitutions) {
                path = path.replace(token, value)
            }
            val parsed = FloraDeepLinks.parse("flora://" + path.removePrefix("/"))
            assertEquals(
                "deep link flora://$path (RN $routePattern)",
                expectedSurface,
                parsed.surface.id,
            )
        }
        // The not-found screen has no route in committed_routes.json; it is
        // represented by +not-found.tsx in the mapping and by unknown links.
        val notFoundMapping = mobileMapping.firstOrNull {
            it.string("path") == "apps/mobile/app/+not-found.tsx"
        }
        assertNotNull("+not-found.tsx must map to not_found", notFoundMapping)
        assertEquals("not_found", notFoundMapping?.string("surface"))
        assertEquals(FloraSurface.NOT_FOUND, FloraDeepLinks.parse("flora://unknown").surface)
    }

    @Test
    fun `settings routes cover the eight split surfaces`() {
        val settingsRoutes = mapOf(
            "flora://settings" to FloraSurface.SETTINGS,
            "flora://settings/account" to FloraSurface.SETTINGS_ACCOUNT,
            "flora://settings/customization" to FloraSurface.SETTINGS_CUSTOMIZATION,
            "flora://settings/feed" to FloraSurface.SETTINGS_FEED,
            "flora://settings/notifications" to FloraSurface.SETTINGS_NOTIFICATIONS,
            "flora://settings/privacy" to FloraSurface.SETTINGS_PRIVACY,
            "flora://settings/security" to FloraSurface.SETTINGS_SECURITY,
            "flora://settings/updates" to FloraSurface.SETTINGS_UPDATES,
        )
        assertEquals(8, FloraSurface.SETTINGS_SURFACES.size)
        for ((link, surface) in settingsRoutes) {
            assertTrue(surface in FloraSurface.SETTINGS_SURFACES)
            assertEquals(surface, FloraDeepLinks.parse(link).surface)
        }
    }
}
