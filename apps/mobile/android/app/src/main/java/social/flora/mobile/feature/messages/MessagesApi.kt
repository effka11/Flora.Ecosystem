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
import social.flora.ffi.ApiErrorKind
import social.flora.ffi.ApiResult
import social.flora.ffi.FloraApiClient

/** HTTP seam of [MessagesApi]; production wraps [FloraApiClient] and tests inject a fake. */
internal interface MessagesTransport {
    suspend fun get(pathAndQuery: String): ApiResult

    suspend fun post(pathAndQuery: String, body: JsonElement): ApiResult

    suspend fun delete(pathAndQuery: String): ApiResult
}

private class FloraMessagesTransport(private val api: FloraApiClient) : MessagesTransport {
    override suspend fun get(pathAndQuery: String): ApiResult = api.getOrDownload(pathAndQuery)

    override suspend fun post(pathAndQuery: String, body: JsonElement): ApiResult =
        api.postOrUpload(pathAndQuery, body)

    override suspend fun delete(pathAndQuery: String): ApiResult = api.delete(pathAndQuery)
}

/**
 * Messaging API over the `api.request` / `api.upload` / `api.download` proxy. Paths mirror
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
class MessagesApi internal constructor(private val api: MessagesTransport) {
    constructor(api: FloraApiClient) : this(FloraMessagesTransport(api))

    suspend fun getConversations(
        cursor: String? = null,
        take: Int? = null,
    ): MessagesConversationsPage? {
        val result = api.get(messagesConversationsPath(cursor, take))
        if (!result.isSuccess) return null
        return parseMessagesConversationsPage(result.body)
    }

    /**
     * Loads up to [limit] newest conversations through the FFI proxy. The response carries the
     * last-message wire of every row, so a full page can exceed `FFI_MAX_PAYLOAD`; such a page is
     * streamed through `api.download` into a sandbox file, and only when that is unavailable or
     * still oversized is the loader retrying with a smaller `take` and paging by cursor.
     */
    suspend fun loadConversations(
        limit: Int = MESSAGES_CONVERSATIONS_LIMIT,
    ): MessagesConversationsPage? {
        val loaded = loadMessagesNewestFirst(
            limit = limit,
            id = { it.conversationUuid },
            fetch = { cursor, take ->
                mapMessagesPageResult(api.get(messagesConversationsPath(cursor, take))) { body ->
                    val page = parseMessagesConversationsPage(body)
                    page.items to page.nextCursor
                }
            },
        ) ?: return null
        return MessagesConversationsPage(items = loaded.items, nextCursor = loaded.nextCursor)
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
        take: Int? = null,
    ): ThreadMessagesPage? {
        val result = api.get(messagesThreadPath(conversationUuid, cursor, otherUserUuid, take))
        if (!result.isSuccess) return null
        return parseThreadMessagesPage(result.body)
    }

    /**
     * Loads up to [limit] newest messages of one thread through the FFI proxy. A single page of
     * FSCP wires can exceed `FFI_MAX_PAYLOAD` (256 KiB): the transport streams it through
     * `api.download` into a sandbox file, and only when that is unavailable or still oversized is
     * the page retried with a halved `take` and older pages merged by cursor into the same
     * oldest-first page shape.
     */
    suspend fun loadMessages(
        conversationUuid: String,
        otherUserUuid: String? = null,
        limit: Int = MESSAGES_THREAD_LIMIT,
    ): ThreadMessagesPage? {
        val loaded = loadMessagesNewestFirst(
            limit = limit,
            id = { it.messageUuid },
            fetch = { cursor, take ->
                mapMessagesPageResult(
                    api.get(messagesThreadPath(conversationUuid, cursor, otherUserUuid, take)),
                ) { body ->
                    val page = parseThreadMessagesPage(body)
                    page.items.reversed() to page.nextCursor
                }
            },
        ) ?: return null
        return ThreadMessagesPage(items = loaded.items.reversed(), nextCursor = loaded.nextCursor)
    }

    /** Signed-in owner uuid from `/api/auth/me` for the FSCP commands; null on failure. */
    suspend fun viewerUserUuid(): String? {
        val result = api.get("/api/auth/me")
        if (!result.isSuccess) return null
        val obj = result.body as? JsonObject ?: return null
        return obj.readString("userUuid")?.trim()?.takeIf { it.isNotEmpty() }
            ?: obj.readString("user_uuid")?.trim()?.takeIf { it.isNotEmpty() }
    }

    /**
     * Sends one encrypted wire. A body above `FFI_MAX_PAYLOAD` (two copies of a large wire plus
     * previews) goes through `api.upload`, whose `api.response` carries no body; the
     * server-assigned `messageUuid`/`createdAt` are then read back from the newest thread page
     * by exact wire match.
     */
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
        parseThreadSentMessage(result.body)?.let { return it }
        if (result.rawBody != null) return null
        return resolveSentMessage(conversationUuid, wireForSender)
    }

    /**
     * An upload response drops the echoed `encryptedForMe` wire (it would exceed the bridge
     * payload), so the stored message is looked up on the newest page: for the sender the server
     * returns `encryptedForSender` as `encryptedForMe`, which equals [wire]. `null` leaves the
     * caller to retry the exact same wire (an idempotent replay on the v2 send path).
     */
    private suspend fun resolveSentMessage(
        conversationUuid: String,
        wire: String,
    ): ThreadSentMessage? {
        val result = api.get(messagesThreadPath(conversationUuid, take = SENT_MESSAGE_LOOKUP_LIMIT))
        if (!result.isSuccess) return null
        val sent = parseThreadMessagesPage(result.body).items
            .lastOrNull { it.encryptedPayload == wire } ?: return null
        return ThreadSentMessage(
            messageUuid = sent.messageUuid,
            createdAt = sent.createdAt.takeIf { it.isNotEmpty() }
                ?: formatThreadIsoUtc(System.currentTimeMillis()),
            encryptedForMe = sent.encryptedPayload,
        )
    }

    suspend fun markConversationRead(conversationUuid: String): Boolean =
        api.post(messagesConversationReadPath(conversationUuid), buildJsonObject {}).isSuccess

    suspend fun deleteMessage(conversationUuid: String, messageUuid: String): Boolean =
        api.delete(messagesDeleteMessagePath(conversationUuid, messageUuid)).isSuccess
}

internal fun encodeMessagesSegment(value: String): String =
    URLEncoder.encode(value.trim(), "UTF-8").replace("+", "%20")

internal fun messagesConversationsPath(
    cursor: String? = null,
    take: Int? = null,
): String {
    val query = ArrayList<String>(2)
    if (!cursor.isNullOrEmpty()) query.add("cursor=${encodeMessagesSegment(cursor)}")
    if (take != null && take > 0) query.add("take=$take")
    return if (query.isEmpty()) {
        "/api/messaging/conversations"
    } else {
        "/api/messaging/conversations?${query.joinToString("&")}"
    }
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
    take: Int? = null,
): String {
    val base = "/api/messaging/conversations/${encodeMessagesSegment(conversationUuid)}/messages"
    val query = ArrayList<String>(3)
    if (!cursor.isNullOrEmpty()) query.add("cursor=${encodeMessagesSegment(cursor)}")
    if (take != null && take > 0) query.add("take=$take")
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

internal const val MESSAGES_THREAD_LIMIT: Int = 20
internal const val MESSAGES_CONVERSATIONS_LIMIT: Int = 20
private const val SENT_MESSAGE_LOOKUP_LIMIT: Int = 5

/** One page fetch of a messaging list through the FFI proxy. */
internal sealed interface MessagesPageFetch<out T> {
    /** Page items in server order (newest first) and the cursor of the next older page. */
    data class Page<T>(val items: List<T>, val nextCursor: String?) : MessagesPageFetch<T>

    /**
     * The page is still oversized after the `api.download` fallback (the streamed body exceeded
     * the download bound or the sandbox was unavailable); a smaller `take` may fit.
     */
    data object Oversized : MessagesPageFetch<Nothing>

    /** Transport, HTTP or parse failure that a smaller page cannot fix. */
    data object Failed : MessagesPageFetch<Nothing>
}

internal data class MessagesAdaptivePage<T>(val items: List<T>, val nextCursor: String?)

internal fun <T> mapMessagesPageResult(
    result: ApiResult,
    parse: (JsonElement?) -> Pair<List<T>, String?>,
): MessagesPageFetch<T> = when {
    result.isSuccess -> {
        val (items, nextCursor) = parse(result.body)
        MessagesPageFetch.Page(items, nextCursor)
    }
    result.error?.kind == ApiErrorKind.OVERSIZED -> MessagesPageFetch.Oversized
    else -> MessagesPageFetch.Failed
}

/**
 * Loads up to [limit] newest items, newest first, across cursor pages.
 *
 * The FFI bridge rejects an `api.response` larger than `FFI_MAX_PAYLOAD`; the transport first
 * streams such a page through `api.download`, so `Oversized` here means the stored body also
 * exceeded the download bound (or the sandbox was unavailable). Then the page halves its `take`
 * and retries at the same cursor; a fitting page advances to the next cursor
 * until [limit] items are collected or the server has no older rows. Repeated or empty cursors
 * stop the walk so a misbehaving response can never spin the caller.
 */
internal suspend fun <T> loadMessagesNewestFirst(
    limit: Int,
    id: (T) -> String,
    fetch: suspend (cursor: String?, take: Int) -> MessagesPageFetch<T>,
): MessagesAdaptivePage<T>? {
    if (limit <= 0) return MessagesAdaptivePage(emptyList(), null)
    val collected = ArrayList<T>(limit)
    val seen = HashSet<String>(limit * 2)
    var cursor: String? = null
    var nextCursor: String? = null
    var take = limit
    var attempts = 0
    val maxAttempts = limit * 2 + 8
    while (collected.size < limit && attempts < maxAttempts) {
        attempts += 1
        val want = minOf(take, limit - collected.size)
        when (val outcome = fetch(cursor, want)) {
            is MessagesPageFetch.Page -> {
                val next = outcome.nextCursor?.takeIf { it.isNotBlank() }
                for (item in outcome.items) {
                    if (seen.add(id(item)) && collected.size < limit) collected += item
                }
                if (outcome.items.isEmpty() || next == cursor) {
                    nextCursor = null
                    break
                }
                nextCursor = next
                if (next == null || collected.size >= limit) break
                cursor = next
            }
            MessagesPageFetch.Oversized -> {
                if (want <= 1) return null
                take = maxOf(1, want / 2)
            }
            MessagesPageFetch.Failed -> return null
        }
    }
    return MessagesAdaptivePage(collected, nextCursor)
}
