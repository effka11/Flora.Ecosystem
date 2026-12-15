package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `profile_username` (another user's profile) surface fixture: the
 * debug extra, the `header`/`empty` box tags, the source fallback card rows,
 * the three zero-count fixture posts and the pure `visiblePosts`/empty-state
 * logic of `apps/mobile/app/(tabs)/profile/[username].tsx` and
 * `components/profile/profile_card_actions.tsx`.
 */
class FloraShellProfileUsernameScreenTest {

    @Test
    fun `profile username extra maps to the profile username screen`() {
        assertEquals(
            FloraShellScreen.ProfileUsername,
            floraShellScreenFromExtra("profile_username"),
        )
    }

    @Test
    fun `profile username extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Profile_Username"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("profile-username"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("profile_usernames"))
        assertEquals(FloraShellScreen.Profile, floraShellScreenFromExtra("profile"))
        assertEquals(
            FloraShellScreen.CompleteProfile,
            floraShellScreenFromExtra("complete_profile"),
        )
    }

    @Test
    fun `profile username boxes carry their layout ids as test tags`() {
        assertEquals("header", FloraShellProfileUsernameTags.HEADER)
        assertEquals("empty", FloraShellProfileUsernameTags.EMPTY)
    }

    @Test
    fun `profile username fixture keeps the source fallback rows and three zero-count posts`() {
        val posts = profileUsernameFixturePosts(displayName = "Профиль")

        assertEquals(
            listOf(
                Triple("Профиль", "@username", "12 мин"),
                Triple("Профиль", "@username", "3 ч"),
                Triple("Профиль", "@username", "2 д"),
            ),
            posts.map { Triple(it.displayName, it.username, it.time) },
        )
        assertEquals(
            listOf(
                "Записал короткий разбор нового альбома.",
                "Вчерашний закат на набережной — фото в комментариях.",
                "Ищу единомышленников для небольшого книжного клуба.",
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
    fun `profile username visible posts keep the fixture and empty input reaches the empty message`() {
        val fixture = profileUsernameFixturePosts(displayName = "Профиль")

        assertEquals(fixture, profileVisiblePosts(fixture))
        assertNull(profileUsernameEmptyMessageRes(profileVisiblePosts(fixture)))

        val empty = profileVisiblePosts(emptyList())
        assertTrue(empty.isEmpty())
        assertEquals(
            R.string.flora_shell_profile_username_empty,
            profileUsernameEmptyMessageRes(empty)!!,
        )
    }
}
