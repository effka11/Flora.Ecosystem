package social.flora.mobile.feature.messages

import social.flora.mobile.shell.FloraShellFixture

/**
 * Deterministic preview data for the `messages` surface (list of chats).
 *
 * Baseline `messages` reproduces the RN `messages/default/dark/ru/100` capture:
 * five conversations of Константин, test123, Mentos, Дашуля and Дина Озерских
 * with their previews and read receipts. Photo avatars are D7 placeholders
 * (initials); fixtures never touch the network and mutations stay local.
 *
 * Overlay/state fixtures: `messages_search`, `messages_selection`,
 * `messages_more_menu`, `messages_create_menu`, `messages_create_folder`,
 * `messages_create_group`, `messages_fscp_unlock`, `messages_fscp_banner`,
 * `messages_folders`, `messages_empty`, `messages_loading`, `messages_error`.
 */
object MessagesFixture {
    const val KonstantinConversationUuid: String = "00000000-0000-4000-8000-000000000501"
    const val KonstantinUserUuid: String = "00000000-0000-4000-8000-000000000511"
    const val TestConversationUuid: String = "00000000-0000-4000-8000-000000000502"
    const val TestUserUuid: String = "00000000-0000-4000-8000-000000000512"
    const val MentosConversationUuid: String = "00000000-0000-4000-8000-000000000503"
    const val MentosUserUuid: String = "00000000-0000-4000-8000-000000000513"
    const val DashulyaConversationUuid: String = "00000000-0000-4000-8000-000000000504"
    const val DashulyaUserUuid: String = "00000000-0000-4000-8000-000000000514"
    const val DinaConversationUuid: String = "00000000-0000-4000-8000-000000000505"
    const val DinaUserUuid: String = "00000000-0000-4000-8000-000000000515"

    const val GroupConversationUuid: String = "00000000-0000-4000-8000-000000000521"
    const val GroupTitle: String = "Flora Дизайн"
    const val PersonalFolderId: String = "folder-personal"
    const val GroupsFolderId: String = "folder-groups"
    const val PersonalFolderLabel: String = "Личные"
    const val GroupsFolderLabel: String = "Группы"
    const val CreatedFolderId: String = "folder-created"
    const val CreatedGroupConversationUuid: String = "00000000-0000-4000-8000-000000000522"
    const val CreatedGroupTitle: String = "Команда"

    private val FIXTURES: Set<FloraShellFixture> = setOf(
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
        FloraShellFixture.MessagesThread,
        FloraShellFixture.MessagesThreadKeyboard,
    )

    fun isFixtureMode(fixture: FloraShellFixture): Boolean = fixture in FIXTURES

    fun initialSearch(fixture: FloraShellFixture): String =
        if (fixture == FloraShellFixture.MessagesSearch) "кон" else ""

    fun initialSearchActive(fixture: FloraShellFixture): Boolean =
        fixture == FloraShellFixture.MessagesSearch

    fun initialSelection(fixture: FloraShellFixture): Set<String>? = when (fixture) {
        FloraShellFixture.MessagesSelection,
        FloraShellFixture.MessagesMoreMenu,
        -> setOf(KonstantinConversationUuid)

        else -> null
    }

    fun initialSelectionMenuOpen(fixture: FloraShellFixture): Boolean =
        fixture == FloraShellFixture.MessagesMoreMenu

    fun initialCreateMenuOpen(fixture: FloraShellFixture): Boolean =
        fixture == FloraShellFixture.MessagesCreateMenu

    fun initialCreateFolderOpen(fixture: FloraShellFixture): Boolean =
        fixture == FloraShellFixture.MessagesCreateFolder

    fun initialCreateGroupOpen(fixture: FloraShellFixture): Boolean =
        fixture == FloraShellFixture.MessagesCreateGroup

    fun initialUnlockOpen(fixture: FloraShellFixture): Boolean =
        fixture == FloraShellFixture.MessagesFscpUnlock

    /** Deterministic preview states of the FSCP banner fixture (decrypting / unavailable). */
    fun previewStates(fixture: FloraShellFixture): Map<String, FscpPreviewUiState> =
        if (fixture == FloraShellFixture.MessagesFscpBanner) {
            mapOf(
                KonstantinConversationUuid to FscpPreviewUiState.Decrypting,
                DashulyaConversationUuid to FscpPreviewUiState.Unavailable,
            )
        } else {
            emptyMap()
        }

    /** Valid base64url envelope carrying the sender facts of the fixture preview wire. */
    val FscpFixtureV2Wire: String =
        "fscp2:eyJzZW5kZXJVc2VyVXVpZCI6IjAwMDAwMDAwLTAwMDAtNDAwMC04MDAwLTAwMDAwMDAwMDUxNCIsInNlbmRlckRldmljZVV1aWQiOiIwMDAwMDAwMC0wMDAwLTQwMDAtODAwMC0wMDAwMDAwMDA1OTIifQ"

    fun initialLoading(fixture: FloraShellFixture): Boolean =
        fixture == FloraShellFixture.MessagesLoading

    fun initialError(fixture: FloraShellFixture): Boolean =
        fixture == FloraShellFixture.MessagesError

    fun conversations(fixture: FloraShellFixture): List<MessagesConversation> = when (fixture) {
        FloraShellFixture.MessagesEmpty,
        FloraShellFixture.MessagesLoading,
        FloraShellFixture.MessagesError,
        -> emptyList()

        FloraShellFixture.MessagesFolders -> baselineConversations().map { item ->
            if (item.conversationUuid == KonstantinConversationUuid) {
                item.copy(unreadCount = 3)
            } else {
                item
            }
        }

        FloraShellFixture.MessagesFscpBanner -> baselineConversations().map { item ->
            when (item.conversationUuid) {
                KonstantinConversationUuid -> item.copy(
                    lastMessageEncryptedForMe = true,
                    lastMessageWire = null,
                    lastMessageContent = null,
                )
                DashulyaConversationUuid -> item.copy(
                    lastMessageEncryptedForMe = true,
                    lastMessageWire = FscpFixtureV2Wire,
                    lastMessageContent = null,
                )
                else -> item
            }
        }

        else -> baselineConversations()
    }

    fun groups(fixture: FloraShellFixture): List<MessagesGroup> = when (fixture) {
        FloraShellFixture.MessagesFolders -> listOf(
            MessagesGroup(
                conversationUuid = GroupConversationUuid,
                title = GroupTitle,
                createdAt = "2025-12-19T09:00:00Z",
                memberCount = 4,
                lastMessagePreview = "Привет!",
                lastMessageAt = "2025-12-20T11:45:00Z",
                lastMessageIsFromMe = false,
                lastMessageSenderDisplayName = "Алексей",
                unreadCount = 2,
            ),
        )

        else -> emptyList()
    }

    fun overlay(fixture: FloraShellFixture): MessagesOverlay = when (fixture) {
        FloraShellFixture.MessagesFolders -> MessagesOverlay(
            entities = listOf(
                MessagesFolder(
                    id = PersonalFolderId,
                    label = PersonalFolderLabel,
                    kind = "folder",
                    icon = "heart-outline",
                    memberPeerUuids = listOf(KonstantinUserUuid, DashulyaUserUuid),
                ),
                MessagesFolder(
                    id = GroupsFolderId,
                    label = GroupsFolderLabel,
                    kind = "group",
                    icon = "people-outline",
                    memberPeerUuids = listOf(TestUserUuid),
                ),
            ),
            archivedByPeer = setOf(MentosUserUuid),
            mutedByPeer = setOf(KonstantinUserUuid),
            archivedByConversation = emptySet(),
        )

        else -> MessagesOverlay()
    }

    /** Five baseline rows in newest-first order (timestamps fix the list order). */
    fun baselineConversations(): List<MessagesConversation> = listOf(
        MessagesConversation(
            conversationUuid = KonstantinConversationUuid,
            otherUserUuid = KonstantinUserUuid,
            otherUsername = "konstantin",
            otherDisplayName = "Константин",
            lastMessageContent = "😢",
            lastMessageAt = "2025-12-20T12:00:00Z",
            lastMessageIsFromMe = true,
            lastMessageIsRead = true,
        ),
        MessagesConversation(
            conversationUuid = TestConversationUuid,
            otherUserUuid = TestUserUuid,
            otherUsername = "test123",
            otherDisplayName = "test123",
            lastMessageContent = "Фото",
            lastMessageAt = "2025-12-20T11:30:00Z",
            lastMessageIsFromMe = true,
            lastMessageIsRead = false,
        ),
        MessagesConversation(
            conversationUuid = MentosConversationUuid,
            otherUserUuid = MentosUserUuid,
            otherUsername = "mentos",
            otherDisplayName = "Mentos",
            lastMessageContent = "Вручную могу обновить",
            lastMessageAt = "2025-12-20T11:00:00Z",
            lastMessageIsFromMe = false,
            lastMessageIsRead = false,
        ),
        MessagesConversation(
            conversationUuid = DashulyaConversationUuid,
            otherUserUuid = DashulyaUserUuid,
            otherUsername = "dashulya",
            otherDisplayName = "Дашуля",
            lastMessageContent = "👋",
            lastMessageAt = "2025-12-20T10:30:00Z",
            lastMessageIsFromMe = false,
            lastMessageIsRead = false,
        ),
        MessagesConversation(
            conversationUuid = DinaConversationUuid,
            otherUserUuid = DinaUserUuid,
            otherUsername = "dina_ozerskih",
            otherDisplayName = "Дина Озерских",
            lastMessageContent = "я хотел сгонять посмотреть но проснулся в час только(",
            lastMessageAt = "2025-12-20T10:00:00Z",
            lastMessageIsFromMe = true,
            lastMessageIsRead = true,
        ),
    )

    fun createdFolder(label: String, icon: String, memberPeerUuids: List<String>): MessagesFolder =
        MessagesFolder(
            id = CreatedFolderId,
            label = label,
            kind = "folder",
            icon = icon,
            memberPeerUuids = memberPeerUuids,
        )

    fun createdGroup(title: String, memberCount: Int): MessagesGroup = MessagesGroup(
        conversationUuid = CreatedGroupConversationUuid,
        title = title,
        createdAt = "2025-12-20T13:00:00Z",
        memberCount = memberCount,
        lastMessagePreview = null,
        lastMessageAt = null,
        lastMessageIsFromMe = false,
        lastMessageSenderDisplayName = null,
        unreadCount = 0,
    )
}
