package social.flora.mobile.feature.messages

import java.nio.ByteBuffer
import java.security.MessageDigest
import java.util.Locale
import java.util.UUID
import social.flora.navigation.FloraDeepLinks
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface

/** Peer hint of a profile-opened DM; keys of RN `threadParamsFromPeer` (`lib/open_dm.ts`). */
internal const val THREAD_PARAM_OTHER_USER_UUID: String = "otherUserUuid"
internal const val THREAD_PARAM_OTHER_USERNAME: String = "otherUsername"
internal const val THREAD_PARAM_OTHER_DISPLAY_NAME: String = "otherDisplayName"
internal const val THREAD_PARAM_OTHER_AVATAR_UUID: String = "otherAvatarUuid"

/** RFC 4122 DNS namespace, `uuid::uuid!("6ba7b810-9dad-11d1-80b4-00c04fd430c8")`. */
private val FLORA_DNS_NAMESPACE: UUID = UUID.fromString("6ba7b810-9dad-11d1-80b4-00c04fd430c8")

private val CANONICAL_UUID_PATTERN: Regex =
    Regex("^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")

/** Canonical lower-case UUID; `null` for blank, non-UUID or nil input. */
internal fun canonicalFloraUuid(raw: String?): String? {
    val value = raw?.trim()?.lowercase(Locale.ROOT).orEmpty()
    if (!CANONICAL_UUID_PATTERN.matches(value)) return null
    val parsed = UUID.fromString(value)
    if (parsed.mostSignificantBits == 0L && parsed.leastSignificantBits == 0L) return null
    return parsed.toString()
}

/** `UuidV5(DNS, "{low}|{high}|fscp-dm-v1")`, parity of `fscp_core::dm_conversation_uuid`. */
internal fun dmConversationUuid(userA: String?, userB: String?): String? {
    val first = canonicalFloraUuid(userA) ?: return null
    val second = canonicalFloraUuid(userB) ?: return null
    return dmConversationUuidFromCanonical(first, second)
}

private fun dmConversationUuidFromCanonical(first: String, second: String): String {
    val (low, high) = if (first <= second) first to second else second to first
    return floraUuidV5(FLORA_DNS_NAMESPACE, "$low|$high|fscp-dm-v1").toString()
}

/** RFC 4122 §4.3 UUIDv5, parity of the `uuid` crate `Uuid::new_v5`. */
private fun floraUuidV5(namespace: UUID, name: String): UUID {
    val digest = MessageDigest.getInstance("SHA-1")
    digest.update(
        ByteBuffer.allocate(16)
            .putLong(namespace.mostSignificantBits)
            .putLong(namespace.leastSignificantBits)
            .array(),
    )
    digest.update(name.toByteArray(Charsets.UTF_8))
    val bytes = digest.digest()
    bytes[6] = ((bytes[6].toInt() and 0x0F) or 0x50).toByte()
    bytes[8] = ((bytes[8].toInt() and 0x3F) or 0x80).toByte()
    val buffer = ByteBuffer.wrap(bytes)
    return UUID(buffer.long, buffer.long)
}

/** DM route with [peer]; `null` when it must not open (bad id, self-DM, blocked peer). */
internal fun messagesThreadRoute(viewerUserUuid: String?, peer: ThreadPeer): FloraRoute? {
    val viewer = canonicalFloraUuid(viewerUserUuid) ?: return null
    val peerUuid = canonicalFloraUuid(peer.userUuid) ?: return null
    if (peerUuid == viewer || peer.accountBlocked) return null
    val params = LinkedHashMap<String, String>(4)
    params[FloraDeepLinks.PARAM_CONVERSATION_UUID] = dmConversationUuidFromCanonical(viewer, peerUuid)
    params[THREAD_PARAM_OTHER_USER_UUID] = peerUuid
    routeLabel(peer.username)?.let { params[THREAD_PARAM_OTHER_USERNAME] = it }
    routeLabel(peer.displayName)?.let { params[THREAD_PARAM_OTHER_DISPLAY_NAME] = it }
    canonicalFloraUuid(peer.avatarUuid)?.let { params[THREAD_PARAM_OTHER_AVATAR_UUID] = it }
    return FloraRoute(FloraSurface.MESSAGES_THREAD, params)
}

/** Peer carried by an internal route; `null` for a bare deep-link/push route. */
internal fun threadPeerFromRoute(route: FloraRoute): ThreadPeer? {
    if (route.surface != FloraSurface.MESSAGES_THREAD) return null
    val conversationUuid =
        canonicalFloraUuid(route.param(FloraDeepLinks.PARAM_CONVERSATION_UUID)) ?: return null
    val peerUuid = canonicalFloraUuid(route.param(THREAD_PARAM_OTHER_USER_UUID)) ?: return null
    return ThreadPeer(
        conversationUuid = conversationUuid,
        userUuid = peerUuid,
        username = routeLabel(route.param(THREAD_PARAM_OTHER_USERNAME)).orEmpty(),
        displayName = routeLabel(route.param(THREAD_PARAM_OTHER_DISPLAY_NAME)).orEmpty(),
        avatarUuid = canonicalFloraUuid(route.param(THREAD_PARAM_OTHER_AVATAR_UUID)),
    )
}

/** Server row of the same peer enriches presence; blank fields keep the route values. */
internal fun threadPeerMergeSeeded(seeded: ThreadPeer, server: ThreadPeer?): ThreadPeer {
    if (server == null) return seeded
    if (seeded.userUuid.isBlank()) return server
    if (!seeded.userUuid.equals(server.userUuid, ignoreCase = true)) return seeded
    return seeded.copy(
        username = server.username.ifBlank { seeded.username },
        displayName = server.displayName.ifBlank { seeded.displayName },
        avatarUuid = server.avatarUuid ?: seeded.avatarUuid,
        isOnline = server.isOnline,
        lastSeenAt = server.lastSeenAt,
        accountBlocked = server.accountBlocked,
    )
}

private fun routeLabel(raw: String?): String? = raw?.trim()?.takeIf { it.isNotEmpty() }
