package social.flora.mobile.feature.messages

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.feature.profile.ProfileFixture
import social.flora.navigation.FloraDeepLinks
import social.flora.navigation.FloraNavController
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface

class MessagesThreadRouteTest {

    private val viewer = ProfileFixture.OwnUserUuid
    private val peerUuid = ProfileFixture.OtherUserUuid
    private val avatarUuid = "00000000-0000-4000-8000-000000000777"

    private fun peer(
        userUuid: String = peerUuid,
        username: String = ProfileFixture.OtherUsername,
        displayName: String = ProfileFixture.OtherName,
        avatarUuid: String? = null,
        accountBlocked: Boolean = false,
    ): ThreadPeer = ThreadPeer(
        conversationUuid = "",
        userUuid = userUuid,
        username = username,
        displayName = displayName,
        avatarUuid = avatarUuid,
        accountBlocked = accountBlocked,
    )

    private fun seeded(avatar: String? = null): ThreadPeer = threadPeerFromRoute(
        messagesThreadRoute(viewer, peer(avatarUuid = avatar)) ?: error("route"),
    ) ?: error("seeded peer")

    @Test
    fun `dm conversation uuid matches the fscp core golden vector`() {
        // fscp_core::dm_conversation_uuid golden (products/fscp/crates/fscp_core/src/lib.rs:603-614).
        assertEquals(
            "17caed55-ccf4-5fd2-8dc6-286a38ddea14",
            dmConversationUuid("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa", "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"),
        )
        assertEquals(
            "17caed55-ccf4-5fd2-8dc6-286a38ddea14",
            dmConversationUuid("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb", "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"),
        )
        assertEquals(
            dmConversationUuid(viewer, peerUuid),
            dmConversationUuid(peerUuid, viewer),
        )
        // Upper-case input normalizes to the same canonical derivation as Rust `Uuid::to_string`.
        assertEquals(
            dmConversationUuid(viewer, peerUuid),
            dmConversationUuid(viewer.uppercase(), " $peerUuid "),
        )
        // RFC 4122 §4.3: version 5, variant 10x.
        val derived = dmConversationUuid(viewer, peerUuid)!!
        assertEquals('5', derived[14])
        assertTrue(derived[19] in "89ab")
    }

    @Test
    fun `dm conversation uuid rejects non canonical input`() {
        assertNull(dmConversationUuid("", peerUuid))
        assertNull(dmConversationUuid(viewer, "   "))
        assertNull(dmConversationUuid(viewer, "enalskiy"))
        assertNull(dmConversationUuid(viewer, "00000000000040008000000000001001"))
        assertNull(dmConversationUuid(viewer, "00000000-0000-0000-0000-000000000000"))
        assertNull(dmConversationUuid(null, peerUuid))
        assertNull(canonicalFloraUuid("zzzzzzzz-0000-4000-8000-000000000000"))
    }

    @Test
    fun `profile write route opens the dm thread with the peer params`() {
        val route = messagesThreadRoute(viewerUserUuid = viewer, peer = peer()) ?: error("route")
        assertEquals(FloraSurface.MESSAGES_THREAD, route.surface)
        assertEquals(
            dmConversationUuid(viewer, peerUuid),
            route.param(FloraDeepLinks.PARAM_CONVERSATION_UUID),
        )
        assertEquals(peerUuid, route.param(THREAD_PARAM_OTHER_USER_UUID))
        assertEquals(ProfileFixture.OtherUsername, route.param(THREAD_PARAM_OTHER_USERNAME))
        assertEquals(ProfileFixture.OtherName, route.param(THREAD_PARAM_OTHER_DISPLAY_NAME))
        assertNull(route.param(THREAD_PARAM_OTHER_AVATAR_UUID))
        assertEquals(4, route.params.size)

        val withAvatar = messagesThreadRoute(viewer, peer(avatarUuid = avatarUuid))!!
        assertEquals(avatarUuid, withAvatar.param(THREAD_PARAM_OTHER_AVATAR_UUID))

        // Blank avatar is dropped, labels are trimmed.
        val dirty = messagesThreadRoute(
            viewer,
            peer(avatarUuid = "not-a-uuid", username = " \n enalskiy\t", displayName = " Алексей "),
        )!!
        assertNull(dirty.param(THREAD_PARAM_OTHER_AVATAR_UUID))
        assertEquals("enalskiy", dirty.param(THREAD_PARAM_OTHER_USERNAME))
        assertEquals("Алексей", dirty.param(THREAD_PARAM_OTHER_DISPLAY_NAME))
    }

    @Test
    fun `profile write route rejects blank self blocked and malformed peers`() {
        assertNull(messagesThreadRoute(viewerUserUuid = "", peer = peer()))
        assertNull(messagesThreadRoute(viewerUserUuid = null, peer = peer()))
        assertNull(messagesThreadRoute(viewerUserUuid = viewer, peer = peer(userUuid = "")))
        assertNull(messagesThreadRoute(viewerUserUuid = viewer, peer = peer(userUuid = "enalskiy")))
        assertNull(messagesThreadRoute(viewerUserUuid = viewer, peer = peer(userUuid = viewer)))
        assertNull(messagesThreadRoute(viewerUserUuid = viewer, peer = peer(userUuid = viewer.uppercase())))
        assertNull(messagesThreadRoute(viewerUserUuid = viewer, peer = peer(accountBlocked = true)))
        assertNull(
            messagesThreadRoute(
                viewerUserUuid = viewer,
                peer = peer(userUuid = "00000000-0000-0000-0000-000000000000"),
            ),
        )
    }

    @Test
    fun `production route survives the navigator and seeds the first fetch peer`() {
        val nav = FloraNavController(
            FloraRoute(FloraSurface.PROFILE_USERNAME, mapOf(FloraDeepLinks.PARAM_USERNAME to "enalskiy")),
        )
        val route = messagesThreadRoute(viewer, peer()) ?: error("route")
        nav.navigate(route)

        val current = nav.currentRoute
        assertEquals(FloraSurface.MESSAGES_THREAD, current.surface)
        assertEquals(route, current)

        val seededPeer = threadPeerFromRoute(current) ?: error("seeded peer")
        assertEquals(route.param(FloraDeepLinks.PARAM_CONVERSATION_UUID), seededPeer.conversationUuid)
        assertEquals(peerUuid, seededPeer.userUuid)
        assertEquals(ProfileFixture.OtherUsername, seededPeer.username)
        assertEquals(ProfileFixture.OtherName, seededPeer.displayName)
        assertNull(seededPeer.avatarUuid)

        // First `/messages` fetch already carries the recipient so an empty inbox still resolves.
        assertEquals(
            "/api/messaging/conversations/${seededPeer.conversationUuid}/messages?otherUserUuid=$peerUuid",
            messagesThreadPath(seededPeer.conversationUuid, otherUserUuid = seededPeer.userUuid),
        )

        // Back navigation still unwinds to the messages root the thread was pushed onto.
        assertTrue(nav.back())
        assertEquals(FloraSurface.MESSAGES, nav.currentRoute.surface)
    }

    @Test
    fun `server conversation row enriches the seeded peer without retargeting`() {
        val seededPeer = seeded(avatar = avatarUuid)

        assertEquals(seededPeer, threadPeerMergeSeeded(seededPeer, null))
        // No peer uuid in the row: nothing to merge.
        assertEquals(
            seededPeer,
            threadPeerMergeSeeded(
                seededPeer,
                ThreadPeer(conversationUuid = seededPeer.conversationUuid, userUuid = ""),
            ),
        )

        // Partial row of the same peer: presence arrives, profile name/avatar survive.
        val partial = ThreadPeer(
            conversationUuid = seededPeer.conversationUuid,
            userUuid = peerUuid,
            isOnline = true,
            lastSeenAt = "2026-12-26T12:00:00Z",
        )
        val enriched = threadPeerMergeSeeded(seededPeer, partial)
        assertEquals(seededPeer.conversationUuid, enriched.conversationUuid)
        assertEquals(peerUuid, enriched.userUuid)
        assertEquals(seededPeer.username, enriched.username)
        assertEquals(seededPeer.displayName, enriched.displayName)
        assertEquals(avatarUuid, enriched.avatarUuid)
        assertTrue(enriched.isOnline)
        assertEquals(partial.lastSeenAt, enriched.lastSeenAt)

        // Full row wins for the fields it actually has.
        val full = partial.copy(
            username = "enalskiy",
            displayName = "Алексей Е.",
            avatarUuid = "00000000-0000-4000-8000-000000000778",
        )
        val named = threadPeerMergeSeeded(seededPeer, full)
        assertEquals("Алексей Е.", named.displayName)
        assertEquals("00000000-0000-4000-8000-000000000778", named.avatarUuid)

        // A row for another user must never become the send recipient.
        val other = ThreadPeer(
            conversationUuid = seededPeer.conversationUuid,
            userUuid = "00000000-0000-4000-8000-000000001002",
            displayName = "Чужой",
        )
        assertEquals(seededPeer, threadPeerMergeSeeded(seededPeer, other))
        assertNotEquals(other.userUuid, threadPeerMergeSeeded(seededPeer, other).userUuid)
    }

    @Test
    fun `bare deep link thread keeps the legacy unseeded peer`() {
        val conversationUuid = "00000000-0000-4000-8000-000000000501"
        val route = FloraDeepLinks.parse("flora://messages/$conversationUuid")
        assertNotNull(route)
        assertEquals(FloraSurface.MESSAGES_THREAD, route.surface)
        assertEquals(conversationUuid, route.param(FloraDeepLinks.PARAM_CONVERSATION_UUID))
        assertNull(route.param(THREAD_PARAM_OTHER_USER_UUID))
        assertNull(threadPeerFromRoute(route))
        // Notification / cold-start links still fetch without a peer hint.
        assertEquals(
            "/api/messaging/conversations/$conversationUuid/messages",
            messagesThreadPath(conversationUuid),
        )
    }
}
