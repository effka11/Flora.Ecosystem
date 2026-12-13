package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `music` surface start state and the pure tab/search logic of
 * `apps/mobile/app/(tabs)/music/index.tsx` and
 * `apps/mobile/components/music/music_sections.tsx`: the debug extra, the two
 * `MusicBrowseTab` tabs and the empty-hint precedence.
 */
class FloraShellMusicScreenTest {

    @Test
    fun `music extra maps to the music screen`() {
        assertEquals(
            FloraShellScreen.Music,
            floraShellScreenFromExtra("music"),
        )
    }

    @Test
    fun `music extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Music"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("musics"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("my_music"))
        assertEquals(
            FloraShellScreen.People,
            floraShellScreenFromExtra("people"),
        )
    }

    @Test
    fun `music tabs keep the source MusicBrowseTab order and labels`() {
        assertEquals(
            listOf(
                R.string.flora_shell_music_tab_recommendations,
                R.string.flora_shell_music_tab_my,
            ),
            FloraMusicTab.entries.map { it.labelRes },
        )
    }

    @Test
    fun `each tab shows the source tracks empty message`() {
        assertEquals(
            R.string.flora_shell_music_empty_tracks,
            musicEmptyMessageRes(FloraMusicTab.Recommendations, hasSearch = false),
        )
        assertEquals(
            R.string.flora_shell_music_empty_tracks,
            musicEmptyMessageRes(FloraMusicTab.MyMusic, hasSearch = false),
        )
    }

    @Test
    fun `non empty search wins over every tab`() {
        for (tab in FloraMusicTab.entries) {
            assertEquals(
                "$tab must fall back to the search empty text",
                R.string.flora_shell_music_empty_search,
                musicEmptyMessageRes(tab, hasSearch = true),
            )
        }
    }

    @Test
    fun `blank search keeps the tab message`() {
        assertFalse(musicHasSearch(""))
        assertFalse(musicHasSearch("   "))
        assertTrue(musicHasSearch("flora"))

        assertEquals(
            R.string.flora_shell_music_empty_tracks,
            musicEmptyMessageRes(
                FloraMusicTab.MyMusic,
                hasSearch = musicHasSearch("   "),
            ),
        )
    }

    @Test
    fun `music boxes carry their layout ids as test tags`() {
        assertEquals("search", FloraShellMusicTags.SEARCH)
        assertEquals("tabs", FloraShellMusicTags.TABS)
        assertEquals("empty", FloraShellMusicTags.EMPTY)
    }
}
