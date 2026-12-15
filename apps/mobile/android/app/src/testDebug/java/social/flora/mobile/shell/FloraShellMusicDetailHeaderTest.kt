package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.musicDetailHasDeleteAction
import social.flora.mobile.shell.chrome.musicDetailSubtitleRes
import social.flora.mobile.shell.chrome.musicDetailTitleRes

/**
 * Pins the shared `FloraDetailHeader` foundation of the four music detail
 * surfaces (source `components/music/music_detail_layout.tsx`): the
 * title/subtitle fixture mapping, the playlist-only delete action, the
 * wave-187 string catalogs and the chrome contract called from
 * `FloraShellApp.kt`.
 */
class FloraShellMusicDetailHeaderTest {

    private val expectedStrings = mapOf(
        "flora_shell_music_detail_back" to "Назад",
        "flora_shell_music_detail_delete" to "Удалить плейлист",
        "flora_shell_music_detail_artist_title" to "Аврора",
        "flora_shell_music_detail_artist_subtitle" to "3 треков",
        "flora_shell_music_detail_playlist_title" to "Избранное",
        "flora_shell_music_detail_playlist_subtitle" to "1 треков",
        "flora_shell_music_detail_genre_title" to "Рок",
        "flora_shell_music_detail_genre_subtitle" to "3 треков",
        "flora_shell_music_detail_subgenre_title" to "Панк",
        "flora_shell_music_detail_subgenre_subtitle" to "Рок",
    )

    private val detailScreens = setOf(
        FloraShellScreen.MusicArtist,
        FloraShellScreen.MusicPlaylist,
        FloraShellScreen.MusicGenre,
        FloraShellScreen.MusicSubgenre,
    )

    private val headerFile = File(
        "src/debug/java/social/flora/mobile/shell/chrome/FloraDetailHeader.kt",
    )

    private val iconsFile = File(
        "src/debug/java/social/flora/mobile/shell/chrome/FloraDetailIcons.kt",
    )

    @Test
    fun `music artist maps to the source fixture title and subtitle`() {
        assertEquals(
            R.string.flora_shell_music_detail_artist_title,
            musicDetailTitleRes(FloraShellScreen.MusicArtist),
        )
        assertEquals(
            R.string.flora_shell_music_detail_artist_subtitle,
            musicDetailSubtitleRes(FloraShellScreen.MusicArtist),
        )
    }

    @Test
    fun `music playlist maps to the source fixture title and subtitle`() {
        assertEquals(
            R.string.flora_shell_music_detail_playlist_title,
            musicDetailTitleRes(FloraShellScreen.MusicPlaylist),
        )
        assertEquals(
            R.string.flora_shell_music_detail_playlist_subtitle,
            musicDetailSubtitleRes(FloraShellScreen.MusicPlaylist),
        )
    }

    @Test
    fun `music genre maps to the source fixture title and subtitle`() {
        assertEquals(
            R.string.flora_shell_music_detail_genre_title,
            musicDetailTitleRes(FloraShellScreen.MusicGenre),
        )
        assertEquals(
            R.string.flora_shell_music_detail_genre_subtitle,
            musicDetailSubtitleRes(FloraShellScreen.MusicGenre),
        )
    }

    @Test
    fun `music subgenre maps to the source fixture title and subtitle`() {
        assertEquals(
            R.string.flora_shell_music_detail_subgenre_title,
            musicDetailTitleRes(FloraShellScreen.MusicSubgenre),
        )
        assertEquals(
            R.string.flora_shell_music_detail_subgenre_subtitle,
            musicDetailSubtitleRes(FloraShellScreen.MusicSubgenre),
        )
    }

    @Test
    fun `screens outside the four detail surfaces carry no detail strings or action`() {
        val outside = FloraShellScreen.values().filterNot { it in detailScreens }
        assertTrue(outside.isNotEmpty())
        for (screen in outside) {
            assertNull("$screen title", musicDetailTitleRes(screen))
            assertNull("$screen subtitle", musicDetailSubtitleRes(screen))
            assertFalse("$screen delete action", musicDetailHasDeleteAction(screen))
        }
    }

    @Test
    fun `delete action exists only on the playlist detail header`() {
        assertTrue(musicDetailHasDeleteAction(FloraShellScreen.MusicPlaylist))
        for (screen in detailScreens - FloraShellScreen.MusicPlaylist) {
            assertFalse("$screen must not carry the delete action", musicDetailHasDeleteAction(screen))
        }
        assertFalse(musicDetailHasDeleteAction(FloraShellScreen.Music))
    }

    @Test
    fun `default locale wave catalog carries the verbatim source strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave187_music_detail.xml"),
            expectedStrings,
        )
    }

    @Test
    fun `russian locale wave catalog carries the verbatim source strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave187_music_detail.xml"),
            expectedStrings,
        )
    }

    @Test
    fun `both locale wave catalogs are verbatim identical`() {
        val defaultFile = File("src/debug/res/values/strings_wave187_music_detail.xml")
        val russianFile = File("src/debug/res/values-ru/strings_wave187_music_detail.xml")
        assertTrue("missing ${defaultFile.absolutePath}", defaultFile.isFile)
        assertTrue("missing ${russianFile.absolutePath}", russianFile.isFile)
        assertEquals(
            defaultFile.readText().trim(),
            russianFile.readText().trim(),
        )
    }

    @Test
    fun `wave catalog keys are unique and do not collide with other catalogs`() {
        for (locale in listOf("values", "values-ru")) {
            val dir = File("src/debug/res/$locale")
            assertTrue("missing ${dir.absolutePath}", dir.isDirectory)
            val waveFile = File(dir, "strings_wave187_music_detail.xml")
            assertTrue("missing ${waveFile.absolutePath}", waveFile.isFile)
            val waveNames = allStringNames(waveFile.readText())
            assertEquals(
                "$locale wave catalog repeats keys",
                waveNames.size,
                waveNames.toSet().size,
            )
            assertEquals(
                "$locale wave catalog carries every expected key",
                expectedStrings.keys,
                waveNames.toSet(),
            )
            val sharedStrings = File(dir, "strings.xml")
            assertTrue("missing ${sharedStrings.absolutePath}", sharedStrings.isFile)
            val sharedNames = allStringNames(sharedStrings.readText()).toSet()
            val sharedCollisions = (sharedNames intersect waveNames.toSet()).toSet()
            assertTrue(
                "wave 187 $locale keys collide with strings.xml: $sharedCollisions",
                sharedCollisions.isEmpty(),
            )
            val otherNames = dir.listFiles()
                ?.filter { it.isFile && it.name.startsWith("strings") && it.name != waveFile.name }
                ?.flatMap { allStringNames(it.readText()) }
                ?.toSet()
                .orEmpty()
            val collisions = otherNames intersect waveNames.toSet()
            assertTrue(
                "wave 187 $locale keys collide with other catalogs: $collisions",
                collisions.isEmpty(),
            )
        }
    }

    @Test
    fun `detail header declares the shared chrome contract`() {
        assertTrue(
            "missing ${headerFile.absolutePath} (user.dir=${System.getProperty("user.dir")})",
            headerFile.isFile,
        )
        val source = headerFile.readText()

        assertTrue(
            "FloraDetailHeader must live in the chrome package",
            source.contains("package social.flora.mobile.shell.chrome"),
        )
        val signature = Regex(
            """internal\s+fun\s+FloraDetailHeader\s*\(\s*""" +
                """screen:\s*FloraShellScreen,\s*""" +
                """onBack:\s*\(\)\s*->\s*Unit,\s*""" +
                """modifier:\s*Modifier\s*=\s*Modifier,?\s*\)""",
        ).find(source)
        assertTrue(
            "FloraDetailHeader must keep (screen, onBack, modifier = Modifier)",
            signature != null,
        )
        for (key in listOf(
            "flora_shell_music_detail_back",
            "flora_shell_music_detail_delete",
        )) {
            assertTrue(
                "FloraDetailHeader must reference R.string.$key",
                source.contains("R.string.$key"),
            )
        }
        for (helper in listOf(
            "musicDetailTitleRes(",
            "musicDetailSubtitleRes(",
            "musicDetailHasDeleteAction(",
        )) {
            assertTrue(
                "FloraDetailHeader must resolve its strings/action through $helper",
                source.contains(helper),
            )
        }
        assertTrue("header must fill the 85 dp chrome host", source.contains("FloraShellGrid.cells(FloraShellGrid.TOP_BAR_HEIGHT)"))
        assertTrue("header row must respect the status bar", source.contains("statusBarsPadding()"))
        assertTrue(
            "header row must fit title and subtitle inside the 85 dp host",
            source.contains("padding(start = 15.dp, end = 15.dp, top = 3.dp, bottom = 3.dp)"),
        )
        assertTrue("header content row is 38 dp high", source.contains("height(38.dp)"))
        assertTrue("header must close with the 1 dp overlay(0.08) divider", source.contains("FloraChrome.Colors.overlay(0.08f)"))
        assertTrue("back/delete slots must use the pressed interaction source", source.contains("MutableInteractionSource()"))
        assertTrue("slots must observe the pressed state", source.contains("collectIsPressedAsState()"))
        assertTrue("slots must suppress the Material ripple", source.contains("indication = null"))
        assertTrue("pressed slots use the 0.72 alpha token", source.contains("FloraChrome.Motion.PRESSED_ALPHA"))
        assertTrue("back button is a circle", source.contains("CircleShape"))
        assertTrue("back circle borders greenDark", source.contains("FloraChrome.Colors.GreenDark"))
        assertTrue("title uses the white template", source.contains("FloraChrome.Colors.WhiteTemplate"))
        assertTrue("subtitle uses the gray token", source.contains("FloraChrome.Colors.Gray"))
        assertTrue("title is 19 sp light", source.contains("19.sp") && source.contains("FontWeight.Light"))
        assertTrue("title tracking is 0.57 sp", source.contains("0.57.sp"))
        assertTrue("subtitle is 12 sp", source.contains("12.sp"))
        assertTrue("title line height is 22 sp", source.contains("22.sp"))
        assertTrue("title/subtitle ellipsize on one line", source.contains("TextOverflow.Ellipsis"))
    }

    @Test
    fun `detail icons approximate the source chevron and trash outlines`() {
        assertTrue(
            "missing ${iconsFile.absolutePath} (user.dir=${System.getProperty("user.dir")})",
            iconsFile.isFile,
        )
        val source = iconsFile.readText()
        assertTrue("back chevron path must match the source polyline", source.contains("M15 5l-7 7 7 7"))
        assertTrue("detail icons must expose Back", source.contains("val Back: ImageVector"))
        assertTrue("detail icons must expose Trash", source.contains("val Trash: ImageVector"))
        assertTrue("outlined icons use round strokes", source.contains("StrokeCap.Round"))
    }

    private fun allStringNames(text: String): List<String> =
        Regex("<string name=\"([^\"]+)\">").findAll(text)
            .map { it.groupValues[1] }
            .toList()

    private fun assertStrings(file: File, expected: Map<String, String>) {
        assertTrue(
            "missing ${file.absolutePath} (user.dir=${System.getProperty("user.dir")})",
            file.isFile,
        )
        val text = file.readText()
        for ((name, value) in expected) {
            val match = Regex(
                "<string name=\"$name\">(.*?)</string>",
                RegexOption.DOT_MATCHES_ALL,
            ).find(text)
            assertTrue("$name is missing in ${file.path}", match != null)
            assertEquals(value, match!!.groupValues[1].replace("\\'", "'"))
        }
    }
}
