package social.flora.mobile.feature.messages

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.ApiResult
import social.flora.ffi.contracts.BridgeApiResponseHeadersDto
import social.flora.i18n.FloraI18nKeys
import social.flora.mobile.shell.FloraShellFixture

class MessagesLogicTest {

    private val copy = MessagesCopy(
        decrypting = "Расшифровка…",
        noMessages = "Нет сообщений",
        decryptUnavailable = "Не удалось расшифровать",
        you = "Вы",
        unknownSender = "Участник",
    )

    private fun conversation(
        uuid: String,
        peer: String,
        name: String = peer,
        username: String = peer,
        content: String? = null,
        at: String = "2025-12-20T10:00:00Z",
        fromMe: Boolean = false,
        read: Boolean = false,
        unread: Int = 0,
        encrypted: Boolean = false,
    ) = MessagesConversation(
        conversationUuid = uuid,
        otherUserUuid = peer,
        otherUsername = username,
        otherDisplayName = name,
        lastMessageContent = content,
        lastMessageAt = at,
        lastMessageIsFromMe = fromMe,
        lastMessageIsRead = read,
        unreadCount = unread,
        lastMessageEncryptedForMe = encrypted,
    )

    @Test
    fun `conversation preview mirrors RN formatConversationPreview`() {
        assertEquals("Вы: 😢", formatConversationPreview(true, "😢", copy))
        assertEquals("Фото", formatConversationPreview(false, "  Фото ", copy))
        assertEquals("Нет сообщений", formatConversationPreview(false, "", copy))
        assertEquals("Нет сообщений", formatConversationPreview(false, "…", copy))
        assertEquals("Нет сообщений", formatConversationPreview(true, "   ", copy))
        assertEquals("Расшифровка…", formatConversationPreview(false, "Расшифровка…", copy))
        assertEquals("Расшифровка…", formatConversationPreview(true, "Расшифровка…", copy))
        assertEquals(
            "Вы: Не удалось расшифровать",
            formatConversationPreview(true, "🔒", copy),
        )
        assertEquals("Не удалось расшифровать", formatConversationPreview(false, "🔒", copy))
        val long = "я".repeat(MESSAGES_PREVIEW_MAX_LEN + 5)
        assertEquals("Вы: " + "я".repeat(MESSAGES_PREVIEW_MAX_LEN) + "…", formatConversationPreview(true, long, copy))
        assertEquals(
            "я".repeat(MESSAGES_PREVIEW_MAX_LEN),
            formatConversationPreview(false, "я".repeat(MESSAGES_PREVIEW_MAX_LEN), copy),
        )
    }

    @Test
    fun `group preview uses sender fallback and me prefix`() {
        assertEquals("Участник: Привет!", formatGroupListPreview(" Привет! ", false, null, copy))
        assertEquals("Алексей: Привет!", formatGroupListPreview("Привет!", false, "Алексей", copy))
        assertEquals("Алексей: Привет!", formatGroupListPreview("Привет!", false, "Алексей", copy))
        assertEquals("Участник: Привет!", formatGroupListPreview("Привет!", false, null, copy))
        assertEquals("Участник: Привет!", formatGroupListPreview("Привет!", false, "   ", copy))
        assertEquals("Вы: Привет!", formatGroupListPreview("Привет!", true, "Алексей", copy))
        assertEquals("Нет сообщений", formatGroupListPreview("", false, "Алексей", copy))
        assertEquals("Нет сообщений", formatGroupListPreview("…", false, "Алексей", copy))
        assertEquals("Расшифровка…", formatGroupListPreview("Расшифровка…", false, "Алексей", copy))
        assertEquals("Алексей: Не удалось расшифровать", formatGroupListPreview("🔒", false, "Алексей", copy))
        assertEquals("Расшифровка…", formatGroupListPreview("Расшифровка…", true, null, copy))
    }

    @Test
    fun `conversation row preview and last message receipt state`() {
        val dm = conversation(
            "c1",
            "u1",
            content = "😢",
            fromMe = true,
            read = true,
        )
        assertEquals("Вы: 😢", messagesConversationRowPreview(dm, copy))
        assertEquals(
            MessagesReceiptState.READ,
            conversationLastMessageState(isFromMe = true, isRead = true),
        )
        assertEquals(
            MessagesReceiptState.SENT,
            conversationLastMessageState(isFromMe = true, isRead = false),
        )
        assertEquals(
            MessagesReceiptState.SENDING,
            conversationLastMessageState(isFromMe = true, isRead = false, isSending = true),
        )
        assertNull(conversationLastMessageState(isFromMe = false, isRead = true))
        assertNull(conversationLastMessageState(isFromMe = false, isRead = false, isSending = true))

        val encrypted = conversation("c2", "u2", content = null, encrypted = true)
        assertEquals("Расшифровка…", messagesConversationRowPreview(encrypted, copy))
        val empty = conversation("c3", "u3", content = null)
        assertEquals("Нет сообщений", messagesConversationRowPreview(empty, copy))
    }

    @Test
    fun `group row preview falls back to group last message`() {
        val group = MessagesGroup(
            conversationUuid = "g1",
            title = "Flora Дизайн",
            lastMessagePreview = null,
            lastMessageIsFromMe = false,
            lastMessageSenderDisplayName = "Алексей",
        )
        assertEquals("Алексей: Привет!", messagesGroupRowPreview(group, "Привет!", copy))
        assertEquals("Нет сообщений", messagesGroupRowPreview(group, "", copy))
        val withPreview = group.copy(lastMessagePreview = "Текст")
        assertEquals("Алексей: Текст", messagesGroupRowPreview(withPreview, "", copy))
        val mine = group.copy(lastMessageIsFromMe = true)
        assertEquals("Вы: Привет!", messagesGroupRowPreview(mine, "Привет!", copy))
    }

    @Test
    fun `baseline list rows sort newest first and filter by folder and sort`() {
        val items = MessagesFixture.baselineConversations()
        val rows = buildMessagesListRows(
            conversations = items,
            groups = emptyList(),
            folder = MESSAGES_ALL_FOLDER,
            sortBy = MessagesSort.RECENT,
            archivedByPeer = emptySet(),
            archivedByConversation = emptySet(),
            membershipByFolderId = emptyMap(),
        )
        assertEquals(
            listOf("Константин", "test123", "Mentos", "Дашуля", "Дина Озерских"),
            rows.map { (it as MessagesListRow.Dm).conversation.displayName },
        )
        assertEquals(
            listOf(
                "Вы: 😢",
                "Вы: Фото",
                "Вручную могу обновить",
                "👋",
                "Вы: я хотел сгонять посмотреть но проснулся в час только(",
            ),
            rows.map { row ->
                val dm = (row as MessagesListRow.Dm).conversation
                messagesConversationRowPreview(dm, messagesCopyForTest())
            },
        )
        val receipts = items.map {
            conversationLastMessageState(it.lastMessageIsFromMe, it.lastMessageIsRead)
        }
        assertEquals(
            listOf(
                MessagesReceiptState.READ,
                MessagesReceiptState.SENT,
                null,
                null,
                MessagesReceiptState.READ,
            ),
            receipts,
        )
        assertEquals("👋", formatConversationPreview(false, "👋", messagesCopyForTest()))

        val unreadItems = items.map { item ->
            if (item.otherUserUuid == MessagesFixture.KonstantinUserUuid ||
                item.otherUserUuid == MessagesFixture.DinaUserUuid
            ) {
                item.copy(unreadCount = 2)
            } else {
                item
            }
        }
        val unreadRows = buildMessagesListRows(
            conversations = unreadItems,
            groups = emptyList(),
            folder = MESSAGES_ALL_FOLDER,
            sortBy = MessagesSort.UNREAD,
            archivedByPeer = emptySet(),
            archivedByConversation = emptySet(),
            membershipByFolderId = emptyMap(),
        )
        assertEquals(
            listOf("Константин", "Дина Озерских"),
            unreadRows.map { (it as MessagesListRow.Dm).conversation.displayName },
        )
    }

    @Test
    fun `folder membership archive and group merge rules match RN`() {
        val items = MessagesFixture.baselineConversations()
        val archived = filterConversationsByFolder(
            items,
            MESSAGES_ALL_FOLDER,
            archivedByPeer = setOf(MessagesFixture.MentosUserUuid),
        )
        assertEquals(4, archived.size)
        assertFalse(archived.any { it.otherUserUuid == MessagesFixture.MentosUserUuid })
        assertEquals(
            listOf("Mentos"),
            filterConversationsByFolder(
                items,
                MESSAGES_ARCHIVE_FOLDER_ID,
                archivedByPeer = setOf(MessagesFixture.MentosUserUuid),
            ).map { it.displayName },
        )
        val members = mapOf(
            "f1" to listOf(
                MessagesFixture.KonstantinUserUuid,
                MessagesFixture.DashulyaUserUuid,
            ),
        )
        val custom = filterConversationsByFolder(
            items,
            "f1",
            archivedByPeer = emptySet(),
            membershipByFolderId = members,
        )
        assertEquals(listOf("Константин", "Дашуля"), custom.map { it.displayName })
        assertTrue(
            filterConversationsByFolder(items, "unknown", emptySet(), members).isEmpty(),
        )
        assertTrue(
            filterConversationsByFolder(
                items,
                "f1",
                archivedByPeer = setOf(MessagesFixture.KonstantinUserUuid),
                membershipByFolderId = members,
            ).map { it.displayName } == listOf("Дашуля"),
        )

        val group = MessagesFixture.groups(FloraShellFixture.MessagesFolders).single()
        assertTrue(filterGroupsByFolder(listOf(group), "f1", emptySet()).isEmpty())
        assertTrue(filterGroupsByFolder(listOf(group), MESSAGES_ARCHIVE_FOLDER_ID, emptySet()).isEmpty())
        assertEquals(1, filterGroupsByFolder(listOf(group), MESSAGES_ARCHIVE_FOLDER_ID, setOf(group.conversationUuid)).size)
        assertEquals(1, filterGroupsByFolder(listOf(group), MESSAGES_ALL_FOLDER, emptySet()).size)
        assertTrue(filterGroupsByFolder(listOf(group), MESSAGES_ALL_FOLDER, setOf(group.conversationUuid)).isEmpty())

        val merged = buildMessagesListRows(
            conversations = filterConversationsByFolder(items, MESSAGES_ALL_FOLDER, archivedByPeer = setOf(MessagesFixture.MentosUserUuid)),
            groups = listOf(group),
            folder = MESSAGES_ALL_FOLDER,
            sortBy = MessagesSort.RECENT,
            archivedByPeer = setOf(MessagesFixture.MentosUserUuid),
            archivedByConversation = emptySet(),
            membershipByFolderId = emptyMap(),
        )
        assertEquals(
            listOf("Константин", "Flora Дизайн", "test123", "Дашуля", "Дина Озерских"),
            merged.map { row ->
                when (row) {
                    is MessagesListRow.Dm -> row.conversation.displayName
                    is MessagesListRow.GroupChat -> row.group.title
                }
            },
        )
        val unreadMerged = buildMessagesListRows(
            conversations = items.map { if (it.otherUserUuid == MessagesFixture.KonstantinUserUuid) it.copy(unreadCount = 1) else it },
            groups = listOf(group),
            folder = MESSAGES_ALL_FOLDER,
            sortBy = MessagesSort.UNREAD,
            archivedByPeer = emptySet(),
            archivedByConversation = emptySet(),
            membershipByFolderId = emptyMap(),
        )
        assertEquals(2, unreadMerged.size)
        assertEquals(1, unreadMerged.count { it is MessagesListRow.GroupChat })
    }

    @Test
    fun `search filters by name username preview and group title`() {
        val items = MessagesFixture.baselineConversations()
        val rows = buildMessagesListRows(
            conversations = items,
            groups = MessagesFixture.groups(FloraShellFixture.MessagesFolders),
            folder = MESSAGES_ALL_FOLDER,
            sortBy = MessagesSort.RECENT,
            archivedByPeer = emptySet(),
            archivedByConversation = emptySet(),
            membershipByFolderId = emptyMap(),
        )
        assertEquals(
            listOf("Константин"),
            searchMessagesListRows(rows, "кон", copy).map { (it as MessagesListRow.Dm).conversation.displayName },
        )
        assertEquals(
            listOf("test123"),
            searchMessagesListRows(rows, "TEST", copy).map { (it as MessagesListRow.Dm).conversation.displayName },
        )
        assertEquals(
            listOf("test123"),
            searchMessagesListRows(rows, "test123", copy).map { (it as MessagesListRow.Dm).conversation.displayName },
        )
        assertEquals(
            listOf("Mentos"),
            searchMessagesListRows(rows, "вручную", copy).map { (it as MessagesListRow.Dm).conversation.displayName },
        )
        assertEquals(
            listOf("Flora Дизайн"),
            searchMessagesListRows(rows, "дизайн", copy).map { (it as MessagesListRow.GroupChat).group.title },
        )
        assertEquals(
            listOf("Flora Дизайн"),
            searchMessagesListRows(rows, "привет", copy).map { (it as MessagesListRow.GroupChat).group.title },
        )
        assertTrue(searchMessagesListRows(rows, "   ", copy).isEmpty())
        assertTrue(searchMessagesListRows(rows, "zzz", copy).isEmpty())
    }

    @Test
    fun `empty list message keys pick archive folder and search branches`() {
        assertEquals("mobile.common.empty_search", emptyListMessageKey(true, 5, MESSAGES_ALL_FOLDER))
        assertEquals("mobile.messages.empty_archive", emptyListMessageKey(false, 0, MESSAGES_ARCHIVE_FOLDER_ID))
        assertEquals("mobile.messages.empty_folder", emptyListMessageKey(false, 3, "f1"))
        assertEquals("mobile.messages.empty", emptyListMessageKey(false, 0, MESSAGES_ALL_FOLDER))
        assertEquals("mobile.common.empty_search", emptyListMessageKey(false, 3, MESSAGES_ALL_FOLDER))
    }

    @Test
    fun `selection toggling kind and bulk delete copy match RN`() {
        assertEquals(setOf("c1"), enterConversationSelection("c1"))
        val one = toggleConversationSelection(null, "c1")
        assertEquals(setOf("c1"), one)
        val two = toggleConversationSelection(one, "c2")
        assertEquals(setOf("c1", "c2"), two)
        assertEquals(setOf("c2"), toggleConversationSelection(two, "c1"))
        assertNull(toggleConversationSelection(setOf("c2"), "c2"))

        assertEquals(MessagesSelectionKind.DM, messagesSelectionKind(1, 0))
        assertEquals(MessagesSelectionKind.DM, messagesSelectionKind(1, 1))
        assertEquals(MessagesSelectionKind.GROUP, messagesSelectionKind(0, 2))
        assertEquals(MessagesSelectionKind.DM, messagesSelectionKind(0, 0))

        val singleDm = bulkDeleteCopy(1, 0)
        assertEquals("mobile.messages.delete_chat_title", singleDm.titleKey)
        assertNull(singleDm.titleCount)
        assertEquals("mobile.messages.delete_chats_body", singleDm.bodyKey)
        assertEquals("mobile.common.delete", singleDm.actionKey)

        val manyDms = bulkDeleteCopy(2, 0)
        assertEquals("mobile.messages.delete_many_title", manyDms.titleKey)
        assertEquals(2, manyDms.titleCount)
        assertEquals("mobile.messages.delete_chats_body", manyDms.bodyKey)
        assertEquals("mobile.common.delete", manyDms.actionKey)

        val mixed = bulkDeleteCopy(1, 1)
        assertEquals("mobile.messages.delete_many_title", mixed.titleKey)
        assertEquals(2, mixed.titleCount)
        assertEquals("mobile.messages.delete_chats_body", mixed.bodyKey)

        val singleGroup = bulkDeleteCopy(0, 1)
        assertEquals("mobile.messages.exit_group_title", singleGroup.titleKey)
        assertNull(singleGroup.titleCount)
        assertEquals("mobile.messages.exit_group_body", singleGroup.bodyKey)
        assertEquals("mobile.messages.exit_group_action", singleGroup.actionKey)

        val manyGroups = bulkDeleteCopy(0, 3)
        assertEquals("mobile.messages.exit_groups_title", manyGroups.titleKey)
        assertEquals(3, manyGroups.titleCount)
        assertEquals("mobile.messages.exit_group_body", manyGroups.bodyKey)
        assertEquals("mobile.messages.exit_group_action", manyGroups.actionKey)
    }

    @Test
    fun `group skipped alerts match the three bulk actions`() {
        val muteWithDms = groupSkippedAlert(MessagesGroupSkipAction.MUTE, hasDms = true)
        assertEquals("mobile.messages.skip.mute_title_dms", muteWithDms.titleKey)
        assertEquals("mobile.messages.skip.mute_body", muteWithDms.bodyKey)
        val muteNoDms = groupSkippedAlert(MessagesGroupSkipAction.MUTE, hasDms = false)
        assertEquals("mobile.messages.skip.title_none", muteNoDms.titleKey)
        assertEquals("mobile.messages.skip.mute_body", muteNoDms.bodyKey)

        val unmuteWithDms = groupSkippedAlert(MessagesGroupSkipAction.UNMUTE, hasDms = true)
        assertEquals("mobile.messages.skip.unmute_title_dms", unmuteWithDms.titleKey)
        assertEquals("mobile.messages.skip.unmute_body", unmuteWithDms.bodyKey)
        val unmuteNoDms = groupSkippedAlert(MessagesGroupSkipAction.UNMUTE, hasDms = false)
        assertEquals("mobile.messages.skip.title_none", unmuteNoDms.titleKey)
        assertEquals("mobile.messages.skip.unmute_body", unmuteNoDms.bodyKey)

        val folderWithDms = groupSkippedAlert(MessagesGroupSkipAction.FOLDER, hasDms = true)
        assertEquals("mobile.messages.skip.folder_title_dms", folderWithDms.titleKey)
        assertEquals("mobile.messages.skip.folder_body", folderWithDms.bodyKey)
        val folderNoDms = groupSkippedAlert(MessagesGroupSkipAction.FOLDER, hasDms = false)
        assertEquals("mobile.messages.skip.title_none", folderNoDms.titleKey)
        assertEquals("mobile.messages.skip.folder_body", folderNoDms.bodyKey)
    }

    @Test
    fun `selection helpers resolve archived muted and group sets`() {
        val items = MessagesFixture.baselineConversations()
        val groups = MessagesFixture.groups(FloraShellFixture.MessagesFolders)
        val dms = selectedDmConversations(
            setOf(MessagesFixture.KonstantinConversationUuid, MessagesFixture.DinaConversationUuid),
            items,
        )
        assertEquals(listOf("Константин", "Дина Озерских"), dms.map { it.displayName })
        assertTrue(selectedDmConversations(null, items).isEmpty())
        assertTrue(selectedGroupChats(null, groups).isEmpty())
        assertEquals(1, selectedGroupChats(setOf(groups.single().conversationUuid), groups).size)

        assertFalse(selectionAllArchived(emptyList(), emptyList(), emptySet(), emptySet()))
        assertTrue(
            selectionAllArchived(
                dms,
                emptyList(),
                archivedByPeer = setOf(
                    MessagesFixture.KonstantinUserUuid,
                    MessagesFixture.DinaUserUuid,
                ),
                archivedByConversation = emptySet(),
            ),
        )
        assertFalse(
            selectionAllArchived(
                dms,
                emptyList(),
                archivedByPeer = setOf(MessagesFixture.KonstantinUserUuid),
                archivedByConversation = emptySet(),
            ),
        )
        assertTrue(
            selectionAllArchived(
                dms.take(1),
                groups,
                archivedByPeer = setOf(MessagesFixture.KonstantinUserUuid),
                archivedByConversation = setOf(groups.single().conversationUuid),
            ),
        )
        assertTrue(selectionAnyMuted(dms, setOf(MessagesFixture.DinaUserUuid)))
        assertFalse(selectionAnyMuted(dms, setOf(MessagesFixture.MentosUserUuid)))
        assertFalse(selectionAnyMuted(emptyList(), setOf(MessagesFixture.DinaUserUuid)))
    }

    @Test
    fun `folder icon count visible folders limits and normalization`() {
        assertEquals(0, countArchivedForFolderIcon(emptySet(), emptySet()))
        assertEquals(2, countArchivedForFolderIcon(setOf("a", "b"), setOf("g1"), null))
        assertEquals(
            3,
            countArchivedForFolderIcon(
                archivedByPeer = setOf("a", "b"),
                archivedByConversation = setOf("dm1", "g1"),
                dmConversationUuidsOfArchivedPeers = setOf("dm1"),
            ),
        )
        assertEquals(1, countArchivedForFolderIcon(setOf("u1"), setOf("dm1"), setOf("dm1")))

        assertEquals(4, maxCustomChatListFolders(0))
        assertEquals(3, maxCustomChatListFolders(1))
        assertEquals(2, maxCustomChatListFolders(1, maxIcons = 3))
        assertEquals(1, maxCustomChatListFolders(5, maxIcons = 2))

        assertTrue(canCreateChatListFolder(0, 3))
        assertFalse(canCreateChatListFolder(0, 4))
        assertTrue(canCreateChatListFolder(1, 2))
        assertFalse(canCreateChatListFolder(1, 3))
        assertTrue(canArchiveChatListPeer(0, 3))
        assertFalse(canArchiveChatListPeer(0, 4))
        assertTrue(canArchiveChatListPeer(1, 4))

        val folders = listOf(
            MessagesFolder(id = "f1", label = "Личные", icon = "heart-outline"),
            MessagesFolder(id = "f2", label = "Работа", icon = "briefcase-outline"),
            MessagesFolder(id = "f3", label = "Учёба", icon = "book-outline"),
            MessagesFolder(id = "f4", label = "Игры", icon = "game-controller-outline"),
            MessagesFolder(id = "f1", label = "Дубль"),
        )
        assertEquals(
            listOf("f1", "f2", "f3", "f4"),
            visibleChatFolders(0, folders, "Архив").map { it.id },
        )
        val archived = visibleChatFolders(1, folders, "Архив")
        assertEquals(listOf("f1", "f2", "f3", MESSAGES_ARCHIVE_FOLDER_ID), archived.map { it.id })
        assertEquals("Архив", archived.last().label)
        assertEquals(
            listOf("f1", "f2", "f3", MESSAGES_ARCHIVE_FOLDER_ID),
            visibleChatFolders(
                2,
                folders + MessagesFolder(id = MESSAGES_ARCHIVE_FOLDER_ID, label = "Архив"),
                "Архив",
            ).map { it.id },
        )
        val pages = chatListFolderPageIds(archived)
        assertEquals(
            listOf(MESSAGES_ALL_FOLDER, "f1", "f2", "f3", MESSAGES_ARCHIVE_FOLDER_ID),
            pages,
        )
        assertEquals(0, chatListFolderPageIndex(pages, MESSAGES_ALL_FOLDER))
        assertEquals(4, chatListFolderPageIndex(pages, MESSAGES_ARCHIVE_FOLDER_ID))
        assertEquals(0, chatListFolderPageIndex(pages, "gone"))
        assertEquals(listOf(MESSAGES_ALL_FOLDER), chatListFolderPageIds(emptyList()))

        assertEquals(MESSAGES_ALL_FOLDER, normalizeChatListFolder("all", 0, setOf("f1")))
        assertEquals(MESSAGES_ALL_FOLDER, normalizeChatListFolder("archived", 0, setOf("f1")))
        assertEquals(MESSAGES_ARCHIVE_FOLDER_ID, normalizeChatListFolder("archived", 2, setOf("f1")))
        assertEquals("f1", normalizeChatListFolder("f1", 0, setOf("f1")))
        assertEquals(MESSAGES_ALL_FOLDER, normalizeChatListFolder("gone", 0, setOf("f1")))
        assertEquals("gone", normalizeChatListFolder("gone", 0, null))

        assertEquals(
            "archive-outline",
            messagesFolderIcon(MessagesFolder(id = MESSAGES_ARCHIVE_FOLDER_ID, label = "Архив")),
        )
        assertEquals(
            "people-outline",
            messagesFolderIcon(MessagesFolder(id = "g", label = "Группы", kind = "group")),
        )
        assertEquals(
            "heart-outline",
            messagesFolderIcon(MessagesFolder(id = "f", label = "Личные", icon = "heart-outline")),
        )
        assertEquals(
            "folder-outline",
            messagesFolderIcon(MessagesFolder(id = "f", label = "Личные", icon = "not-an-icon")),
        )
        assertEquals(
            "folder-outline",
            messagesFolderIcon(MessagesFolder(id = "f", label = "Личные")),
        )
        assertEquals("Личные", folderDeleteBodyArg(MessagesFolder(id = "f", label = "Личные")))
    }

    @Test
    fun `folder creation validation candidates and group title input`() {
        val items = MessagesFixture.baselineConversations()
        assertEquals(5, messagesPersonCandidates(items, "").size)
        assertEquals(
            listOf("Константин"),
            messagesPersonCandidates(items, "  КОН ").map { it.displayName },
        )
        assertEquals(
            listOf("test123"),
            messagesPersonCandidates(items, "test").map { it.displayName },
        )
        assertEquals(
            5,
            messagesPersonCandidates(
                items + conversation("c9", "", name = "Ghost"),
                "",
            ).size,
        )
        assertEquals("Папка", normalizeFolderLabel("   ", "Папка"))
        assertEquals("Работа", normalizeFolderLabel("  Работа ", "Папка"))
        assertEquals("mobile.messages.folder.members_required", createFolderErrorKey(0))
        assertNull(createFolderErrorKey(1))

        assertEquals(
            MessagesGroupTitleResult.Valid("Группа"),
            normalizeGroupTitleInput("", "Группа"),
        )
        assertEquals(
            MessagesGroupTitleResult.Valid("Группа"),
            normalizeGroupTitleInput("   ", "Группа"),
        )
        assertEquals(
            MessagesGroupTitleResult.Valid("Команда"),
            normalizeGroupTitleInput("  Команда  ", "Группа"),
        )
        assertEquals(
            MessagesGroupTitleResult.Valid("я".repeat(MESSAGES_GROUP_TITLE_MAX)),
            normalizeGroupTitleInput("я".repeat(MESSAGES_GROUP_TITLE_MAX), "Группа"),
        )
        assertEquals(
            MessagesGroupTitleResult.Invalid("mobile.chat.group.title_too_long"),
            normalizeGroupTitleInput("я".repeat(MESSAGES_GROUP_TITLE_MAX + 1), "Группа"),
        )
        assertEquals(
            MessagesGroupTitleResult.Invalid("mobile.chat.group.title_multiline"),
            normalizeGroupTitleInput("a\nb", "Группа"),
        )
        assertEquals(
            MessagesGroupTitleResult.Invalid("mobile.chat.group.title_multiline"),
            normalizeGroupTitleInput("a\rb", "Группа"),
        )
    }

    @Test
    fun `group peer toggle enforces the peer cap and reports max_peers`() {
        val first = toggleGroupPeer(emptySet(), "u1")
        assertEquals(setOf("u1"), first.selected)
        assertNull(first.errorKey)
        val second = toggleGroupPeer(first.selected, "u2")
        assertEquals(setOf("u1", "u2"), second.selected)
        val removed = toggleGroupPeer(second.selected, "u1")
        assertEquals(setOf("u2"), removed.selected)

        val full = toggleGroupPeer(setOf("a", "b"), "c", maxPeers = 2)
        assertEquals(setOf("a", "b"), full.selected)
        assertEquals("mobile.chat.group.max_peers", full.errorKey)
        assertEquals(2, full.maxPeers)
        val removeWhileFull = toggleGroupPeer(setOf("a", "b"), "a", maxPeers = 2)
        assertEquals(setOf("b"), removeWhileFull.selected)
        assertNull(removeWhileFull.errorKey)
        assertEquals(127, MESSAGES_GROUP_MAX_PEER_SELECTION)
    }

    @Test
    fun `fixture fscp outcome and error keys`() {
        assertEquals(MessagesFscpOutcome.READY, fscpOutcomeForFixture("secret"))
        assertEquals(MessagesFscpOutcome.WRONG_PASSWORD, fscpOutcomeForFixture("wrong"))
        assertEquals(MessagesFscpOutcome.WRONG_PASSWORD, fscpOutcomeForFixture("  wrong  "))
        assertNull(fscpErrorKey(MessagesFscpOutcome.READY))
        assertEquals("mobile.chat.unlock.wrong_password", fscpErrorKey(MessagesFscpOutcome.WRONG_PASSWORD))
        assertEquals("mobile.chat.unlock.backup_not_found", fscpErrorKey(MessagesFscpOutcome.BACKUP_NOT_FOUND))
        assertEquals("mobile.chat.unlock.failed", fscpErrorKey(MessagesFscpOutcome.FAILED))
    }

    @Test
    fun `messaging api paths mirror the client core endpoints`() {
        assertEquals("/api/messaging/conversations", messagesConversationsPath())
        assertEquals("/api/messaging/conversations", messagesConversationsPath(""))
        assertEquals(
            "/api/messaging/conversations?cursor=c%201",
            messagesConversationsPath("c 1"),
        )
        assertEquals("/api/messaging/conversations?take=5", messagesConversationsPath(take = 5))
        assertEquals(
            "/api/messaging/conversations?cursor=c%201&take=5",
            messagesConversationsPath("c 1", take = 5),
        )
        assertEquals("/api/messaging/conversations", messagesConversationsPath(take = 0))
        assertEquals("/api/messaging/groups", messagesGroupsPath())
        assertEquals("/api/messaging/groups", messagesCreateGroupPath())
        assertEquals(
            "/api/messaging/conversations/conv",
            messagesDeleteConversationPath("conv"),
        )
        assertEquals(
            "/api/messaging/conversations/conv%201",
            messagesDeleteConversationPath(" conv 1 "),
        )
        assertEquals(
            "/api/messaging/conversations/conv?otherUserUuid=u%201",
            messagesDeleteConversationPath("conv", " u 1 "),
        )
        assertEquals(
            "/api/messaging/groups/g1/leave",
            messagesLeaveGroupPath("g1"),
        )
        assertEquals("/api/messaging/chat-list-overlay", messagesChatListOverlayPath())
        assertEquals("/api/messaging/chat-folders", messagesChatFoldersPath())
        assertEquals("/api/messaging/chat-folders/f%201", messagesDeleteChatFolderPath(" f 1 "))
        assertEquals(
            "/api/messaging/chat-folders/f1/members",
            messagesChatFolderMemberPath("f1"),
        )
        assertEquals(
            "/api/messaging/conversations/c1/archive?otherUserUuid=p1",
            messagesArchiveConversationPath("c1", "p1", archived = true),
        )
        assertEquals(
            "/api/messaging/conversations/c1/unarchive?otherUserUuid=p1",
            messagesArchiveConversationPath("c1", "p1", archived = false),
        )
        assertEquals(
            "/api/messaging/conversations/c1/mute?otherUserUuid=p1",
            messagesMuteConversationPath("c1", "p1", muted = true),
        )
        assertEquals(
            "/api/messaging/conversations/c1/unmute?otherUserUuid=p1",
            messagesMuteConversationPath("c1", "p1", muted = false),
        )
        assertEquals(
            "/api/messaging/groups/g1/archive",
            messagesArchiveGroupPath("g1", archived = true),
        )
        assertEquals(
            "/api/messaging/groups/g1/unarchive",
            messagesArchiveGroupPath("g1", archived = false),
        )
        assertEquals("a%20b", encodeMessagesSegment(" a b "))
        assertEquals("%D0%BF%D1%80%D0%B8%D0%B2%D0%B5%D1%82", encodeMessagesSegment("привет"))
    }

    @Test
    fun `parse messaging conversations page camel pascal and invalid payloads`() {
        val page = parseMessagesConversationsPage(
            Json.parseToJsonElement(
                """
                {
                  "items": [
                    {
                      "conversationUuid": "c1",
                      "otherUserUuid": "u1",
                      "otherUsername": "konstantin",
                      "otherDisplayName": "Константин",
                      "otherAvatarUuid": "av",
                      "otherAccountBlocked": false,
                      "lastMessageEncryptedForMe": "enc",
                      "lastMessageContent": "😢",
                      "lastMessageAt": "2025-12-20T12:00:00Z",
                      "lastMessageIsFromMe": true,
                      "lastMessageIsRead": true,
                      "unreadCount": 2,
                      "otherUserIsOnline": true,
                      "otherUserLastSeenAt": "2025-12-20T11:59:00Z"
                    },
                    {"conversationUuid": ""},
                    {"otherUserUuid": "missing-uuid"}
                  ],
                  "nextCursor": "next"
                }
                """.trimIndent(),
            ),
        )
        assertEquals(1, page.items.size)
        assertEquals("next", page.nextCursor)
        val item = page.items.single()
        assertEquals("c1", item.conversationUuid)
        assertEquals("u1", item.otherUserUuid)
        assertEquals("konstantin", item.normalizedUsername)
        assertEquals("Константин", item.displayName)
        assertEquals("av", item.otherAvatarUuid)
        assertTrue(item.lastMessageEncryptedForMe)
        assertEquals("😢", item.lastMessageContent)
        assertTrue(item.lastMessageIsFromMe)
        assertTrue(item.lastMessageIsRead)
        assertEquals(2, item.unreadCount)
        assertTrue(item.otherUserIsOnline)
        assertEquals("2025-12-20T11:59:00Z", item.otherUserLastSeenAt)

        val pascal = parseMessagesConversationsPage(
            Json.parseToJsonElement(
                """{"Items":[{"ConversationUuid":"c2","OtherUserUuid":"u2","OtherUsername":"@bob","OtherDisplayName":"","OtherAvatarUuid":null,"LastMessageContent":null,"LastMessageAt":"t","LastMessageIsFromMe":false,"LastMessageIsRead":false,"UnreadCount":0,"OtherUserIsOnline":false}],"NextCursor":null}""",
            ),
        )
        assertEquals(1, pascal.items.size)
        assertEquals("bob", pascal.items.single().normalizedUsername)
        assertEquals("@bob", pascal.items.single().displayName)
        assertNull(pascal.items.single().otherAvatarUuid)
        assertFalse(pascal.items.single().lastMessageEncryptedForMe)
        assertNull(pascal.nextCursor)

        assertTrue(parseMessagesConversationsPage(null).items.isEmpty())
        assertTrue(parseMessagesConversationsPage(Json.parseToJsonElement("[]")).items.isEmpty())
        assertTrue(parseMessagesConversationsPage(Json.parseToJsonElement("{}")).items.isEmpty())
        assertNull(parseMessagesConversation(Json.parseToJsonElement("\"text\"")))
    }

    @Test
    fun `loadConversations merges two newest-first wire pages dedupes and keeps newest first`() = runBlocking {
        val transport = FakeMessagesTransport { path ->
            when (path) {
                "/api/messaging/conversations?take=4" -> messagesJsonResponse(
                    """{"items":[{"conversationUuid":"c4"},{"conversationUuid":"c3"}],"nextCursor":"older-1"}""",
                )
                "/api/messaging/conversations?cursor=older-1&take=2" -> messagesJsonResponse(
                    """{"items":[{"conversationUuid":"c3"},{"conversationUuid":"c2"},{"conversationUuid":"c1"}]}""",
                )
                else -> error("unexpected path $path")
            }
        }

        val page = MessagesApi(transport).loadConversations(limit = 4)

        assertNotNull(page)
        assertEquals(listOf("c4", "c3", "c2", "c1"), page?.items?.map { it.conversationUuid })
        assertNull(page?.nextCursor)
        assertEquals(
            listOf(
                "/api/messaging/conversations?take=4",
                "/api/messaging/conversations?cursor=older-1&take=2",
            ),
            transport.paths,
        )
    }

    @Test
    fun `parse groups and created group payloads`() {
        val groups = parseMessagesGroups(
            Json.parseToJsonElement(
                """
                {
                  "items": [
                    {
                      "conversationUuid": "g1",
                      "title": "Flora Дизайн",
                      "createdAt": "2025-12-19T09:00:00Z",
                      "memberCount": 4,
                      "lastMessageAt": "2025-12-20T11:45:00Z",
                      "lastMessageIsFromMe": false,
                      "lastMessageSenderDisplayName": "Алексей",
                      "unreadCount": 2
                    },
                    {"conversationUuid": "g2", "title": ""},
                    {"title": "no uuid"}
                  ]
                }
                """.trimIndent(),
            ),
        )
        assertEquals(2, groups.size)
        assertEquals("Flora Дизайн", groups.first().title)
        assertEquals(4, groups.first().memberCount)
        assertEquals("2025-12-20T11:45:00Z", groups.first().lastMessageAt)
        assertEquals("Алексей", groups.first().lastMessageSenderDisplayName)
        assertEquals(2, groups.first().unreadCount)
        assertNull(groups.first().lastMessagePreview)
        assertEquals("Группа", groups.last().title)
        assertTrue(parseMessagesGroups(null).isEmpty())
        assertTrue(parseMessagesGroups(Json.parseToJsonElement("{}")).isEmpty())
        assertTrue(parseMessagesGroups(Json.parseToJsonElement("[]")).isEmpty())

        val created = parseCreatedMessagesGroup(
            Json.parseToJsonElement("""{"conversationUuid":"g3","title":"Команда"}"""),
        )
        assertEquals("g3", created?.conversationUuid)
        assertEquals("Команда", created?.title)
        assertEquals(
            "Группа",
            parseCreatedMessagesGroup(Json.parseToJsonElement("""{"ConversationUuid":"g4","Title":""}"""))?.title,
        )
        assertNull(parseCreatedMessagesGroup(Json.parseToJsonElement("""{"title":"x"}""")))
        assertNull(parseCreatedMessagesGroup(null))
    }

    @Test
    fun `parse overlay entities truncates labels dedupes members and rejects bad rows`() {
        val longLabel = "я".repeat(MESSAGES_FOLDER_LABEL_MAX + 10)
        val overlay = parseMessagesOverlay(
            Json.parseToJsonElement(
                """
                {
                  "entities": [
                    {
                      "id": "f1",
                      "kind": "folder",
                      "label": " Личные ",
                      "icon": "heart-outline",
                      "memberPeerUuids": ["u1", " u2 ", "u1", ""]
                    },
                    {
                      "id": "g1",
                      "kind": "Group",
                      "label": "$longLabel",
                      "memberPeerUuids": ["u3"]
                    },
                    {"id": "bad", "kind": "unknown", "label": "x", "memberPeerUuids": []},
                    {"id": "nomat", "kind": "folder", "label": "x"},
                    {"id": "nolabel", "kind": "folder", "memberPeerUuids": []}
                  ],
                  "archivedPeerUuids": ["a1", "a2"],
                  "mutedPeerUuids": ["m1"]
                }
                """.trimIndent(),
            ),
        )!!
        assertEquals(2, overlay.entities.size)
        val first = overlay.entities.first()
        assertEquals("f1", first.id)
        assertEquals("Личные", first.label)
        assertEquals("folder", first.kind)
        assertEquals("heart-outline", first.icon)
        assertEquals(listOf("u1", "u2"), first.memberPeerUuids)
        val second = overlay.entities.last()
        assertEquals("group", second.kind)
        assertEquals(MESSAGES_FOLDER_LABEL_MAX, second.label.length)
        assertEquals(setOf("a1", "a2"), overlay.archivedByPeer)
        assertEquals(setOf("m1"), overlay.mutedByPeer)
        assertTrue(overlay.archivedByConversation.isEmpty())

        val snake = parseMessagesOverlay(
            Json.parseToJsonElement(
                """{"entities":[],"archived_peer_uuids":["a"],"muted_peer_uuids":["m"]}""",
            ),
        )!!
        assertEquals(setOf("a"), snake.archivedByPeer)
        assertEquals(setOf("m"), snake.mutedByPeer)

        assertNull(parseMessagesOverlay(null))
        assertNull(parseMessagesOverlay(Json.parseToJsonElement("{}")))
        assertNull(parseMessagesOverlay(Json.parseToJsonElement("""{"entities":{}}""")))
        assertNull(parseMessagesApiEntity(Json.parseToJsonElement("""{"kind":"folder"}""")))
    }

    @Test
    fun `parse created folder wraps a valid entity`() {
        val created = parseCreatedMessagesFolder(
            Json.parseToJsonElement(
                """{"id":"f2","kind":"Folder","label":"Работа","icon":"briefcase-outline","memberPeerUuids":["u1"]}""",
            ),
        )
        assertEquals("f2", created?.id)
        assertEquals("Работа", created?.label)
        assertEquals("folder", created?.kind)
        assertEquals("briefcase-outline", created?.icon)
        assertEquals(listOf("u1"), created?.memberPeerUuids)
        assertNull(
            parseCreatedMessagesFolder(
                Json.parseToJsonElement("""{"id":"f3","kind":"other","label":"x","memberPeerUuids":[]}"""),
            ),
        )
        assertNull(parseCreatedMessagesFolder(null))
    }

    @Test
    fun `fixtures expose the baseline rows and all overlay states`() {
        val baseline = MessagesFixture.conversations(FloraShellFixture.Messages)
        assertEquals(5, baseline.size)
        assertEquals(
            listOf("Константин", "test123", "Mentos", "Дашуля", "Дина Озерских"),
            baseline.map { it.displayName },
        )
        assertEquals(
            listOf(
                "😢",
                "Фото",
                "Вручную могу обновить",
                "👋",
                "я хотел сгонять посмотреть но проснулся в час только(",
            ),
            baseline.map { it.lastMessageContent },
        )
        assertTrue(baseline.all { it.unreadCount == 0 })
        assertTrue(baseline.all { it.otherAvatarUuid == null })

        val fixtures = listOf(
            FloraShellFixture.Messages,
            FloraShellFixture.MessagesSearch,
            FloraShellFixture.MessagesSelection,
            FloraShellFixture.MessagesMoreMenu,
            FloraShellFixture.MessagesCreateMenu,
            FloraShellFixture.MessagesCreateFolder,
            FloraShellFixture.MessagesCreateGroup,
            FloraShellFixture.MessagesFscpUnlock,
            FloraShellFixture.MessagesFscpBanner,
            FloraShellFixture.MessagesFolders,
            FloraShellFixture.MessagesEmpty,
            FloraShellFixture.MessagesLoading,
            FloraShellFixture.MessagesError,
        )
        for (fixture in fixtures) {
            assertTrue("$fixture must be a messages fixture", MessagesFixture.isFixtureMode(fixture))
        }
        assertFalse(MessagesFixture.isFixtureMode(FloraShellFixture.None))
        assertFalse(MessagesFixture.isFixtureMode(FloraShellFixture.Settings))
        assertFalse(MessagesFixture.isFixtureMode(FloraShellFixture.Feed))

        assertEquals("кон", MessagesFixture.initialSearch(FloraShellFixture.MessagesSearch))
        assertEquals("", MessagesFixture.initialSearch(FloraShellFixture.Messages))
        assertTrue(MessagesFixture.initialSearchActive(FloraShellFixture.MessagesSearch))
        assertFalse(MessagesFixture.initialSearchActive(FloraShellFixture.Messages))
        assertEquals(
            setOf(MessagesFixture.KonstantinConversationUuid),
            MessagesFixture.initialSelection(FloraShellFixture.MessagesSelection),
        )
        assertEquals(
            setOf(MessagesFixture.KonstantinConversationUuid),
            MessagesFixture.initialSelection(FloraShellFixture.MessagesMoreMenu),
        )
        assertNull(MessagesFixture.initialSelection(FloraShellFixture.Messages))
        assertTrue(MessagesFixture.initialSelectionMenuOpen(FloraShellFixture.MessagesMoreMenu))
        assertFalse(MessagesFixture.initialSelectionMenuOpen(FloraShellFixture.MessagesSelection))
        assertTrue(MessagesFixture.initialCreateMenuOpen(FloraShellFixture.MessagesCreateMenu))
        assertFalse(MessagesFixture.initialCreateMenuOpen(FloraShellFixture.Messages))
        assertTrue(MessagesFixture.initialCreateFolderOpen(FloraShellFixture.MessagesCreateFolder))
        assertFalse(MessagesFixture.initialCreateFolderOpen(FloraShellFixture.Messages))
        assertTrue(MessagesFixture.initialCreateGroupOpen(FloraShellFixture.MessagesCreateGroup))
        assertFalse(MessagesFixture.initialCreateGroupOpen(FloraShellFixture.Messages))
        assertTrue(MessagesFixture.initialUnlockOpen(FloraShellFixture.MessagesFscpUnlock))
        assertFalse(MessagesFixture.initialUnlockOpen(FloraShellFixture.Messages))
        assertTrue(MessagesFixture.initialLoading(FloraShellFixture.MessagesLoading))
        assertFalse(MessagesFixture.initialLoading(FloraShellFixture.Messages))
        assertTrue(MessagesFixture.initialError(FloraShellFixture.MessagesError))
        assertFalse(MessagesFixture.initialError(FloraShellFixture.Messages))

        for (fixture in listOf(
            FloraShellFixture.MessagesEmpty,
            FloraShellFixture.MessagesLoading,
            FloraShellFixture.MessagesError,
        )) {
            assertTrue(MessagesFixture.conversations(fixture).isEmpty())
        }
        val foldersFixture = MessagesFixture.conversations(FloraShellFixture.MessagesFolders)
        assertEquals(
            3,
            foldersFixture.first { it.otherUserUuid == MessagesFixture.KonstantinUserUuid }.unreadCount,
        )
        val groups = MessagesFixture.groups(FloraShellFixture.MessagesFolders)
        assertEquals(1, groups.size)
        assertEquals("Flora Дизайн", groups.single().title)
        assertEquals(4, groups.single().memberCount)
        assertEquals(2, groups.single().unreadCount)
        assertTrue(MessagesFixture.groups(FloraShellFixture.Messages).isEmpty())

        val emptyOverlay = MessagesFixture.overlay(FloraShellFixture.Messages)
        assertTrue(emptyOverlay.entities.isEmpty())
        assertTrue(emptyOverlay.archivedByPeer.isEmpty())
        assertTrue(emptyOverlay.mutedByPeer.isEmpty())

        val overlay = MessagesFixture.overlay(FloraShellFixture.MessagesFolders)
        assertEquals(
            listOf(MessagesFixture.PersonalFolderId, MessagesFixture.GroupsFolderId),
            overlay.entities.map { it.id },
        )
        assertEquals(setOf(MessagesFixture.MentosUserUuid), overlay.archivedByPeer)
        assertEquals(setOf(MessagesFixture.KonstantinUserUuid), overlay.mutedByPeer)
        val visible = visibleChatFolders(
            countArchivedForFolderIcon(overlay.archivedByPeer, overlay.archivedByConversation),
            overlay.entities,
            "Архив",
        )
        assertEquals(
            listOf(
                MessagesFixture.PersonalFolderId,
                MessagesFixture.GroupsFolderId,
                MESSAGES_ARCHIVE_FOLDER_ID,
            ),
            visible.map { it.id },
        )

        val createdFolder = MessagesFixture.createdFolder("Работа", "briefcase-outline", listOf("u1"))
        assertEquals(MessagesFixture.CreatedFolderId, createdFolder.id)
        assertEquals("Работа", createdFolder.label)
        assertEquals("briefcase-outline", createdFolder.icon)
        assertEquals(listOf("u1"), createdFolder.memberPeerUuids)
        val createdGroup = MessagesFixture.createdGroup("Команда", 3)
        assertEquals(MessagesFixture.CreatedGroupConversationUuid, createdGroup.conversationUuid)
        assertEquals("Команда", createdGroup.title)
        assertEquals(3, createdGroup.memberCount)

        val menuGroups = MessagesFixture.groups(FloraShellFixture.MessagesMoreMenu)
        assertTrue(menuGroups.isEmpty())

        val bannerConversations = MessagesFixture.conversations(FloraShellFixture.MessagesFscpBanner)
        val bannerKonstantin = bannerConversations.first {
            it.conversationUuid == MessagesFixture.KonstantinConversationUuid
        }
        assertNull(bannerKonstantin.lastMessageContent)
        assertNull(bannerKonstantin.lastMessageWire)
        assertTrue(bannerKonstantin.lastMessageEncryptedForMe)
        val bannerDashulya = bannerConversations.first {
            it.conversationUuid == MessagesFixture.DashulyaConversationUuid
        }
        assertEquals(MessagesFixture.FscpFixtureV2Wire, bannerDashulya.lastMessageWire)
        assertNull(bannerDashulya.lastMessageContent)
        val bannerPreviews = MessagesFixture.previewStates(FloraShellFixture.MessagesFscpBanner)
        assertEquals(
            FscpPreviewUiState.Decrypting,
            bannerPreviews[MessagesFixture.KonstantinConversationUuid],
        )
        assertEquals(
            FscpPreviewUiState.Unavailable,
            bannerPreviews[MessagesFixture.DashulyaConversationUuid],
        )
        assertTrue(MessagesFixture.previewStates(FloraShellFixture.Messages).isEmpty())
    }

    @Test
    fun `messages strings are part of the generated catalog`() {
        val keys = listOf(
            "mobile.chat.folder.chats_label",
            "mobile.chat.folder.default_label",
            "mobile.chat.folder.icon_label",
            "mobile.chat.folder.name_label",
            "mobile.chat.folder.name_placeholder",
            "mobile.chat.folder.title",
            "mobile.chat.folder.users_empty",
            "mobile.chat.group.create",
            "mobile.chat.safety.peer_fallback",
            "mobile.chat.group.create_error",
            "mobile.chat.group.default_title",
            "mobile.chat.group.max_peers",
            "mobile.chat.group.member_unknown",
            "mobile.chat.group.members_label",
            "mobile.chat.group.no_keys_selected",
            "mobile.chat.group.select_member",
            "mobile.chat.group.title",
            "mobile.chat.group.title_multiline",
            "mobile.chat.group.title_placeholder",
            "mobile.chat.group.title_too_long",
            "mobile.chat.group.users_empty",
            "mobile.chat.menu.add_to_folder",
            "mobile.chat.menu.archive",
            "mobile.chat.menu.close",
            "mobile.chat.menu.delete_chat",
            "mobile.chat.menu.exit_group",
            "mobile.chat.menu.folder_target",
            "mobile.chat.menu.mute",
            "mobile.chat.menu.mute_forever",
            "mobile.chat.menu.mute_temporary",
            "mobile.chat.menu.pin",
            "mobile.chat.menu.settings",
            "mobile.chat.menu.unarchive",
            "mobile.chat.menu.unmute",
            "mobile.chat.message.own_other_device",
            "mobile.chat.row.open",
            "mobile.chat.send.peer_no_keys",
            "mobile.chat.unlock.backup_not_found",
            "mobile.chat.unlock.backup_unreadable",
            "mobile.chat.unlock.body",
            "mobile.chat.unlock.failed",
            "mobile.chat.unlock.later",
            "mobile.chat.unlock.no_user",
            "mobile.chat.unlock.network_error",
            "mobile.chat.unlock.password",
            "mobile.chat.unlock.submit",
            "mobile.chat.unlock.title",
            "mobile.chat.unlock.wrong_password",
            "mobile.chat.user_search_empty",
            "mobile.chat.user_search_placeholder",
            "mobile.common.close",
            "mobile.common.close_menu",
            "mobile.common.create",
            "mobile.common.delete",
            "mobile.common.empty_search",
            "mobile.common.menu",
            "mobile.common.ok",
            "mobile.common.search",
            "mobile.common.search_clear",
            "mobile.common.search_saved",
            "mobile.common.search_scope_exact",
            "mobile.common.search_scope_general",
            "mobile.common.try_again",
            "mobile.common.you",
            "mobile.messages.archive_label",
            "mobile.messages.create_action",
            "mobile.messages.create_folder_error",
            "mobile.messages.create_menu.folder",
            "mobile.messages.create_menu.group",
            "mobile.messages.decrypt_failed",
            "mobile.messages.decrypting",
            "mobile.messages.delete_chat_title",
            "mobile.messages.delete_chats_body",
            "mobile.messages.delete_many_title",
            "mobile.messages.empty",
            "mobile.messages.empty_archive",
            "mobile.messages.empty_folder",
            "mobile.messages.execute_error_title",
            "mobile.messages.exit_group_action",
            "mobile.messages.exit_group_body",
            "mobile.messages.exit_group_title",
            "mobile.messages.exit_groups_title",
            "mobile.messages.folder.create_failed_body",
            "mobile.messages.folder.members_required",
            "mobile.messages.folder_delete_body",
            "mobile.messages.folder_delete_title",
            "mobile.messages.folders_limit_body",
            "mobile.messages.folders_limit_create_body",
            "mobile.messages.folders_limit_title",
            "mobile.messages.load_error",
            "mobile.messages.no_folders",
            "mobile.messages.no_folders_body",
            "mobile.messages.no_messages",
            "mobile.messages.open_group",
            "mobile.messages.search_placeholder",
            "mobile.messages.selection.cancel",
            "mobile.messages.selection.enter",
            "mobile.messages.selection.enter_group",
            "mobile.messages.selection.more",
            "mobile.messages.selection.toggle",
            "mobile.messages.skip.folder_body",
            "mobile.messages.skip.folder_title_dms",
            "mobile.messages.skip.mute_body",
            "mobile.messages.skip.mute_title_dms",
            "mobile.messages.skip.title_none",
            "mobile.messages.skip.unmute_body",
            "mobile.messages.skip.unmute_title_dms",
            "mobile.messages.sort.accessibility",
            "mobile.messages.tab.latest",
            "mobile.messages.tab.unread",
            "mobile.messages.title",
            "mobile.shell.loading_chats",
        )
        for (key in keys) {
            assertTrue("$key missing from generated keys", key in FloraI18nKeys.ALL_KEYS)
        }
        assertEquals(1184, FloraI18nKeys.ALL_KEYS.size)
    }

    @Test
    fun `missing group candidate peer list is safe`() {
        val items = MessagesFixture.baselineConversations()
        val candidates = messagesPersonCandidates(items, "dina")
        assertEquals(1, candidates.size)
        assertEquals("Дина Озерских", candidates.single().displayName)
        assertTrue(messagesPersonCandidates(items, "@").isEmpty())
    }

    @Test
    fun `progressive previews apply the first result before the second finishes`() = runBlocking {
        val secondGate = CompletableDeferred<Unit>()
        val applied = mutableListOf<Map<String, FscpPreviewUiState>>()
        val targets = messagesPreviewTargets(
            listOf(
                conversation("first", "peer-a").copy(lastMessageWire = "fscp2:first-wire"),
                conversation("second", "peer-b").copy(lastMessageWire = "fscp2:second-wire"),
                conversation("plain", "peer-c", content = "hello"),
            ),
        )
        assertEquals(listOf("first", "second"), targets.map { it.conversationUuid })
        val initial = mapOf("shown" to FscpPreviewUiState.Ready("prev"))
        val job = launch(start = CoroutineStart.UNDISPATCHED) {
            resolveMessagesPreviews(
                targets = targets,
                initial = initial,
                onPreview = { applied += it },
                loadPreview = { wire ->
                    if (wire == "fscp2:first-wire") {
                        FscpPreviewUiState.Ready("first")
                    } else {
                        secondGate.await()
                        FscpPreviewUiState.Ready("second")
                    }
                },
            )
        }
        assertEquals(1, applied.size)
        assertEquals(FscpPreviewUiState.Ready("first"), applied.single()["first"])
        assertEquals(FscpPreviewUiState.Ready("prev"), applied.single()["shown"])
        assertNull(applied.single()["second"])
        secondGate.complete(Unit)
        job.join()
        assertEquals(2, applied.size)
        assertEquals(FscpPreviewUiState.Ready("first"), applied.last()["first"])
        assertEquals(FscpPreviewUiState.Ready("second"), applied.last()["second"])
        assertEquals(FscpPreviewUiState.Ready("prev"), applied.last()["shown"])
    }

    @Test
    fun `resolveMessagesPreviews skips terminal targets and retries only missing and retryable`() = runBlocking {
        val loaded = mutableListOf<String>()
        val applied = mutableListOf<Map<String, FscpPreviewUiState>>()
        val targets = listOf(
            MessagesPreviewTarget("ready", "fscp2:ready-wire"),
            MessagesPreviewTarget("media", "fscp2:media-wire"),
            MessagesPreviewTarget("voice", "fscp2:voice-wire"),
            MessagesPreviewTarget("passthrough", "plain"),
            MessagesPreviewTarget("unavailable", "fscp2:unavailable-wire"),
            MessagesPreviewTarget("other-device", "fscp2:other-device-wire"),
            MessagesPreviewTarget("decrypting", "fscp2:decrypting-wire"),
            MessagesPreviewTarget("failed", "fscp2:failed-wire"),
            MessagesPreviewTarget("missing", "fscp2:missing-wire"),
        )
        val initial = mapOf(
            "ready" to FscpPreviewUiState.Ready("shown"),
            "media" to FscpPreviewUiState.Media,
            "voice" to FscpPreviewUiState.Voice,
            "passthrough" to FscpPreviewUiState.Passthrough,
            "unavailable" to FscpPreviewUiState.Unavailable,
            "other-device" to FscpPreviewUiState.OwnOtherDevice,
            "decrypting" to FscpPreviewUiState.Decrypting,
            "failed" to FscpPreviewUiState.Failed,
        )

        val result = resolveMessagesPreviews(
            targets = targets,
            initial = initial,
            onPreview = { applied += it },
            loadPreview = { wire ->
                loaded += wire
                FscpPreviewUiState.Ready("loaded:$wire")
            },
        )

        assertEquals(
            listOf("fscp2:decrypting-wire", "fscp2:failed-wire", "fscp2:missing-wire"),
            loaded,
        )
        assertEquals(3, applied.size)
        assertEquals(
            FscpPreviewUiState.Ready("loaded:fscp2:decrypting-wire"),
            applied[0]["decrypting"],
        )
        assertNull(applied[0]["missing"])
        assertEquals(FscpPreviewUiState.Ready("loaded:fscp2:failed-wire"), applied[1]["failed"])
        assertEquals(FscpPreviewUiState.Ready("loaded:fscp2:missing-wire"), applied[2]["missing"])
        assertEquals(FscpPreviewUiState.Ready("shown"), result["ready"])
        assertEquals(FscpPreviewUiState.Ready("loaded:fscp2:decrypting-wire"), result["decrypting"])
        assertEquals(FscpPreviewUiState.Ready("loaded:fscp2:failed-wire"), result["failed"])
        assertEquals(FscpPreviewUiState.Ready("loaded:fscp2:missing-wire"), result["missing"])
    }

    @Test
    fun `messagesPreviewsWithCache fills missing and retryable entries from cache`() {
        val targets = listOf(
            MessagesPreviewTarget("shown", "fscp2:shown-wire"),
            MessagesPreviewTarget("missing", "fscp2:missing-wire"),
            MessagesPreviewTarget("retry", "fscp2:retry-wire"),
            MessagesPreviewTarget("uncached", "fscp2:uncached-wire"),
            MessagesPreviewTarget("non-terminal-cache", "fscp2:failed-cache-wire"),
        )
        val current = mapOf(
            "shown" to FscpPreviewUiState.Ready("current"),
            "retry" to FscpPreviewUiState.Failed,
        )
        val cached = mapOf(
            "fscp2:shown-wire" to FscpPreviewUiState.Ready("cached-stale"),
            "fscp2:missing-wire" to FscpPreviewUiState.Media,
            "fscp2:retry-wire" to FscpPreviewUiState.Ready("retried"),
            "fscp2:failed-cache-wire" to FscpPreviewUiState.Failed,
        )

        val result = messagesPreviewsWithCache(
            targets = targets,
            current = current,
            cachedPreview = { wire -> cached[wire] },
        )

        assertEquals(listOf("shown", "retry", "missing"), result.keys.toList())
        assertEquals(FscpPreviewUiState.Ready("current"), result["shown"])
        assertEquals(FscpPreviewUiState.Media, result["missing"])
        assertEquals(FscpPreviewUiState.Ready("retried"), result["retry"])
        assertNull(result["uncached"])
        assertNull(result["non-terminal-cache"])

        val unchanged = messagesPreviewsWithCache(
            targets = targets,
            current = result,
            cachedPreview = { wire -> cached[wire] },
        )
        assertSame(result, unchanged)
    }

    @Test
    fun `messagesPreviewsMatchingWires keeps matching previews and drops stale wires`() {
        val targets = listOf(
            MessagesPreviewTarget("same", "fscp2:same-wire"),
            MessagesPreviewTarget("changed", "fscp2:new-wire"),
            MessagesPreviewTarget("untracked", "fscp2:untracked-wire"),
            MessagesPreviewTarget("missing", "fscp2:missing-wire"),
        )
        val previews = mapOf(
            "same" to FscpPreviewUiState.Ready("same"),
            "changed" to FscpPreviewUiState.Ready("old"),
            "untracked" to FscpPreviewUiState.Ready("legacy"),
            "other" to FscpPreviewUiState.Ready("kept"),
        )
        val resolved = mapOf(
            "same" to "fscp2:same-wire",
            "changed" to "fscp2:old-wire",
            "other" to "fscp2:other-wire",
        )

        val matching = messagesPreviewsMatchingWires(targets, previews, resolved)

        assertEquals(
            mapOf(
                "same" to FscpPreviewUiState.Ready("same"),
                "other" to FscpPreviewUiState.Ready("kept"),
            ),
            matching,
        )

        val aligned = mapOf("same" to FscpPreviewUiState.Ready("same"))
        val unchanged = messagesPreviewsMatchingWires(
            listOf(MessagesPreviewTarget("same", "fscp2:same-wire")),
            aligned,
            mapOf("same" to "fscp2:same-wire"),
        )
        assertSame(aligned, unchanged)
    }

    @Test
    fun `messagesPreviewWires binds target wires for terminal and retryable previews`() {
        val targets = listOf(
            MessagesPreviewTarget("ready", "fscp2:ready-wire"),
            MessagesPreviewTarget("failed", "fscp2:failed-wire"),
            MessagesPreviewTarget("decrypting", "fscp2:decrypting-wire"),
            MessagesPreviewTarget("duplicate", "fscp2:duplicate-wire"),
            MessagesPreviewTarget("missing", "fscp2:missing-wire"),
        )
        val previews = mapOf(
            "ready" to FscpPreviewUiState.Ready("shown"),
            "failed" to FscpPreviewUiState.Failed,
            "decrypting" to FscpPreviewUiState.Decrypting,
            "duplicate" to FscpPreviewUiState.Media,
            "other" to FscpPreviewUiState.Ready("not-a-target"),
        )

        val wires = messagesPreviewWires(targets, previews)

        assertEquals(
            mapOf(
                "ready" to "fscp2:ready-wire",
                "failed" to "fscp2:failed-wire",
                "decrypting" to "fscp2:decrypting-wire",
                "duplicate" to "fscp2:duplicate-wire",
            ),
            wires,
        )
        assertTrue(messagesPreviewWires(emptyList(), previews).isEmpty())
        assertTrue(messagesPreviewWires(targets, emptyMap()).isEmpty())
    }

    @Test
    fun `wire change drops the stale preview and resolves the new wire`() = runBlocking {
        val targets = listOf(MessagesPreviewTarget("conv", "fscp2:new-wire"))
        val previews = mapOf("conv" to FscpPreviewUiState.Ready("old"))
        val resolved = mapOf("conv" to "fscp2:old-wire")

        val matching = messagesPreviewsMatchingWires(targets, previews, resolved)
        assertTrue(matching.isEmpty())

        val loaded = mutableListOf<String>()
        val applied = mutableListOf<Map<String, FscpPreviewUiState>>()
        val result = resolveMessagesPreviews(
            targets = targets,
            initial = matching,
            onPreview = { applied += it },
            loadPreview = { wire ->
                loaded += wire
                FscpPreviewUiState.Ready("new")
            },
        )

        assertEquals(listOf("fscp2:new-wire"), loaded)
        assertEquals(1, applied.size)
        assertEquals(FscpPreviewUiState.Ready("new"), applied.single()["conv"])
        assertEquals(FscpPreviewUiState.Ready("new"), result["conv"])
        assertEquals(
            mapOf("conv" to "fscp2:new-wire"),
            messagesPreviewWires(targets, result),
        )
    }

    private fun messagesJsonResponse(body: String): ApiResult = ApiResult.Response(
        status = 200,
        headers = BridgeApiResponseHeadersDto(
            cacheControl = null,
            contentType = "application/json",
            etag = null,
            requestId = null,
            retryAfter = null,
        ),
        rawBody = body,
        body = Json.parseToJsonElement(body),
    )

    private class FakeMessagesTransport(
        private val respond: (String) -> ApiResult,
    ) : MessagesTransport {
        val paths = mutableListOf<String>()

        override suspend fun get(pathAndQuery: String): ApiResult {
            paths += pathAndQuery
            return respond(pathAndQuery)
        }

        override suspend fun post(pathAndQuery: String, body: JsonElement): ApiResult =
            error("loaders only issue GET")

        override suspend fun delete(pathAndQuery: String): ApiResult =
            error("loaders only issue GET")
    }

    private fun messagesCopyForTest() = MessagesCopy(
        decrypting = "Расшифровка…",
        noMessages = "Нет сообщений",
        decryptUnavailable = "Не удалось расшифровать",
        you = "Вы",
        unknownSender = "Участник",
    )
}
