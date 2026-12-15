package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `profile` (own profile) surface fixture: the debug extra, the
 * `header`/`empty` box tags, the source fallback card rows, the three
 * zero-count fixture posts and the pure `visiblePosts`/empty-state logic of
 * `apps/mobile/app/(tabs)/profile/index.tsx` and
 * `components/profile/profile_card_header.tsx`.
 */
class FloraShellProfileScreenTest {

    @Test
    fun `profile extra maps to the profile screen`() {
        assertEquals(FloraShellScreen.Profile, floraShellScreenFromExtra("profile"))
    }

    @Test
    fun `profile extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Profile"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("profiles"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("profile_usernames"))
        assertEquals(
            FloraShellScreen.CompleteProfile,
            floraShellScreenFromExtra("complete_profile"),
        )
        assertEquals(
            FloraShellScreen.MusicArtist,
            floraShellScreenFromExtra("music_artist"),
        )
    }

    @Test
    fun `profile boxes carry their layout ids as test tags`() {
        assertEquals("header", FloraShellProfileTags.HEADER)
        assertEquals("empty", FloraShellProfileTags.EMPTY)
    }

    @Test
    fun `profile fixture keeps the source fallback rows and three zero-count posts`() {
        val posts = profileFixturePosts(displayName = "Профиль")

        assertEquals(
            listOf(
                Triple("Профиль", "@username", "5 мин"),
                Triple("Профиль", "@username", "2 ч"),
                Triple("Профиль", "@username", "1 д"),
            ),
            posts.map { Triple(it.displayName, it.username, it.time) },
        )
        assertEquals(
            listOf(
                "Сегодня впервые за долгое время выключил уведомления и просто гулял.",
                "Собрал подборку любимых фильмов — покажу в выходные.",
                "Flora становится уютнее, когда в ленте только люди, которых читаешь.",
            ),
            posts.map { it.text },
        )
        assertEquals(3, posts.map { it.text }.distinct().size)
        assertTrue(
            posts.all {
                it.likesCount == 0 && it.commentsCount == 0 && it.repostsCount == 0
            },
        )
    }

    @Test
    fun `profile visible posts keep the fixture and empty input reaches the empty message`() {
        val fixture = profileFixturePosts(displayName = "Профиль")

        assertEquals(fixture, profileVisiblePosts(fixture))
        assertNull(profileEmptyMessageRes(profileVisiblePosts(fixture)))

        val empty = profileVisiblePosts(emptyList())
        assertTrue(empty.isEmpty())
        assertEquals(
            R.string.flora_shell_profile_empty,
            profileEmptyMessageRes(empty)!!,
        )
    }
}
