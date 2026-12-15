package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `messages_thread` surface: the debug extra, the `empty`/`composer`
 * boxes, the four source-like fixture messages, the source empty-state
 * precedence and the shared `FloraThreadHeader` contract of
 * `components/messages/chat_thread_header.tsx`. The exact texts behind the
 * resource keys are pinned by [FloraShellMessagesThreadStringsTest].
 */
class FloraShellMessagesThreadScreenTest {

    private val fixtureText = mapOf(
        R.string.flora_shell_messages_thread_fixture_incoming to "Привет! Как дела?",
        R.string.flora_shell_messages_thread_fixture_reply to "Всё хорошо, спасибо!",
        R.string.flora_shell_messages_thread_fixture_playlist to
            "Собрал плейлист для вечерней прогулки.",
        R.string.flora_shell_messages_thread_fixture_bye to "До встречи!",
        R.string.flora_shell_messages_thread_fixture_time to "12:04",
    )

    private val fixture = messagesThreadFixtureMessages { res -> fixtureText.getValue(res) }

    private val headerFile = File(
        "src/debug/java/social/flora/mobile/shell/chrome/FloraThreadHeader.kt",
    )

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
    fun `messages thread surface renders the source strings`() {
        assertEquals(
            R.string.flora_shell_messages_thread_empty,
            FloraShellMessagesThreadStrings.EMPTY,
        )
        assertEquals(
            R.string.flora_shell_messages_thread_composer,
            FloraShellMessagesThreadStrings.COMPOSER,
        )
        assertEquals(
            R.string.flora_shell_messages_thread_peer,
            FloraShellMessagesThreadStrings.PEER,
        )
        assertEquals(
            R.string.flora_shell_messages_thread_online,
            FloraShellMessagesThreadStrings.ONLINE,
        )
        assertEquals(
            R.string.flora_shell_messages_thread_back,
            FloraShellMessagesThreadStrings.BACK,
        )
        assertEquals(
            R.string.flora_shell_messages_thread_more,
            FloraShellMessagesThreadStrings.MORE,
        )
        assertEquals(
            R.string.flora_shell_messages_thread_fixture_incoming,
            FloraShellMessagesThreadStrings.FIXTURE_INCOMING,
        )
        assertEquals(
            R.string.flora_shell_messages_thread_fixture_reply,
            FloraShellMessagesThreadStrings.FIXTURE_REPLY,
        )
        assertEquals(
            R.string.flora_shell_messages_thread_fixture_playlist,
            FloraShellMessagesThreadStrings.FIXTURE_PLAYLIST,
        )
        assertEquals(
            R.string.flora_shell_messages_thread_fixture_bye,
            FloraShellMessagesThreadStrings.FIXTURE_BYE,
        )
        assertEquals(
            R.string.flora_shell_messages_thread_fixture_time,
            FloraShellMessagesThreadStrings.FIXTURE_TIME,
        )
        assertEquals(
            R.string.flora_shell_messages_thread_compose_emoji,
            FloraShellMessagesThreadStrings.COMPOSE_EMOJI,
        )
        assertEquals(
            R.string.flora_shell_messages_thread_compose_add,
            FloraShellMessagesThreadStrings.COMPOSE_ADD,
        )
        assertEquals(
            R.string.flora_shell_messages_thread_compose_send,
            FloraShellMessagesThreadStrings.COMPOSE_SEND,
        )
    }

    @Test
    fun `messages thread fixture keeps the four source-like messages in order`() {
        assertEquals(4, fixture.size)
        assertEquals(
            listOf(
                "Привет! Как дела?",
                "Всё хорошо, спасибо!",
                "Собрал плейлист для вечерней прогулки.",
                "До встречи!",
            ),
            fixture.map { it.text },
        )
        assertEquals(List(4) { "12:04" }, fixture.map { it.time })
    }

    @Test
    fun `messages thread fixture marks peer and own bubbles`() {
        assertEquals(
            listOf(false, true, false, true),
            fixture.map { it.fromMe },
        )
        assertEquals(2, fixture.count { !it.fromMe })
        assertEquals(2, fixture.count { it.fromMe })
    }

    @Test
    fun `empty fixture renders the source empty text and messages win over it`() {
        assertEquals(
            R.string.flora_shell_messages_thread_empty,
            messagesThreadEmptyMessageRes(emptyList()),
        )
        assertNull(messagesThreadEmptyMessageRes(fixture))
        assertNull(messagesThreadEmptyMessageRes(listOf(fixture.first())))
        assertTrue(fixture.isNotEmpty())
    }

    @Test
    fun `thread header declares the shared chrome contract`() {
        assertTrue(
            "missing ${headerFile.absolutePath} (user.dir=${System.getProperty("user.dir")})",
            headerFile.isFile,
        )
        val source = headerFile.readText()

        assertTrue(
            "FloraThreadHeader must live in the chrome package",
            source.contains("package social.flora.mobile.shell.chrome"),
        )
        val signature = Regex(
            """internal\s+fun\s+FloraThreadHeader\s*\(\s*""" +
                """onBack:\s*\(\)\s*->\s*Unit,\s*""" +
                """onMore:\s*\(\)\s*->\s*Unit,\s*""" +
                """modifier:\s*Modifier\s*=\s*Modifier,?\s*\)""",
        ).find(source)
        assertTrue(
            "FloraThreadHeader must keep (onBack, onMore, modifier = Modifier)",
            signature != null,
        )
        for (key in listOf(
            "flora_shell_messages_thread_back",
            "flora_shell_messages_thread_more",
            "flora_shell_messages_thread_peer",
            "flora_shell_messages_thread_online",
        )) {
            assertTrue(
                "FloraThreadHeader must reference R.string.$key",
                source.contains("R.string.$key"),
            )
        }
        assertTrue("header row must respect the status bar", source.contains("statusBarsPadding()"))
        assertTrue("header row starts 15 dp below the status bar", source.contains("padding(top = 15.dp)"))
        assertTrue("header renders the source avatar", source.contains("FloraAvatar("))
        assertTrue("header closes with the #232425 divider", source.contains("0xFF232425"))
    }
}
