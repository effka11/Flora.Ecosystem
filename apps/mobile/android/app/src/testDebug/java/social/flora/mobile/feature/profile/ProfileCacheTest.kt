package social.flora.mobile.feature.profile

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.preload.FloraDataCache
import social.flora.mobile.preload.FloraPreloadKeys

class ProfileCacheTest {

    private fun post(uuid: String, content: String) = ProfilePost(
        postUuid = uuid,
        content = content,
        createdAt = "2025-11-16T12:00:00Z",
    )

    @Test
    fun `profile post cache update patches content and delete removes entry`() {
        val cache = FloraDataCache { 0L }
        val key = FloraPreloadKeys.profilePosts("@Alice")
        cache.put(key, listOf(post("p1", "old"), post("p2", "keep")))

        patchCachedProfilePosts(cache, "alice") { list ->
            profilePostsWithContent(list, "p1", "new")
        }
        assertEquals(
            listOf("new", "keep"),
            cache.peek<List<ProfilePost>>(FloraPreloadKeys.profilePosts("ALICE"))
                ?.map { it.content },
        )

        patchCachedProfilePosts(cache, "@alice") { list ->
            profilePostsWithout(list, "p2")
        }
        assertEquals(listOf("p1"), cache.peek<List<ProfilePost>>(key)?.map { it.postUuid })
    }

    @Test
    fun `profile cache patch ignores missing username or key`() {
        val cache = FloraDataCache { 0L }
        patchCachedProfilePosts(cache, "nobody") { list -> profilePostsWithout(list, "p1") }
        patchCachedProfilePosts(cache, null) { list -> profilePostsWithout(list, "p1") }
        assertNull(cache.peek<List<ProfilePost>>(FloraPreloadKeys.profilePosts("nobody")))
    }

    @Test
    fun `auth me profile and posts share preload keys and value types`() {
        val cache = FloraDataCache { 0L }
        val me = ProfileMe(userUuid = "u1", username = "alice", displayName = "Alice")
        val profile = PublicProfile(userUuid = "u1", username = "alice", displayName = "Alice")
        val posts = listOf(post("p1", "hello"))
        cache.put(FloraPreloadKeys.AUTH_ME, me)
        cache.put(FloraPreloadKeys.profile("@Alice"), profile)
        cache.put(FloraPreloadKeys.profilePosts("alice"), posts)

        assertEquals(me, cache.peek<ProfileMe>(FloraPreloadKeys.AUTH_ME))
        assertEquals(profile, cache.peek<PublicProfile>(FloraPreloadKeys.profile("alice")))
        assertEquals(posts, cache.peek<List<ProfilePost>>(FloraPreloadKeys.profilePosts("@ALICE")))
    }

    @Test
    fun `update cached me avatar keeps rest of cached me`() {
        val cache = FloraDataCache { 0L }
        val me = ProfileMe(
            userUuid = "u1",
            username = "alice",
            displayName = "Alice",
            avatarUuid = "old-avatar",
        )
        cache.put(FloraPreloadKeys.AUTH_ME, me)

        updateCachedMeAvatar(cache, "new-avatar")

        val updated = cache.peek<ProfileMe>(FloraPreloadKeys.AUTH_ME)
        assertEquals("new-avatar", updated?.avatarUuid)
        assertEquals(me.copy(avatarUuid = "new-avatar"), updated)
    }

    @Test
    fun `profile feed posts maps only when a header is present`() {
        val profile = PublicProfile(userUuid = "u1", username = "alice", displayName = "Alice")
        assertEquals(1, profileFeedPosts(listOf(post("p1", "hello")), profile).size)
        assertTrue(profileFeedPosts(listOf(post("p1", "hello")), null).isEmpty())
    }
}
