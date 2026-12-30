package social.flora.mobile.preload

import java.io.File
import java.nio.file.Files
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.feature.communities.CommunityItem
import social.flora.mobile.feature.feed.FeedListState
import social.flora.mobile.feature.feed.FeedPost
import social.flora.mobile.feature.messages.MessagesConversation
import social.flora.mobile.feature.messages.MessagesConversationsPage
import social.flora.mobile.feature.messages.MessagesGroup
import social.flora.mobile.feature.messages.MessagesOverlay
import social.flora.mobile.feature.messages.ThreadMessageDto
import social.flora.mobile.feature.messages.ThreadMessagesPage
import social.flora.mobile.feature.music.MusicPlaylist
import social.flora.mobile.feature.music.MusicTrack
import social.flora.mobile.feature.people.PeopleUser
import social.flora.mobile.feature.profile.ProfilePost
import social.flora.mobile.feature.profile.PublicProfile

class FloraDiskSnapshotsTest {
    private val dir: File = Files.createTempDirectory("flora_d1_test").toFile()

    @After
    fun tearDown() {
        dir.deleteRecursively()
    }

    private fun feedState(vararg ids: String) = FeedListState(
        items = ids.map(::feedPost),
        loading = false,
        nextCursor = "next",
        hasMore = true,
    )

    private fun feedPost(id: String, text: String = "hello") = FeedPost(
        postUuid = id,
        authorUserUuid = "u1",
        authorUsername = "user",
        authorDisplayName = "User",
        authorAvatarUuid = null,
        authorAccountBlocked = false,
        communityUuid = null,
        communityName = null,
        communitySlug = null,
        communityAvatarUuid = null,
        text = text,
        createdAt = "2026-01-01T00:00:00Z",
        likeCount = 0,
        commentCount = 0,
        repostCount = 0,
        viewCount = 0,
        likedByMe = false,
        repostedByMe = false,
        imageUuids = emptyList(),
        videoUuid = null,
        videoStatus = null,
    )

    private fun person(username: String) = PeopleUser(
        username = username,
        displayName = username.uppercase(),
        avatarUuid = null,
        followerCount = 1,
        isFollowing = false,
        accountBlocked = false,
        userUuid = "uuid-$username",
        isOnline = false,
    )

    private fun conversation(uuid: String, wire: String? = "wire", content: String? = "plain") =
        MessagesConversation(
            conversationUuid = uuid,
            otherUserUuid = "peer-$uuid",
            otherUsername = "peer",
            otherDisplayName = "Peer",
            lastMessageWire = wire,
            lastMessageContent = content,
        )

    @Test
    fun roundTripPersistsAcrossInstancesAndPreservesUpdatedAt() {
        var now = 1_000L
        val store = FloraDiskSnapshots(dir) { now }
        val state = feedState("p1", "p2")
        assertTrue(store.put(FloraPreloadKeys.feed("recommendations"), state, "Owner-A", now))
        assertTrue(store.put(FloraPreloadKeys.PEOPLE_RECOMMENDED, listOf(person("a")), "owner-a", now))
        assertTrue(store.put(FloraPreloadKeys.MUSIC_LIBRARY, listOf(MusicTrack("t1", "T", "A")), "owner-a", now))
        assertTrue(store.put(FloraPreloadKeys.MUSIC_PLAYLISTS, listOf(MusicPlaylist("p1", "P")), "owner-a", now))
        assertTrue(
            store.put(FloraPreloadKeys.communitiesSubscriptions("@Alice"), listOf(CommunityItem("c1", "C", "c")), "owner-a", now),
        )
        assertTrue(store.put(FloraPreloadKeys.profile("@Alice"), PublicProfile("u1", "alice", "Alice"), "owner-a", now))
        assertTrue(store.put(FloraPreloadKeys.profilePosts("@Alice"), listOf(ProfilePost("p1", "hi", "2026-01-01T00:00:00Z")), "owner-a", now))
        assertTrue(
            store.put(
                FloraPreloadKeys.MESSAGES_CONVERSATIONS,
                MessagesConversationsPage(listOf(conversation("c1")), "cursor"),
                "owner-a",
                now,
            ),
        )
        assertTrue(store.put(FloraPreloadKeys.MESSAGES_GROUPS, listOf(MessagesGroup("g1", "Group")), "owner-a", now))
        assertTrue(store.put(FloraPreloadKeys.MESSAGES_OVERLAY, MessagesOverlay(archivedByPeer = setOf("g1")), "owner-a", now))
        assertTrue(store.put(FloraPreloadKeys.MESSAGES_VIEWER_UUID, "Owner-A", "owner-a", now))
        assertTrue(
            store.put(
                FloraPreloadKeys.threadFirst("c1"),
                ThreadMessagesPage(listOf(ThreadMessageDto("m1", "c1", "u1", "wire")), null),
                "owner-a",
                now,
            ),
        )
        val reopened = FloraDiskSnapshots(dir) { now }
        val feed = reopened.read(FloraPreloadKeys.feed("recommendations"), "owner-a")
        assertNotNull(feed)
        assertEquals(now, feed!!.updatedAt)
        assertEquals(state, feed.value)
        val conversations = reopened.read(FloraPreloadKeys.MESSAGES_CONVERSATIONS, "OWNER-A")!!
            .value as MessagesConversationsPage
        assertEquals("cursor", conversations.nextCursor)
        assertEquals("c1", conversations.items.single().conversationUuid)
        assertNull(conversations.items.single().lastMessageContent)
        assertEquals(1_000L, reopened.read(FloraPreloadKeys.threadFirst("c1"), "owner-a")!!.updatedAt)
    }

    @Test
    fun foreignOwnerReadDeletesSnapshotAndRejectsOwnerSwitch() {
        val store = FloraDiskSnapshots(dir)
        assertTrue(store.put(FloraPreloadKeys.PEOPLE_RECOMMENDED, listOf(person("a")), "owner-a"))
        assertNull(store.read(FloraPreloadKeys.PEOPLE_RECOMMENDED, "owner-b"))
        assertFalse(store.hasEntries())
        assertTrue(store.put(FloraPreloadKeys.PEOPLE_RECOMMENDED, listOf(person("b")), "owner-a"))
        assertTrue(store.put(FloraPreloadKeys.PEOPLE_RECOMMENDED, listOf(person("c")), "owner-b"))
        val reopened = FloraDiskSnapshots(dir)
        assertEquals(
            listOf(person("c")),
            reopened.read(FloraPreloadKeys.PEOPLE_RECOMMENDED, "owner-b")!!.value,
        )
        // A foreign-owner read deletes the snapshot.
        assertNull(reopened.read(FloraPreloadKeys.PEOPLE_RECOMMENDED, "owner-a"))
        assertFalse(reopened.hasEntries())
    }

    @Test
    fun perFamilyTtlExpiresSnapshots() {
        var now = 0L
        val store = FloraDiskSnapshots(dir) { now }
        assertTrue(store.put(FloraPreloadKeys.feed("recommendations"), feedState("p1"), "owner"))
        assertTrue(store.put(FloraPreloadKeys.PEOPLE_RECOMMENDED, listOf(person("a")), "owner"))
        assertTrue(store.put(FloraPreloadKeys.MUSIC_LIBRARY, listOf(MusicTrack("t", "T", "A")), "owner"))
        now = FloraSnapshotPolicy.FEED_TTL_MS // exactly 12h is still valid
        assertNotNull(store.read(FloraPreloadKeys.feed("recommendations"), "owner"))
        now = FloraSnapshotPolicy.FEED_TTL_MS + 1
        assertNull(store.read(FloraPreloadKeys.feed("recommendations"), "owner"))
        assertNotNull(store.read(FloraPreloadKeys.PEOPLE_RECOMMENDED, "owner"))
        now = FloraSnapshotPolicy.LISTS_TTL_MS + 1
        assertNull(store.read(FloraPreloadKeys.PEOPLE_RECOMMENDED, "owner"))
        assertNotNull(store.read(FloraPreloadKeys.MUSIC_LIBRARY, "owner"))
        now = FloraSnapshotPolicy.MUSIC_TTL_MS + 1
        assertNull(store.read(FloraPreloadKeys.MUSIC_LIBRARY, "owner"))
    }

    @Test
    fun rejectsSchemaDriftCorruptPayloadAndNonPersistentKeys() {
        val store = FloraDiskSnapshots(dir)
        assertFalse(store.put(FloraPreloadKeys.AUTH_ME, "secret", "owner"))
        assertFalse(store.put(FloraPreloadKeys.SETTINGS_ME, "secret", "owner"))
        assertFalse(store.put("search:feed:query", listOf(feedPost("p")), "owner"))
        assertFalse(store.put("notifications:4:all:", listOf("x"), "owner"))
        assertTrue(store.put(FloraPreloadKeys.PEOPLE_RECOMMENDED, listOf(person("a")), "owner"))

        val fileName = store.keys().single().let { key ->
            dir.listFiles()!!.first { file -> file.name.endsWith(".json") && file.name != FloraDiskSnapshots.INDEX_FILE }
        }
        val original = fileName.readText()
        fileName.writeText(original.replace("\"schema\":1", "\"schema\":2"))
        assertNull(store.read(FloraPreloadKeys.PEOPLE_RECOMMENDED, "owner"))
        assertFalse(store.hasEntries())

        assertTrue(store.put(FloraPreloadKeys.PEOPLE_RECOMMENDED, listOf(person("a")), "owner"))
        val snapshotFile = dir.listFiles()!!.first { it.name.endsWith(".json") && it.name != FloraDiskSnapshots.INDEX_FILE }
        snapshotFile.writeText("not-json")
        assertNull(store.read(FloraPreloadKeys.PEOPLE_RECOMMENDED, "owner"))
        assertFalse(store.hasEntries())
    }

    @Test
    fun skipsOversizedPayload() {
        val store = FloraDiskSnapshots(dir)
        val huge = feedState("p1").copy(items = listOf(feedPost("p1", "x".repeat(300_000))))
        assertFalse(store.put(FloraPreloadKeys.feed("recommendations"), huge, "owner"))
        assertEquals(1, store.skippedBySize)
        assertFalse(store.hasEntries())
    }

    @Test
    fun conversationSanitizerCapsItemsAndClearsPlaintextWhenWireExists() {
        val store = FloraDiskSnapshots(dir)
        val items = (1..70).map { index ->
            conversation(
                "c$index",
                wire = if (index % 2 == 0) "wire" else null,
                content = if (index % 2 == 0) "plain" else "local",
            )
        }
        assertTrue(store.put(FloraPreloadKeys.MESSAGES_CONVERSATIONS, MessagesConversationsPage(items, null), "owner"))
        val page = store.read(FloraPreloadKeys.MESSAGES_CONVERSATIONS, "owner")!!.value as MessagesConversationsPage
        assertEquals(60, page.items.size)
        val even = page.items.first { it.conversationUuid == "c2" }
        assertNull("plaintext preview is dropped when wire exists", even.lastMessageContent)
        val odd = page.items.first { it.conversationUuid == "c1" }
        assertEquals("local", odd.lastMessageContent)
    }

    @Test
    fun threadSnapshotKeepsLastFortyMessagesAndCapsThreadCount() {
        var now = 1_000L
        val store = FloraDiskSnapshots(dir) { now }
        val messages = (1..45).map { ThreadMessageDto("m$it", "c", "u", "wire") }
        assertTrue(
            store.put(
                FloraPreloadKeys.threadFirst("c"),
                ThreadMessagesPage(messages, null),
                "owner",
                now,
            ),
        )
        val page = store.read(FloraPreloadKeys.threadFirst("c"), "owner")!!.value as ThreadMessagesPage
        assertEquals(40, page.items.size)
        assertEquals("m6", page.items.first().messageUuid)
        assertEquals("m45", page.items.last().messageUuid)

        repeat(FloraSnapshotPolicy.MAX_THREAD_SNAPSHOTS + 3) { index ->
            now += 1
            assertTrue(
                store.put(
                    FloraPreloadKeys.threadFirst("t$index"),
                    ThreadMessagesPage(listOf(ThreadMessageDto("m$index", "c", "u", "wire")), null),
                    "owner",
                    now,
                ),
            )
        }
        val threadKeys = store.keys().filter { it.startsWith("messages:thread:") }
        assertEquals(FloraSnapshotPolicy.MAX_THREAD_SNAPSHOTS, threadKeys.size)
        assertNull(store.read(FloraPreloadKeys.threadFirst("t0"), "owner"))
        assertNotNull(
            "keys=${store.keys().sorted()}",
            store.read(
                FloraPreloadKeys.threadFirst("t${FloraSnapshotPolicy.MAX_THREAD_SNAPSHOTS}"),
                "owner",
            ),
        )
    }

    @Test
    fun removePrefixAndClearDropMatchingSnapshots() {
        val store = FloraDiskSnapshots(dir)
        assertTrue(store.put(FloraPreloadKeys.peopleFollowing("alice"), listOf(person("b")), "owner"))
        assertTrue(store.put(FloraPreloadKeys.profile("alice"), PublicProfile("u", "alice", "Alice"), "owner"))
        assertTrue(store.put(FloraPreloadKeys.profilePosts("alice"), listOf(ProfilePost("p", "x", "t")), "owner"))
        assertTrue(store.put(FloraPreloadKeys.MUSIC_LIBRARY, listOf(MusicTrack("t", "T", "A")), "owner"))
        store.removePrefix("people:")
        assertNull(store.read(FloraPreloadKeys.peopleFollowing("alice"), "owner"))
        assertNotNull(store.read(FloraPreloadKeys.profile("alice"), "owner"))
        store.removePrefix("profile:")
        assertNull(store.read(FloraPreloadKeys.profilePosts("alice"), "owner"))
        assertNotNull(store.read(FloraPreloadKeys.MUSIC_LIBRARY, "owner"))
        store.clear()
        assertFalse(store.hasEntries())
        assertFalse(store.read(FloraPreloadKeys.MUSIC_LIBRARY, "owner") != null)
        assertTrue(dir.listFiles().orEmpty().isEmpty())
    }

    @Test
    fun criticalKeysPutChatsBeforeActiveRoute() {
        val feedKeys = FloraSnapshotKeys.criticalKeys(
            social.flora.navigation.FloraRoute(social.flora.navigation.FloraSurface.FEED),
        )
        assertEquals(FloraSnapshotKeys.messagesList, feedKeys.take(4))
        assertTrue(feedKeys.contains(FloraPreloadKeys.feed("recommendations")))
        assertTrue(feedKeys.contains(FloraPreloadKeys.feed("subscriptions")))

        val peopleKeys = FloraSnapshotKeys.criticalKeys(
            social.flora.navigation.FloraRoute(social.flora.navigation.FloraSurface.PEOPLE),
        )
        assertEquals(FloraPreloadKeys.PEOPLE_RECOMMENDED, peopleKeys.last())

        val threadKeys = FloraSnapshotKeys.criticalKeys(
            social.flora.navigation.FloraRoute(
                social.flora.navigation.FloraSurface.MESSAGES_THREAD,
                mapOf(social.flora.navigation.FloraDeepLinks.PARAM_CONVERSATION_UUID to "C-1"),
            ),
        )
        assertEquals(FloraPreloadKeys.threadFirst("C-1"), threadKeys.last())

        val handleKeys = FloraSnapshotKeys.handleKeys("@Alice")
        assertTrue(handleKeys.contains(FloraPreloadKeys.profile("@Alice")))
        assertTrue(handleKeys.contains(FloraPreloadKeys.peopleFollowers("alice")))
        assertTrue(handleKeys.contains(FloraPreloadKeys.communitiesSubscriptions("alice")))
    }
}
