package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `messages` surface start state: the debug extra, the
 * `search`/`sort`/`empty` boxes and the visible string resources of
 * `apps/mobile/app/(tabs)/messages/index.tsx`. The exact texts behind the
 * resource keys are pinned by [FloraShellMessagesStringsTest].
 */
class FloraShellMessagesScreenTest {

    @Test
    fun `messages extra maps to the messages screen`() {
        assertEquals(
            FloraShellScreen.Messages,
            floraShellScreenFromExtra("messages"),
        )
    }

    @Test
    fun `messages extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Messages"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("message"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("messages_list"))
        assertEquals(
            FloraShellScreen.MessagesThread,
            floraShellScreenFromExtra("messages_thread"),
        )
        assertEquals(
            FloraShellScreen.People,
            floraShellScreenFromExtra("people"),
        )
    }

    @Test
    fun `messages boxes carry their layout ids as test tags`() {
        assertEquals("search", FloraShellMessagesTags.SEARCH)
        assertEquals("sort", FloraShellMessagesTags.SORT)
        assertEquals("empty", FloraShellMessagesTags.EMPTY)
    }

    @Test
    fun `messages surface renders the source search sort and empty strings`() {
        assertEquals(
            R.string.flora_shell_messages_search,
            FloraShellMessagesStrings.SEARCH_PLACEHOLDER,
        )
        assertEquals(
            R.string.flora_shell_messages_sort,
            FloraShellMessagesStrings.SORT_LABEL,
        )
        assertEquals(
            R.string.flora_shell_messages_empty,
            FloraShellMessagesStrings.EMPTY,
        )
    }
}
