package social.flora.mobile.feature.messages

import kotlin.math.max

const val MESSAGES_ALL_FOLDER: String = "all"
const val MESSAGES_ARCHIVE_FOLDER_ID: String = "archived"
const val MESSAGES_MAX_FOLDER_ICONS: Int = 4
const val MESSAGES_FOLDER_LABEL_MAX: Int = 80
const val MESSAGES_PREVIEW_MAX_LEN: Int = 80
const val MESSAGES_GROUP_MAX_PEER_SELECTION: Int = 127
const val MESSAGES_GROUP_TITLE_MAX: Int = 40

/** RN `CHAT_LIST_FOLDER_ICON_NAMES` — wire/API icon names shared with the sheet picker. */
val MESSAGES_FOLDER_ICON_NAMES: List<String> = listOf(
    "folder-outline",
    "briefcase-outline",
    "heart-outline",
    "star-outline",
    "flash-outline",
    "home-outline",
    "game-controller-outline",
    "musical-notes-outline",
    "airplane-outline",
    "cafe-outline",
    "book-outline",
    "construct-outline",
)

/** RN `formatConversationPreview` (`conversation_list_row.tsx`). */
fun formatConversationPreview(
    isFromMe: Boolean,
    plain: String,
    copy: MessagesCopy,
): String {
    val body = plain.trim()
    if (body == copy.decrypting) return body
    if (body.isEmpty() || body == "…") return copy.noMessages
    val truncated = if (body.length > MESSAGES_PREVIEW_MAX_LEN) {
        body.take(MESSAGES_PREVIEW_MAX_LEN) + "…"
    } else {
        body
    }
    val normalized = if (truncated == "🔒") copy.decryptUnavailable else truncated
    return if (isFromMe) "${copy.you}: $normalized" else normalized
}

/** RN `formatGroupListPreview` (`group_list_preview.ts`). */
fun formatGroupListPreview(
    preview: String,
    isFromMe: Boolean,
    senderDisplayName: String?,
    copy: MessagesCopy,
): String {
    val body = preview.trim()
    if (body == copy.decrypting) return body
    if (body.isEmpty() || body == "…") return copy.noMessages
    val truncated = if (body.length > MESSAGES_PREVIEW_MAX_LEN) {
        body.take(MESSAGES_PREVIEW_MAX_LEN) + "…"
    } else {
        body
    }
    val normalized = if (truncated == "🔒") copy.decryptUnavailable else truncated
    if (isFromMe) return "${copy.you}: $normalized"
    val name = senderDisplayName?.trim().orEmpty().ifEmpty { copy.unknownSender }
    return "$name: $normalized"
}

/** RN `conversationLastMessageState`: only outgoing last messages carry a receipt. */
fun conversationLastMessageState(
    isFromMe: Boolean,
    isRead: Boolean,
    isSending: Boolean = false,
): MessagesReceiptState? {
    if (!isFromMe) return null
    if (isSending) return MessagesReceiptState.SENDING
    return if (isRead) MessagesReceiptState.READ else MessagesReceiptState.SENT
}

/** RN `toConversationRows`: previews map / `lastMessageContent` / decrypt fallback. */
fun messagesConversationRowPreview(
    conversation: MessagesConversation,
    copy: MessagesCopy,
): String {
    val plain = conversation.lastMessageContent
        ?: if (conversation.lastMessageEncryptedForMe) copy.decrypting else copy.noMessages
    return formatConversationPreview(conversation.lastMessageIsFromMe, plain, copy)
}

/** RN `GroupConversationListRow` preview chain. */
fun messagesGroupRowPreview(
    group: MessagesGroup,
    preview: String,
    copy: MessagesCopy,
): String {
    val source = preview.trim().ifEmpty { group.lastMessagePreview?.trim().orEmpty() }
    return formatGroupListPreview(
        preview = source,
        isFromMe = group.lastMessageIsFromMe,
        senderDisplayName = group.lastMessageSenderDisplayName,
        copy = copy,
    )
}

/** RN `filterConversationsByFolder`. */
fun filterConversationsByFolder(
    items: List<MessagesConversation>,
    folder: String,
    archivedByPeer: Set<String>,
    membershipByFolderId: Map<String, List<String>> = emptyMap(),
): List<MessagesConversation> {
    if (folder == MESSAGES_ARCHIVE_FOLDER_ID) {
        return items.filter { it.otherUserUuid in archivedByPeer }
    }
    if (folder == MESSAGES_ALL_FOLDER) {
        return items.filter { it.otherUserUuid !in archivedByPeer }
    }
    val members = membershipByFolderId[folder] ?: return emptyList()
    val memberSet = members.toSet()
    return items.filter {
        it.otherUserUuid in memberSet && it.otherUserUuid !in archivedByPeer
    }
}

/** RN `filterGroupsByFolder`: custom folders never contain groups today. */
fun filterGroupsByFolder(
    groups: List<MessagesGroup>,
    folder: String,
    archivedByConversation: Set<String>,
): List<MessagesGroup> = when (folder) {
    MESSAGES_ARCHIVE_FOLDER_ID -> groups.filter { it.conversationUuid in archivedByConversation }
    MESSAGES_ALL_FOLDER -> groups.filter { it.conversationUuid !in archivedByConversation }
    else -> emptyList()
}

/** RN `toFolderListRows` with `filterFolderList(sortBy)` applied. */
fun buildMessagesListRows(
    conversations: List<MessagesConversation>,
    groups: List<MessagesGroup>,
    folder: String,
    sortBy: MessagesSort,
    archivedByPeer: Set<String>,
    archivedByConversation: Set<String>,
    membershipByFolderId: Map<String, List<String>>,
): List<MessagesListRow> {
    var dms = filterConversationsByFolder(conversations, folder, archivedByPeer, membershipByFolderId)
    if (sortBy == MessagesSort.UNREAD) dms = dms.filter { it.unreadCount > 0 }
    val dmRows = dms.map { MessagesListRow.Dm(it) }
    if (folder != MESSAGES_ALL_FOLDER && folder != MESSAGES_ARCHIVE_FOLDER_ID) return dmRows
    var groupRows = filterGroupsByFolder(groups, folder, archivedByConversation)
        .filter { sortBy != MessagesSort.UNREAD || it.unreadCount > 0 }
        .map { MessagesListRow.GroupChat(it, "") }
    val merged = dmRows + groupRows
    return merged.sortedWith(compareByDescending { it.sortAt })
}

/** RN `searchListData`: query filter over the folder/sort list. */
fun searchMessagesListRows(
    rows: List<MessagesListRow>,
    query: String,
    copy: MessagesCopy,
): List<MessagesListRow> {
    val queryText = query.trim().lowercase()
    if (queryText.isEmpty()) return emptyList()
    return rows.filter { row ->
        when (row) {
            is MessagesListRow.GroupChat -> {
                val group = row.group
                val preview = formatGroupListPreview(
                    preview = row.preview.ifEmpty { group.lastMessagePreview.orEmpty() },
                    isFromMe = group.lastMessageIsFromMe,
                    senderDisplayName = group.lastMessageSenderDisplayName,
                    copy = copy,
                ).lowercase()
                group.title.lowercase().contains(queryText) || preview.contains(queryText)
            }

            is MessagesListRow.Dm -> {
                val item = row.conversation
                val preview = (item.lastMessageContent ?: "…").lowercase()
                item.otherDisplayName.lowercase().contains(queryText) ||
                    item.otherUsername.lowercase().contains(queryText) ||
                    preview.contains(queryText)
            }
        }
    }
}

/** RN `emptyListMessage`: returns the message key for the current empty state. */
fun emptyListMessageKey(
    hasSearch: Boolean,
    totalCount: Int,
    folder: String,
): String = when {
    hasSearch -> "mobile.common.empty_search"
    folder == MESSAGES_ARCHIVE_FOLDER_ID -> "mobile.messages.empty_archive"
    folder != MESSAGES_ALL_FOLDER -> "mobile.messages.empty_folder"
    totalCount == 0 -> "mobile.messages.empty"
    else -> "mobile.common.empty_search"
}

/** RN `enterConversationSelect`: a fresh single-item selection. */
fun enterConversationSelection(conversationUuid: String): Set<String> = setOf(conversationUuid)

/** RN `toggleConversationSelect`: empty selection leaves selection mode. */
fun toggleConversationSelection(
    current: Set<String>?,
    conversationUuid: String,
): Set<String>? {
    if (current == null) return setOf(conversationUuid)
    val next = current.toMutableSet()
    if (!next.add(conversationUuid)) next.remove(conversationUuid)
    return if (next.isEmpty()) null else next
}

/** RN `selectionMenuKind`: group-only selection opens the group menu. */
fun messagesSelectionKind(
    selectedDmCount: Int,
    selectedGroupCount: Int,
): MessagesSelectionKind =
    if (selectedDmCount == 0 && selectedGroupCount > 0) {
        MessagesSelectionKind.GROUP
    } else {
        MessagesSelectionKind.DM
    }

/** RN `bulkDelete` alert copy. */
fun bulkDeleteCopy(dmCount: Int, groupCount: Int): MessagesBulkCopy {
    val total = dmCount + groupCount
    if (groupCount > 0 && dmCount == 0) {
        return MessagesBulkCopy(
            titleKey = if (groupCount == 1) {
                "mobile.messages.exit_group_title"
            } else {
                "mobile.messages.exit_groups_title"
            },
            titleCount = if (groupCount == 1) null else groupCount,
            bodyKey = "mobile.messages.exit_group_body",
            actionKey = "mobile.messages.exit_group_action",
        )
    }
    return MessagesBulkCopy(
        titleKey = if (total == 1) {
            "mobile.messages.delete_chat_title"
        } else {
            "mobile.messages.delete_many_title"
        },
        titleCount = if (total == 1) null else total,
        bodyKey = "mobile.messages.delete_chats_body",
        actionKey = "mobile.common.delete",
    )
}

/** RN `notifyGroupsSkipped` alert copy for the three bulk actions. */
fun groupSkippedAlert(
    action: MessagesGroupSkipAction,
    hasDms: Boolean,
): MessagesAlertCopy {
    val titleKey = if (hasDms) {
        when (action) {
            MessagesGroupSkipAction.MUTE -> "mobile.messages.skip.mute_title_dms"
            MessagesGroupSkipAction.UNMUTE -> "mobile.messages.skip.unmute_title_dms"
            MessagesGroupSkipAction.FOLDER -> "mobile.messages.skip.folder_title_dms"
        }
    } else {
        "mobile.messages.skip.title_none"
    }
    val bodyKey = when (action) {
        MessagesGroupSkipAction.MUTE -> "mobile.messages.skip.mute_body"
        MessagesGroupSkipAction.UNMUTE -> "mobile.messages.skip.unmute_body"
        MessagesGroupSkipAction.FOLDER -> "mobile.messages.skip.folder_body"
    }
    return MessagesAlertCopy(titleKey = titleKey, bodyKey = bodyKey)
}

/** RN `countArchivedForFolderIcon` with the exact DM uuid set when available. */
fun countArchivedForFolderIcon(
    archivedByPeer: Set<String>,
    archivedByConversation: Set<String>,
    dmConversationUuidsOfArchivedPeers: Set<String>? = null,
): Int {
    val peerCount = archivedByPeer.size
    if (dmConversationUuidsOfArchivedPeers != null) {
        val dmLower = dmConversationUuidsOfArchivedPeers.map { it.lowercase() }.toSet()
        val groupOnly = archivedByConversation.count { id ->
            id !in dmConversationUuidsOfArchivedPeers && id.lowercase() !in dmLower
        }
        return peerCount + groupOnly
    }
    return peerCount + max(0, archivedByConversation.size - peerCount)
}

/** RN `listVisibleChatFolders` + `orderChatListFolders`: custom folders then Archive. */
fun visibleChatFolders(
    archivedCount: Int,
    customFolders: List<MessagesFolder>,
    archiveLabel: String,
    maxIcons: Int = MESSAGES_MAX_FOLDER_ICONS,
): List<MessagesFolder> {
    val customCap = maxCustomChatListFolders(archivedCount, maxIcons)
    val seen = HashSet<String>()
    val ordered = ArrayList<MessagesFolder>()
    for (folder in customFolders.take(customCap)) {
        if (folder.id == MESSAGES_ARCHIVE_FOLDER_ID) continue
        if (!seen.add(folder.id)) continue
        ordered.add(folder)
    }
    if (archivedCount > 0) {
        ordered.add(MessagesFolder(id = MESSAGES_ARCHIVE_FOLDER_ID, label = archiveLabel))
    }
    return ordered
}

/** RN `chatListFolderPageIds`: the "all" page always leads the pager, then visible folder icons. */
fun chatListFolderPageIds(visibleFolders: List<MessagesFolder>): List<String> =
    listOf(MESSAGES_ALL_FOLDER) + visibleFolders.map { it.id }

/** RN `chatListFolderPageIndex`: a vanished folder falls back to the leftmost "all" page. */
fun chatListFolderPageIndex(pages: List<String>, folder: String): Int =
    pages.indexOf(folder).let { if (it < 0) 0 else it }

/** RN `maxCustomChatListFolders`. */
fun maxCustomChatListFolders(
    archivedCount: Int,
    maxIcons: Int = MESSAGES_MAX_FOLDER_ICONS,
): Int = max(0, maxIcons - if (archivedCount > 0) 1 else 0)

/** RN `canCreateChatListFolder`. */
fun canCreateChatListFolder(
    archivedCount: Int,
    customFolderCount: Int,
    maxIcons: Int = MESSAGES_MAX_FOLDER_ICONS,
): Boolean = customFolderCount < maxCustomChatListFolders(archivedCount, maxIcons)

/** RN `canArchiveChatListPeer`. */
fun canArchiveChatListPeer(
    archivedCount: Int,
    customFolderCount: Int,
    maxIcons: Int = MESSAGES_MAX_FOLDER_ICONS,
): Boolean = archivedCount > 0 || customFolderCount < maxIcons

/** RN `normalizeChatListFolder`: a vanished folder falls back to "all". */
fun normalizeChatListFolder(
    folder: String,
    archivedCount: Int,
    knownCustomIds: Set<String>? = null,
): String {
    if (folder == MESSAGES_ARCHIVE_FOLDER_ID && archivedCount <= 0) return MESSAGES_ALL_FOLDER
    if (
        folder != MESSAGES_ALL_FOLDER &&
        folder != MESSAGES_ARCHIVE_FOLDER_ID &&
        knownCustomIds != null &&
        folder !in knownCustomIds
    ) {
        return MESSAGES_ALL_FOLDER
    }
    return folder
}

/** RN `resolveFolderIcon` in `messages_chat_folders.tsx`. */
fun messagesFolderIcon(folder: MessagesFolder): String = when {
    folder.id == MESSAGES_ARCHIVE_FOLDER_ID -> "archive-outline"
    folder.kind == "group" -> "people-outline"
    !folder.icon.isNullOrEmpty() && folder.icon in MESSAGES_FOLDER_ICON_NAMES -> folder.icon
    else -> "folder-outline"
}

/** Candidate filter shared by both create sheets (`otherDisplayName`/`otherUsername`). */
fun messagesPersonCandidates(
    conversations: List<MessagesConversation>,
    query: String,
): List<MessagesConversation> {
    val q = query.trim().lowercase()
    val withPeer = conversations.filter { it.otherUserUuid.isNotBlank() }
    if (q.isEmpty()) return withPeer
    return withPeer.filter {
        it.otherDisplayName.lowercase().contains(q) ||
            it.otherUsername.lowercase().contains(q)
    }
}

/** RN `CreateChatFolderSheet.submit` name normalization. */
fun normalizeFolderLabel(raw: String, defaultLabel: String): String =
    raw.trim().ifEmpty { defaultLabel }

/** RN `CreateChatFolderSheet.submit` validation (at least one member). */
fun createFolderErrorKey(memberCount: Int): String? =
    if (memberCount == 0) "mobile.messages.folder.members_required" else null

/** Result of RN `normalizeGroupTitleInput`. */
sealed interface MessagesGroupTitleResult {
    data class Valid(val title: String) : MessagesGroupTitleResult
    data class Invalid(val errorKey: String) : MessagesGroupTitleResult
}

fun normalizeGroupTitleInput(
    raw: String,
    defaultTitle: String,
): MessagesGroupTitleResult {
    val trimmed = raw.trim()
    if (trimmed.isEmpty()) return MessagesGroupTitleResult.Valid(defaultTitle)
    if (trimmed.contains('\n') || trimmed.contains('\r')) {
        return MessagesGroupTitleResult.Invalid("mobile.chat.group.title_multiline")
    }
    if (trimmed.codePointCount(0, trimmed.length) > MESSAGES_GROUP_TITLE_MAX) {
        return MessagesGroupTitleResult.Invalid("mobile.chat.group.title_too_long")
    }
    return MessagesGroupTitleResult.Valid(trimmed)
}

/** Result of toggling a group candidate under the peer selection cap. */
data class MessagesGroupPick(
    val selected: Set<String>,
    val errorKey: String? = null,
    val maxPeers: Int = MESSAGES_GROUP_MAX_PEER_SELECTION,
)

fun toggleGroupPeer(
    selected: Set<String>,
    userUuid: String,
    maxPeers: Int = MESSAGES_GROUP_MAX_PEER_SELECTION,
): MessagesGroupPick {
    val next = selected.toMutableSet()
    if (next.remove(userUuid)) return MessagesGroupPick(next)
    if (next.size >= maxPeers) {
        return MessagesGroupPick(
            selected = selected,
            errorKey = "mobile.chat.group.max_peers",
            maxPeers = maxPeers,
        )
    }
    next.add(userUuid)
    return MessagesGroupPick(next)
}

/** RN `FscpUnlockSheet` local restore outcomes. */
enum class MessagesFscpOutcome { READY, WRONG_PASSWORD, BACKUP_NOT_FOUND, FAILED }

/** Deterministic fixture restore: `"wrong"` exercises the wrong-password branch. */
fun fscpOutcomeForFixture(password: String): MessagesFscpOutcome =
    if (password.trim() == "wrong") MessagesFscpOutcome.WRONG_PASSWORD else MessagesFscpOutcome.READY

/** RN `FscpUnlockSheet` error text key per restore outcome. */
fun fscpErrorKey(outcome: MessagesFscpOutcome, status: String = ""): String? = when (outcome) {
    MessagesFscpOutcome.READY -> null
    MessagesFscpOutcome.WRONG_PASSWORD -> "mobile.chat.unlock.wrong_password"
    MessagesFscpOutcome.BACKUP_NOT_FOUND -> "mobile.chat.unlock.backup_not_found"
    MessagesFscpOutcome.FAILED -> "mobile.chat.unlock.failed"
}

/** RN `MessagesChatFolders.requestDelete` alert title/body keys. */
fun folderDeleteBodyArg(folder: MessagesFolder): String = folder.label

/** Selection ID sets split into visible DMs/groups (RN `selectedDms`/`selectedGroups`). */
fun selectedDmConversations(
    selected: Set<String>?,
    conversations: List<MessagesConversation>,
): List<MessagesConversation> = if (selected == null) {
    emptyList()
} else {
    conversations.filter { it.conversationUuid in selected }
}

fun selectedGroupChats(
    selected: Set<String>?,
    groups: List<MessagesGroup>,
): List<MessagesGroup> = if (selected == null) {
    emptyList()
} else {
    groups.filter { it.conversationUuid in selected }
}

/** RN group selection archive state check. */
fun selectionAllArchived(
    selectedDms: List<MessagesConversation>,
    selectedGroups: List<MessagesGroup>,
    archivedByPeer: Set<String>,
    archivedByConversation: Set<String>,
): Boolean {
    if (selectedDms.isEmpty() && selectedGroups.isEmpty()) return false
    val dmsArchived = selectedDms.all { it.otherUserUuid in archivedByPeer }
    val groupsArchived = selectedGroups.all { it.conversationUuid in archivedByConversation }
    return dmsArchived && groupsArchived
}

/** RN `selectionAnyMuted`. */
fun selectionAnyMuted(
    selectedDms: List<MessagesConversation>,
    mutedByPeer: Set<String>,
): Boolean = selectedDms.any { it.otherUserUuid in mutedByPeer }

/** Selection bulk skip alert enum. */
enum class MessagesGroupSkipAction { MUTE, UNMUTE, FOLDER }

/** One conversation row whose encrypted wire still needs a decrypted preview. */
data class MessagesPreviewTarget(val conversationUuid: String, val wire: String)

/** Trimmed wire to decrypt for [conversation], or `null` when the row needs no preview. */
fun messagesPreviewWire(conversation: MessagesConversation): String? {
    val wire = conversation.lastMessageWire?.trim().orEmpty()
    return if (conversation.lastMessageContent.isNullOrBlank() && wire.isNotEmpty()) wire else null
}

/** Conversation rows that need a preview, in list order. */
fun messagesPreviewTargets(
    conversations: List<MessagesConversation>,
): List<MessagesPreviewTarget> = conversations.mapNotNull { item ->
    messagesPreviewWire(item)?.let { wire -> MessagesPreviewTarget(item.conversationUuid, wire) }
}

/** Merges one resolved preview without dropping previews that are already shown. */
fun applyMessagesPreview(
    current: Map<String, FscpPreviewUiState>,
    conversationUuid: String,
    preview: FscpPreviewUiState,
): Map<String, FscpPreviewUiState> = current + (conversationUuid to preview)

/**
 * Fills [current] with cached terminal previews for [targets] without calling the controller.
 *
 * A terminal entry already shown for a conversation wins; missing entries and retryable
 * (`Decrypting`/`Failed`) ones are replaced with a cached terminal value when one exists.
 * [current] must contain only previews whose wire matches the current target wire
 * ([messagesPreviewsMatchingWires]); this function matches entries by conversation only.
 */
fun messagesPreviewsWithCache(
    targets: List<MessagesPreviewTarget>,
    current: Map<String, FscpPreviewUiState>,
    cachedPreview: (wire: String) -> FscpPreviewUiState?,
): Map<String, FscpPreviewUiState> {
    var next = current
    for (target in targets) {
        val existing = next[target.conversationUuid]
        if (existing != null && fscpPreviewStateTerminal(existing)) continue
        val cached = cachedPreview(target.wire) ?: continue
        if (!fscpPreviewStateTerminal(cached)) continue
        next = applyMessagesPreview(next, target.conversationUuid, cached)
    }
    return next
}

/**
 * Drops previews in [previews] whose conversation wire no longer matches [targets].
 *
 * [resolvedWireByConversation] records the wire each shown preview was produced for; a preview
 * present for a target with a different (or unknown) recorded wire belongs to an older message
 * and must be re-resolved. Non-target entries are kept and the input map instance is returned
 * when every target-present entry matches.
 */
fun messagesPreviewsMatchingWires(
    targets: List<MessagesPreviewTarget>,
    previews: Map<String, FscpPreviewUiState>,
    resolvedWireByConversation: Map<String, String>,
): Map<String, FscpPreviewUiState> {
    val mismatched = mutableSetOf<String>()
    for (target in targets) {
        if (
            target.conversationUuid in previews &&
            resolvedWireByConversation[target.conversationUuid] != target.wire
        ) {
            mismatched += target.conversationUuid
        }
    }
    if (mismatched.isEmpty()) return previews
    return previews.filterKeys { uuid -> uuid !in mismatched }
}

/**
 * Maps every target present in [previews] to the wire that preview is bound to, including
 * retryable (`Decrypting`/`Failed`) placeholders; targets without a preview are omitted.
 */
fun messagesPreviewWires(
    targets: List<MessagesPreviewTarget>,
    previews: Map<String, FscpPreviewUiState>,
): Map<String, String> {
    if (targets.isEmpty() || previews.isEmpty()) return emptyMap()
    val wires = mutableMapOf<String, String>()
    for (target in targets) {
        if (target.conversationUuid in previews) {
            wires[target.conversationUuid] = target.wire
        }
    }
    return wires
}

/**
 * Resolves previews sequentially in list order (the shared FSCP controller keeps
 * its FFI call order) and publishes every result as soon as it is ready.
 *
 * Targets whose [initial] preview is already terminal are skipped; only missing,
 * `Decrypting` and `Failed` entries load from the controller. [initial] must contain only
 * previews whose wire matches the current target wire ([messagesPreviewsMatchingWires]).
 */
suspend fun resolveMessagesPreviews(
    targets: List<MessagesPreviewTarget>,
    initial: Map<String, FscpPreviewUiState>,
    onPreview: (Map<String, FscpPreviewUiState>) -> Unit,
    loadPreview: suspend (wire: String) -> FscpPreviewUiState,
): Map<String, FscpPreviewUiState> {
    var current = initial
    for (target in targets) {
        val existing = current[target.conversationUuid]
        if (existing != null && fscpPreviewStateTerminal(existing)) continue
        val preview = loadPreview(target.wire)
        current = applyMessagesPreview(current, target.conversationUuid, preview)
        onPreview(current)
    }
    return current
}
