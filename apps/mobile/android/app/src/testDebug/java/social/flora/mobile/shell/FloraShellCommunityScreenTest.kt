package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `community` surface start state: the debug extra, the
 * `header`/`empty` boxes, the disabled subscribe control, the private badge
 * fixture and the post fixture of
 * `apps/mobile/app/(tabs)/communities/[slug].tsx` and
 * `components/communities/community_card_header.tsx`.
 */
class FloraShellCommunityScreenTest {

    @Test
    fun `community extra maps to the community screen`() {
        assertEquals(
            FloraShellScreen.Community,
            floraShellScreenFromExtra("community"),
        )
    }

    @Test
    fun `community extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Community"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("community-"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("communitys"))
        assertEquals(FloraShellScreen.Communities, floraShellScreenFromExtra("communities"))
        assertEquals(
            FloraShellScreen.CommunitySettings,
            floraShellScreenFromExtra("community_settings"),
        )
    }

    @Test
    fun `community boxes carry their layout ids as test tags`() {
        assertEquals("header", FloraShellCommunityTags.HEADER)
        assertEquals("empty", FloraShellCommunityTags.EMPTY)
    }

    @Test
    fun `community surface renders the source header and empty strings`() {
        assertEquals(
            listOf(
                R.string.flora_shell_community_name,
                R.string.flora_shell_community_private_badge,
                R.string.flora_shell_community_members,
                R.string.flora_shell_community_subscribe,
                R.string.flora_shell_community_empty,
            ),
            FloraShellCommunityStrings.ALL,
        )
    }

    @Test
    fun `community subscribe control stays disabled without a community plane`() {
        assertFalse(COMMUNITY_SUBSCRIBE_ENABLED)
        assertTrue(COMMUNITY_FIXTURE_IS_PRIVATE)
    }

    @Test
    fun `community fixture posts keep distinct texts and zero counters`() {
        assertEquals(3, communityFixturePosts.size)
        assertEquals(
            listOf(
                Triple("Ника", "@nika", "5 мин"),
                Triple("Тимур", "@timur", "2 ч"),
                Triple("Вера", "@vera", "3 д"),
            ),
            communityFixturePosts.map { Triple(it.displayName, it.username, it.time) },
        )
        assertEquals(
            listOf(
                "Открываю сообщество: здесь будем делиться тихими находками.",
                "Собрал подборку книг на выходные — добавляйте свои.",
                "Спасибо всем, кто присоединился к обсуждению.",
            ),
            communityFixturePosts.map { it.text },
        )
        assertEquals(3, communityFixturePosts.map { it.text }.distinct().size)
        assertTrue(
            communityFixturePosts.all {
                it.likesCount == 0 && it.commentsCount == 0 && it.repostsCount == 0
            },
        )
    }
}
