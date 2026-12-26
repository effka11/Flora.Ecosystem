package social.flora.mobile.feature.messages

import java.net.URLEncoder
import java.util.Locale
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.put
import social.flora.ffi.FloraApiClient

/**
 * Messaging API over the `api.request` proxy. Paths mirror
 * `packages/flora_client_core/src/api/{messaging,groups}.ts`:
 * - `GET /api/messaging/conversations` (`apiGetConversations`),
 * - `GET /api/messaging/groups` (`apiListGroups`),
 * - `POST /api/messaging/groups` (`apiCreateGroup`),
 * - `POST /api/messaging/groups/{uuid}/leave` (`apiLeaveGroup`),
 * - `DELETE /api/messaging/conversations/{uuid}?otherUserUuid=…` (`apiDeleteConversation`),
 * - `GET /api/messaging/chat-list-overlay` (`apiGetChatListOverlay`),
 * - `POST /api/messaging/chat-folders` (`apiCreateChatFolder`),
 * - `DELETE /api/messaging/chat-folders/{id}` (`apiDeleteChatFolder`),
 * - `POST /api/messaging/chat-folders/{id}/members` (`apiAddChatFolderMember`),
 * - archive/mute conversation and archive group flags,
 * - `GET /api/messaging/conversations/{uuid}/messages` (`apiGetMessages`, newest-first wire → oldest-first page),
 * - `POST /api/messaging/conversations/{uuid}/messages` (`apiSendMessage`),
 * - `POST /api/messaging/conversations/{uuid}/read` (`apiMarkConversationRead`),
 * - `DELETE /api/messaging/conversations/{uuid}/messages/{messageUuid}` (`apiDeleteMessage`).
 *
 * FSCP v2 key restore/commands stay deferred to P4-3; the unlock sheet keeps
 * its local fixture state only.
 */
class MessagesApi(private val api: FloraApiClient) {
    suspend fun getConversations(cursor: String? = null): MessagesConversationsPage? {
        val result = api.get(messagesConversationsPath(cursor))
        if (!result.isSuccess) return null
        return parseMessagesConversationsPage(result.body)
    }

    suspend fun listGroups(): List<MessagesGroup>? {
        val result = api.get(messagesGroupsPath())
        if (!result.isSuccess) return null
        return parseMessagesGroups(result.body)
    }

    suspend fun createGroup(
        title: String?,
        memberUserUuids: List<String>,
    ): MessagesCreatedGroup? {
        val body = buildJsonObject {
            if (title != null) put("title", title) else put("title", JsonNull)
            put(
                "memberUserUuids",
                buildJsonArray { memberUserUuids.forEach { add(JsonPrimitive(it)) } },
            )
        }
        val result = api.post(messagesCreateGroupPath(), body)
        if (!result.isSuccess) return null
        return parseCreatedMessagesGroup(result.body)
    }

    suspend fun deleteConversation(
        conversationUuid: String,
        otherUserUuid: String? = null,
    ): Boolean = api.delete(messagesDeleteConversationPath(conversationUuid, otherUserUuid)).isSuccess

    /** RN `apiLeaveGroup` ignores 403/404 (already left / not a member). */
    suspend fun leaveGroup(conversationUuid: String): Boolean {
        val result = api.post(messagesLeaveGroupPath(conversationUuid), buildJsonObject {})
        return result.isSuccess || result.status == 403 || result.status == 404
    }

    suspend fun getOverlay(): MessagesOverlay? {
        val result = api.get(messagesChatListOverlayPath())
        if (!result.isSuccess) return null
        return parseMessagesOverlay(result.body)
    }

    suspend fun createChatFolder(
        label: String,
        icon: String,
        memberPeerUuids: List<String>,
    ): MessagesCreatedFolder? {
        val body = buildJsonObject {
            put("kind", "folder")
            put("label", label)
            put("icon", icon)
            put(
                "memberPeerUuids",
                buildJsonArray { memberPeerUuids.forEach { add(JsonPrimitive(it)) } },
            )
        }
        val result = api.post(messagesChatFoldersPath(), body)
        if (!result.isSuccess) return null
        return parseCreatedMessagesFolder(result.body)
    }

    suspend fun deleteChatFolder(folderId: String): Boolean =
        api.delete(messagesDeleteChatFolderPath(folderId)).isSuccess

    suspend fun addChatFolderMember(folderId: String, otherUserUuid: String): Boolean {
        val body = buildJsonObject { put("otherUserUuid", otherUserUuid.trim()) }
        return api.post(messagesChatFolderMemberPath(folderId), body).isSuccess
    }

    suspend fun archiveConversation(
        conversationUuid: String,
        otherUserUuid: String,
        archived: Boolean,
    ): Boolean = api.post(
        messagesArchiveConversationPath(conversationUuid, otherUserUuid, archived),
        buildJsonObject {},
    ).isSuccess

    suspend fun muteConversation(
        conversationUuid: String,
        otherUserUuid: String,
        muted: Boolean,
    ): Boolean = api.post(
        messagesMuteConversationPath(conversationUuid, otherUserUuid, muted),
        buildJsonObject {},
    ).isSuccess

    suspend fun archiveGroup(conversationUuid: String, archived: Boolean): Boolean =
        api.post(messagesArchiveGroupPath(conversationUuid, archived), buildJsonObject {}).isSuccess

    suspend fun getMessages(
        conversationUuid: String,
        cursor: String? = null,
        otherUserUuid: String? = null,
    ): ThreadMessagesPage? {
        val result = api.get(messagesThreadPath(conversationUuid, cursor, otherUserUuid))
        if (!result.isSuccess) return null
        return parseThreadMessagesPage(result.body)
    }

    /** Signed-in owner uuid from `/api/auth/me` for the FSCP commands; null on failure. */
    suspend fun viewerUserUuid(): String? {
        val result = api.get("/api/auth/me")
        if (!result.isSuccess) return null
        val obj = result.body as? JsonObject ?: return null
        return obj.readString("userUuid")?.trim()?.takeIf { it.isNotEmpty() }
            ?: obj.readString("user_uuid")?.trim()?.takeIf { it.isNotEmpty() }
    }

    suspend fun sendMessage(
        conversationUuid: String,
        encryptedForReceiver: String,
        encryptedForSender: String? = null,
        encryptedPushPreviews: List<ThreadPushPreview> = emptyList(),
    ): ThreadSentMessage? {
        val wireForSender = encryptedForSender ?: encryptedForReceiver
        val body = buildJsonObject {
            put("encryptedForReceiver", encryptedForReceiver)
            put("encryptedForSender", wireForSender)
            put(
                "encryptedPushPreviews",
                buildJsonArray {
                    encryptedPushPreviews.forEach { preview ->
                        add(
                            buildJsonObject {
                                put("installationUuid", preview.installationUuid)
                                put("previewKeyId", preview.previewKeyId)
                                put("envelope", preview.envelope)
                            },
                        )
                    }
                },
            )
        }
        val result = api.post(messagesThreadPath(conversationUuid), body)
        if (!result.isSuccess) return null
        return parseThreadSentMessage(result.body)
    }

    suspend fun markConversationRead(conversationUuid: String): Boolean =
        api.post(messagesConversationReadPath(conversationUuid), buildJsonObject {}).isSuccess

    suspend fun deleteMessage(conversationUuid: String, messageUuid: String): Boolean =
        api.delete(messagesDeleteMessagePath(conversationUuid, messageUuid)).isSuccess
}

internal fun encodeMessagesSegment(value: String): String =
    URLEncoder.encode(value.trim(), "UTF-8").replace("+", "%20")

internal fun messagesConversationsPath(cursor: String? = null): String =
    if (cursor.isNullOrEmpty()) {
        "/api/messaging/conversations"
    } else {
        "/api/messaging/conversations?cursor=${encodeMessagesSegment(cursor)}"
    }

internal fun messagesGroupsPath(): String = "/api/messaging/groups"

internal fun messagesCreateGroupPath(): String = "/api/messaging/groups"

internal fun messagesDeleteConversationPath(
    conversationUuid: String,
    otherUserUuid: String? = null,
): String {
    val base = "/api/messaging/conversations/${encodeMessagesSegment(conversationUuid)}"
    val peer = otherUserUuid?.trim().orEmpty()
    return if (peer.isEmpty()) base else "$base?otherUserUuid=${encodeMessagesSegment(peer)}"
}

internal fun messagesLeaveGroupPath(conversationUuid: String): String =
    "/api/messaging/groups/${encodeMessagesSegment(conversationUuid)}/leave"

internal fun messagesChatListOverlayPath(): String = "/api/messaging/chat-list-overlay"

internal fun messagesChatFoldersPath(): String = "/api/messaging/chat-folders"

internal fun messagesDeleteChatFolderPath(folderId: String): String =
    "/api/messaging/chat-folders/${encodeMessagesSegment(folderId)}"

internal fun messagesChatFolderMemberPath(folderId: String): String =
    "/api/messaging/chat-folders/${encodeMessagesSegment(folderId)}/members"

internal fun messagesArchiveConversationPath(
    conversationUuid: String,
    otherUserUuid: String,
    archived: Boolean,
): String {
    val action = if (archived) "archive" else "unarchive"
    return "/api/messaging/conversations/${encodeMessagesSegment(conversationUuid)}/$action" +
        "?otherUserUuid=${encodeMessagesSegment(otherUserUuid)}"
}

internal fun messagesMuteConversationPath(
    conversationUuid: String,
    otherUserUuid: String,
    muted: Boolean,
): String {
    val action = if (muted) "mute" else "unmute"
    return "/api/messaging/conversations/${encodeMessagesSegment(conversationUuid)}/$action" +
        "?otherUserUuid=${encodeMessagesSegment(otherUserUuid)}"
}

internal fun messagesArchiveGroupPath(conversationUuid: String, archived: Boolean): String {
    val action = if (archived) "archive" else "unarchive"
    return "/api/messaging/groups/${encodeMessagesSegment(conversationUuid)}/$action"
}

internal fun messagesThreadPath(
    conversationUuid: String,
    cursor: String? = null,
    otherUserUuid: String? = null,
): String {
    val base = "/api/messaging/conversations/${encodeMessagesSegment(conversationUuid)}/messages"
    val query = ArrayList<String>(2)
    if (!cursor.isNullOrEmpty()) query.add("cursor=${encodeMessagesSegment(cursor)}")
    val peer = otherUserUuid?.trim().orEmpty()
    if (peer.isNotEmpty()) query.add("otherUserUuid=${encodeMessagesSegment(peer)}")
    return if (query.isEmpty()) base else "$base?${query.joinToString("&")}"
}

internal fun messagesConversationReadPath(conversationUuid: String): String =
    "/api/messaging/conversations/${encodeMessagesSegment(conversationUuid)}/read"

internal fun messagesDeleteMessagePath(conversationUuid: String, messageUuid: String): String =
    "/api/messaging/conversations/${encodeMessagesSegment(conversationUuid)}" +
        "/messages/${encodeMessagesSegment(messageUuid)}"

private fun JsonObject.field(name: String): JsonElement? {
    val pascal = name.replaceFirstChar { it.uppercase(Locale.US) }
    return this[name] ?: this[pascal]
}

private fun JsonObject.readString(name: String): String? {
    val value = field(name) ?: return null
    if (value is JsonNull) return null
    return (value as? JsonPrimitive)?.takeIf { it.isString }?.content
}

private fun JsonObject.readInt(name: String): Int? {
    val value = field(name) ?: return null
    if (value is JsonNull) return null
    return (value as? JsonPrimitive)?.intOrNull
}

private fun JsonObject.readBool(name: String): Boolean? {
    val value = field(name) ?: return null
    if (value is JsonNull) return null
    return (value as? JsonPrimitive)?.booleanOrNull
}

private fun JsonObject.readStringList(vararg names: String): List<String> {
    for (name in names) {
        val array = this[name] as? JsonArray ?: continue
        return array.mapNotNull { element ->
            (element as? JsonPrimitive)?.takeIf { it.isString }?.content
        }
    }
    return emptyList()
}

internal fun parseMessagesConversationsPage(body: JsonElement?): MessagesConversationsPage {
    val obj = body as? JsonObject ?: return MessagesConversationsPage(emptyList(), null)
    val itemsRaw = obj["items"] ?: obj["Items"]
    val items = (itemsRaw as? JsonArray)
        ?.mapNotNull { parseMessagesConversation(it) }
        .orEmpty()
    return MessagesConversationsPage(
        items = items,
        nextCursor = obj.readString("nextCursor")?.takeIf { it.isNotEmpty() },
    )
}

internal fun parseMessagesConversation(raw: JsonElement): MessagesConversation? {
    val obj = raw as? JsonObject ?: return null
    val conversationUuid = obj.readString("conversationUuid") ?: return null
    if (conversationUuid.isBlank()) return null
    return MessagesConversation(
        conversationUuid = conversationUuid,
        otherUserUuid = obj.readString("otherUserUuid").orEmpty(),
        otherUsername = obj.readString("otherUsername").orEmpty(),
        otherDisplayName = obj.readString("otherDisplayName").orEmpty(),
        otherAvatarUuid = obj.readString("otherAvatarUuid")?.takeIf { it.isNotEmpty() },
        otherAccountBlocked = obj.readBool("otherAccountBlocked") ?: false,
        lastMessageEncryptedForMe =
            !obj.readString("lastMessageEncryptedForMe").isNullOrEmpty(),
        lastMessageWire = obj.readString("lastMessageEncryptedForMe")
            ?.takeIf { it.isNotBlank() },
        lastMessageContent = obj.readString("lastMessageContent")?.takeIf { it.isNotEmpty() },
        lastMessageAt = obj.readString("lastMessageAt").orEmpty(),
        lastMessageIsFromMe = obj.readBool("lastMessageIsFromMe") ?: false,
        lastMessageIsRead = obj.readBool("lastMessageIsRead") ?: false,
        unreadCount = obj.readInt("unreadCount") ?: 0,
        otherUserIsOnline = obj.readBool("otherUserIsOnline") ?: false,
        otherUserLastSeenAt = obj.readString("otherUserLastSeenAt")?.takeIf { it.isNotEmpty() },
    )
}

internal fun parseMessagesGroups(body: JsonElement?): List<MessagesGroup> {
    val obj = body as? JsonObject ?: return emptyList()
    val itemsRaw = obj["items"] ?: obj["Items"] ?: return emptyList()
    val items = itemsRaw as? JsonArray ?: return emptyList()
    return items.mapNotNull { parseMessagesGroupItem(it) }
}

internal fun parseMessagesGroupItem(raw: JsonElement): MessagesGroup? {
    val obj = raw as? JsonObject ?: return null
    val conversationUuid = obj.readString("conversationUuid") ?: return null
    if (conversationUuid.isBlank()) return null
    return MessagesGroup(
        conversationUuid = conversationUuid,
        title = obj.readString("title")?.takeIf { it.isNotEmpty() } ?: "Группа",
        createdAt = obj.readString("createdAt").orEmpty(),
        memberCount = obj.readInt("memberCount") ?: 0,
        lastMessagePreview = null,
        lastMessageAt = obj.readString("lastMessageAt")?.takeIf { it.isNotEmpty() },
        lastMessageIsFromMe = obj.readBool("lastMessageIsFromMe") ?: false,
        lastMessageSenderDisplayName =
            obj.readString("lastMessageSenderDisplayName")?.takeIf { it.isNotEmpty() },
        unreadCount = obj.readInt("unreadCount") ?: 0,
    )
}

internal fun parseCreatedMessagesGroup(body: JsonElement?): MessagesCreatedGroup? {
    val obj = body as? JsonObject ?: return null
    val conversationUuid = obj.readString("conversationUuid") ?: return null
    if (conversationUuid.isBlank()) return null
    val title = obj.readString("title")?.takeIf { it.isNotEmpty() } ?: "Группа"
    return MessagesCreatedGroup(conversationUuid = conversationUuid, title = title)
}

internal fun parseMessagesOverlay(body: JsonElement?): MessagesOverlay? {
    val obj = body as? JsonObject ?: return null
    val entitiesRaw = obj["entities"] ?: return null
    val entitiesArray = entitiesRaw as? JsonArray ?: return null
    val entities = entitiesArray.mapNotNull { parseMessagesApiEntity(it) }
    val archived = obj.readStringList("archivedPeerUuids", "archived_peer_uuids").toSet()
    val muted = obj.readStringList("mutedPeerUuids", "muted_peer_uuids").toSet()
    return MessagesOverlay(
        entities = entities,
        archivedByPeer = archived,
        mutedByPeer = muted,
        archivedByConversation = emptySet(),
    )
}

internal fun parseMessagesApiEntity(raw: JsonElement): MessagesFolder? {
    val obj = raw as? JsonObject ?: return null
    val id = obj.readString("id")?.takeIf { it.isNotBlank() } ?: return null
    val kindRaw = obj.readString("kind") ?: return null
    val kind = when (kindRaw) {
        "folder", "Folder" -> "folder"
        "group", "Group" -> "group"
        else -> return null
    }
    val label = obj.readString("label")?.trim()?.takeIf { it.isNotEmpty() } ?: return null
    val membersRaw = obj["memberPeerUuids"] ?: obj["member_peer_uuids"]
    val membersArray = membersRaw as? JsonArray ?: return null
    val members = membersArray.mapNotNull { element ->
        (element as? JsonPrimitive)?.takeIf { it.isString }?.content?.trim()?.takeIf { it.isNotEmpty() }
    }.distinct()
    return MessagesFolder(
        id = id,
        label = label.take(MESSAGES_FOLDER_LABEL_MAX),
        kind = kind,
        icon = obj.readString("icon")?.takeIf { it.isNotEmpty() },
        avatarUri = obj.readString("avatarUri") ?: obj.readString("avatar_uri"),
        memberPeerUuids = members,
    )
}

internal fun parseCreatedMessagesFolder(body: JsonElement?): MessagesCreatedFolder? {
    val entity = parseMessagesApiEntity(body ?: return null) ?: return null
    return MessagesCreatedFolder(
        id = entity.id,
        label = entity.label,
        kind = entity.kind,
        icon = entity.icon,
        memberPeerUuids = entity.memberPeerUuids,
    )
}

internal fun parseThreadMessageItem(raw: JsonElement): ThreadMessageDto? {
    val obj = raw as? JsonObject ?: return null
    val messageUuid = obj.readString("messageUuid") ?: return null
    if (messageUuid.isBlank()) return null
    val encryptedPayload = obj.readString("encryptedForMe")?.takeIf { it.isNotEmpty() }
        ?: obj.readString("encryptedPayload")?.takeIf { it.isNotEmpty() }
        ?: obj.readString("content").orEmpty()
    return ThreadMessageDto(
        messageUuid = messageUuid,
        conversationUuid = obj.readString("conversationUuid").orEmpty(),
        senderUserUuid = obj.readString("senderUserUuid").orEmpty(),
        encryptedPayload = encryptedPayload,
        createdAt = obj.readString("createdAt").orEmpty(),
        isFromMe = obj.readBool("isFromMe") ?: false,
        isRead = obj.readBool("isRead") ?: false,
    )
}

/** Server returns newest-first; the thread page is reversed to oldest-first (RN `apiGetMessages`). */
internal fun parseThreadMessagesPage(body: JsonElement?): ThreadMessagesPage {
    val obj = body as? JsonObject ?: return ThreadMessagesPage(emptyList(), null)
    val itemsRaw = obj["items"] ?: obj["Items"]
    val items = (itemsRaw as? JsonArray)
        ?.mapNotNull { parseThreadMessageItem(it) }
        .orEmpty()
    return ThreadMessagesPage(
        items = items.reversed(),
        nextCursor = obj.readString("nextCursor")?.takeIf { it.isNotEmpty() },
    )
}

internal fun parseThreadSentMessage(
    body: JsonElement?,
    nowIso: String = formatThreadIsoUtc(System.currentTimeMillis()),
): ThreadSentMessage? {
    val obj = body as? JsonObject ?: return null
    val messageUuid = obj.readString("messageUuid") ?: return null
    if (messageUuid.isBlank()) return null
    return ThreadSentMessage(
        messageUuid = messageUuid,
        createdAt = obj.readString("createdAt")?.takeIf { it.isNotEmpty() } ?: nowIso,
        encryptedForMe = obj.readString("encryptedForMe").orEmpty(),
    )
}
