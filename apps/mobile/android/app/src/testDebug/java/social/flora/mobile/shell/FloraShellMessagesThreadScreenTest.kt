package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `messages_thread` surface start state: the debug extra, the
 * `empty`/`composer` boxes and the visible string resources of
 * `apps/mobile/app/(tabs)/messages/[conversationUuid].tsx` and
 * `components/messages/chat_thread_header.tsx`. The exact texts behind the
 * resource keys are pinned by [FloraShellMessagesThreadStringsTest].
 */
class FloraShellMessagesThreadScreenTest {

    @Test
    fun `messages thread extra maps to the thread screen`() {
        assertEquals(
            FloraShellScreen.MessagesThread,
            floraShellScreenFromExtra("messages_thread"),
        )
    }

    @Test
    fun `messages thread extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Messages_Thread"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("messages-thread"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("messages_threads"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("thread"))
        assertEquals(FloraShellScreen.Messages, floraShellScreenFromExtra("messages"))
    }

    @Test
    fun `messages thread boxes carry their layout ids as test tags`() {
        assertEquals("empty", FloraShellMessagesThreadTags.EMPTY)
        assertEquals("composer", FloraShellMessagesThreadTags.COMPOSER)
    }

    @Test
    fun `messages thread surface renders the source empty and composer strings`() {
        assertEquals(
            R.string.flora_shell_messages_thread_empty,
            FloraShellMessagesThreadStrings.EMPTY,
        )
        assertEquals(
            R.string.flora_shell_messages_thread_composer,
            FloraShellMessagesThreadStrings.COMPOSER,
        )
    }
}
