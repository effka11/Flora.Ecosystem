package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `messages` surface fixture, the pure folder/search/empty logic of
 * `apps/mobile/app/(tabs)/messages/index.tsx`
 * (`filterConversationsByFolder`, `searchListData`, `emptyListMessage`), the
 * unread badge format of `conversation_list_row.tsx` and the box test tags.
 */
class FloraShellMessagesScreenTest {

    private val fixtureText = mapOf(
        R.string.flora_shell_messages_fixture_aurora_name to "Аврора",
        R.string.flora_shell_messages_fixture_aurora_preview to "Вы: До встречи!",
        R.string.flora_shell_messages_fixture_vetrov_name to "Илья Ветров",
        R.string.flora_shell_messages_fixture_vetrov_preview to
            "Собрал плейлист для вечерней прогулки.",
        R.string.flora_shell_messages_fixture_mira_name to "Мира",
        R.string.flora_shell_messages_fixture_mira_preview to
            "Новый пост в сообществе «Тишина».",
        R.string.flora_shell_messages_fixture_lev_name to "Лев",
        R.string.flora_shell_messages_fixture_lev_preview to
            "Вы: Проверяю новую ленту на нативном shell.",
    )

    private val fixture = messagesFixtureConversations { res -> fixtureText.getValue(res) }

    private fun visible(
        folder: FloraMessagesFolder,
        query: String,
    ): List<FloraConversation> =
        messagesVisibleConversations(folder, fixture, query)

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
        assertEquals(
            R.string.flora_shell_messages_empty_archive,
            FloraShellMessagesStrings.EMPTY_ARCHIVE,
        )
        assertEquals(
            R.string.flora_shell_messages_empty_folder,
            FloraShellMessagesStrings.EMPTY_FOLDER,
        )
        assertEquals(
            R.string.flora_shell_messages_empty_search,
            FloraShellMessagesStrings.EMPTY_SEARCH,
        )
        assertEquals(
            R.string.flora_shell_messages_search_tag_general,
            FloraShellMessagesStrings.SEARCH_TAG_GENERAL,
        )
        assertEquals(
            R.string.flora_shell_messages_search_tag_exact,
            FloraShellMessagesStrings.SEARCH_TAG_EXACT,
        )
    }

    @Test
    fun `messages folders keep the source All and Archive order`() {
        assertEquals(
            listOf(FloraMessagesFolder.All, FloraMessagesFolder.Archive),
            FloraMessagesFolder.entries,
        )
        assertEquals(
            listOf(
                R.string.flora_shell_messages_folder_all,
                R.string.flora_shell_messages_folder_archive,
            ),
            FloraMessagesFolder.entries.map { it.labelRes },
        )
    }

    @Test
    fun `messages fixture keeps the four source-like conversation rows`() {
        assertEquals(4, fixture.size)
        assertEquals(
            listOf("@aurora", "@vetrov", "@mira", "@lev"),
            fixture.map { it.username },
        )
        assertEquals(
            listOf("Аврора", "Илья Ветров", "Мира", "Лев"),
            fixture.map { it.displayName },
        )
        assertEquals(
            listOf(
                "Вы: До встречи!",
                "Собрал плейлист для вечерней прогулки.",
                "Новый пост в сообществе «Тишина».",
                "Вы: Проверяю новую ленту на нативном shell.",
            ),
            fixture.map { it.preview },
        )
        assertEquals(listOf(2, 0, 105, 0), fixture.map { it.unreadCount })
        assertEquals(listOf(true, false, false, true), fixture.map { it.online })
        assertEquals(listOf(false, false, false, true), fixture.map { it.archived })
    }

    @Test
    fun `unread badge caps counts above ninety nine`() {
        assertEquals("1", messagesUnreadBadgeText(1))
        assertEquals("2", messagesUnreadBadgeText(2))
        assertEquals("99", messagesUnreadBadgeText(99))
        assertEquals("99+", messagesUnreadBadgeText(100))
        assertEquals("99+", messagesUnreadBadgeText(105))
    }

    @Test
    fun `blank search lists the selected folder fixture`() {
        assertEquals(
            listOf("@aurora", "@vetrov", "@mira"),
            visible(FloraMessagesFolder.All, "").map { it.username },
        )
        assertEquals(
            listOf("@aurora", "@vetrov", "@mira"),
            visible(FloraMessagesFolder.All, "   ").map { it.username },
        )
        assertEquals(
            listOf("@lev"),
            visible(FloraMessagesFolder.Archive, "").map { it.username },
        )
        assertEquals(
            listOf("@lev"),
            visible(FloraMessagesFolder.Archive, "   ").map { it.username },
        )
        // Blank mode filters the supplied corpus; it does not fall back to a fixture.
        assertTrue(
            messagesVisibleConversations(FloraMessagesFolder.All, emptyList(), "").isEmpty(),
        )
    }

    @Test
    fun `search filters the fixture union case-insensitively`() {
        assertEquals(
            listOf("@aurora"),
            visible(FloraMessagesFolder.All, "аВрОрА").map { it.username },
        )
        assertEquals(
            listOf("@vetrov"),
            visible(FloraMessagesFolder.All, "VETROV").map { it.username },
        )
        assertEquals(
            listOf("@mira"),
            visible(FloraMessagesFolder.All, "тишина").map { it.username },
        )
        assertEquals(
            listOf("@lev"),
            visible(FloraMessagesFolder.All, "нативном shell").map { it.username },
        )
        assertEquals(
            listOf("@aurora", "@lev"),
            visible(FloraMessagesFolder.All, "вы:").map { it.username },
        )
        // A non-empty query drops the folder filter and searches every conversation.
        assertEquals(
            listOf("@aurora"),
            visible(FloraMessagesFolder.Archive, "aurora").map { it.username },
        )
        assertEquals(
            listOf("@lev"),
            visible(FloraMessagesFolder.All, "проверяю").map { it.username },
        )
    }

    @Test
    fun `search dedupes conversations by username`() {
        val duplicated = fixture + fixture
        assertEquals(
            listOf("@aurora"),
            messagesVisibleConversations(FloraMessagesFolder.All, duplicated, "aurora")
                .map { it.username },
        )
        assertEquals(
            2,
            messagesVisibleConversations(FloraMessagesFolder.All, duplicated, "вы:").size,
        )
        assertEquals(
            4,
            messagesVisibleConversations(FloraMessagesFolder.All, duplicated, "а").size,
        )
    }

    @Test
    fun `search without matches yields the search empty text`() {
        assertTrue(visible(FloraMessagesFolder.All, "затмение").isEmpty())
        assertEquals(
            R.string.flora_shell_messages_empty_search,
            messagesEmptyMessageRes(
                FloraMessagesFolder.All,
                fixture.size,
                hasSearch = true,
            ),
        )
    }

    @Test
    fun `non empty search wins over every folder and count`() {
        for (folder in FloraMessagesFolder.entries) {
            for (total in listOf(0, fixture.size)) {
                assertEquals(
                    "$folder total=$total must fall back to the search empty text",
                    R.string.flora_shell_messages_empty_search,
                    messagesEmptyMessageRes(folder, total, hasSearch = true),
                )
            }
        }
    }

    @Test
    fun `archive folder has its own empty text even without conversations`() {
        assertEquals(
            R.string.flora_shell_messages_empty_archive,
            messagesEmptyMessageRes(FloraMessagesFolder.Archive, totalCount = 0, hasSearch = false),
        )
        assertEquals(
            R.string.flora_shell_messages_empty_archive,
            messagesEmptyMessageRes(
                FloraMessagesFolder.Archive,
                totalCount = fixture.size,
                hasSearch = false,
            ),
        )
    }

    @Test
    fun `all folder picks no conversations or the source search fallback`() {
        assertEquals(
            R.string.flora_shell_messages_empty,
            messagesEmptyMessageRes(FloraMessagesFolder.All, totalCount = 0, hasSearch = false),
        )
        assertEquals(
            R.string.flora_shell_messages_empty_search,
            messagesEmptyMessageRes(
                FloraMessagesFolder.All,
                totalCount = fixture.size,
                hasSearch = false,
            ),
        )
    }

    @Test
    fun `blank search keeps the folder message and source fallback`() {
        assertFalse(messagesHasSearch(""))
        assertFalse(messagesHasSearch("   "))
        assertTrue(messagesHasSearch("flora"))

        assertEquals(
            R.string.flora_shell_messages_empty_archive,
            messagesEmptyMessageRes(
                FloraMessagesFolder.Archive,
                fixture.size,
                hasSearch = messagesHasSearch("   "),
            ),
        )
        assertEquals(
            R.string.flora_shell_messages_empty_search,
            messagesEmptyMessageRes(
                FloraMessagesFolder.All,
                fixture.size,
                hasSearch = messagesHasSearch("   "),
            ),
        )
    }
}
