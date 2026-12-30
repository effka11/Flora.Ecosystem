package social.flora.mobile.feature.people

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import social.flora.mobile.feature.profile.ProfileMe
import social.flora.mobile.preload.FloraDataCache
import social.flora.mobile.preload.FloraPreloadKeys

class PeopleCacheTest {

    private fun user(username: String, isFollowing: Boolean = false) = PeopleUser(
        username = username,
        displayName = username,
        avatarUuid = null,
        followerCount = 0,
        isFollowing = isFollowing,
        accountBlocked = false,
        userUuid = "u-$username",
        isOnline = false,
    )

    @Test
    fun `people cache seeds read preload keys and value types`() {
        val cache = FloraDataCache { 0L }
        val recommended = listOf(user("alice"))
        val followers = listOf(user("bob"))
        val following = listOf(user("carol", isFollowing = true))
        cache.put(FloraPreloadKeys.PEOPLE_RECOMMENDED, recommended)
        cache.put(FloraPreloadKeys.peopleFollowers("@Viewer"), followers)
        cache.put(FloraPreloadKeys.peopleFollowing("viewer"), following)

        val seeds = readPeopleCacheSeeds(cache, "@Viewer")
        assertEquals(recommended, seeds.recommended)
        assertEquals(followers, seeds.followers)
        assertEquals(following, seeds.following)
        assertEquals(followers, cache.peek<List<PeopleUser>>("people:followers:viewer"))

        val anonymous = readPeopleCacheSeeds(cache, null)
        assertEquals(recommended, anonymous.recommended)
        assertNull(anonymous.followers)
        assertNull(anonymous.following)
        assertNull(readPeopleCacheSeeds(null, "viewer").recommended)
    }

    @Test
    fun `people seeded list picks the active tab cache and derives friends`() {
        val recommended = listOf(user("rec"))
        val followers = listOf(user("alice"), user("bob"))
        val following = listOf(user("bob"), user("carol"))
        val seeds = PeopleCacheSeeds(
            recommended = recommended,
            followers = followers,
            following = following,
        )

        assertEquals(recommended, peopleSeededList("recommended", false, seeds))
        assertEquals(followers, peopleSeededList("followers", false, seeds))
        assertEquals(following, peopleSeededList("following", false, seeds))
        assertEquals(listOf("bob"), peopleSeededList("friends", false, seeds)?.map { it.username })
        assertNull(peopleSeededList("recommended", true, seeds))
        assertNull(peopleSeededList("followers", true, seeds))
        assertNull(peopleSeededList("friends", false, seeds.copy(following = null)))
        assertNull(peopleSeededList("search:alice", false, seeds))
        assertNull(peopleSeededList("recommended", false, PeopleCacheSeeds()))
    }

    @Test
    fun `people friends keep follower order and require a mutual follow`() {
        val followers = listOf(user("alice"), user("carol"), user("bob"))
        val following = listOf(user("bob"), user("alice"), user("dave"))
        assertEquals(
            listOf("alice", "bob"),
            peopleFriends(followers, following).map { it.username },
        )
    }

    @Test
    fun `invalidating people cache clears people keys target profile and keeps others`() {
        val cache = FloraDataCache { 0L }
        cache.put(FloraPreloadKeys.PEOPLE_RECOMMENDED, listOf(user("alice")))
        cache.put(FloraPreloadKeys.peopleFollowers("viewer"), listOf(user("bob")))
        cache.put(FloraPreloadKeys.peopleFollowing("viewer"), listOf(user("carol")))
        cache.put(FloraPreloadKeys.profile("bob"), "bob-profile")
        cache.put(FloraPreloadKeys.profile("carol"), "carol-profile")
        cache.put(FloraPreloadKeys.AUTH_ME, ProfileMe(userUuid = "u1", username = "viewer"))

        invalidatePeopleCache(cache, "@Bob")

        assertNull(cache.peek<List<PeopleUser>>(FloraPreloadKeys.PEOPLE_RECOMMENDED))
        assertNull(cache.peek<List<PeopleUser>>(FloraPreloadKeys.peopleFollowers("viewer")))
        assertNull(cache.peek<List<PeopleUser>>(FloraPreloadKeys.peopleFollowing("viewer")))
        assertNull(cache.peek<String>(FloraPreloadKeys.profile("bob")))
        assertEquals("carol-profile", cache.peek<String>(FloraPreloadKeys.profile("carol")))
        assertEquals("viewer", cache.peek<ProfileMe>(FloraPreloadKeys.AUTH_ME)?.username)

        cache.put(FloraPreloadKeys.PEOPLE_RECOMMENDED, listOf(user("alice")))
        invalidatePeopleCache(cache, null)
        assertNull(cache.peek<List<PeopleUser>>(FloraPreloadKeys.PEOPLE_RECOMMENDED))
        assertEquals("carol-profile", cache.peek<String>(FloraPreloadKeys.profile("carol")))
        invalidatePeopleCache(null, "bob")
    }

    @Test
    fun `following count patch updates cached me and floors at zero`() {
        val cache = FloraDataCache { 0L }
        val me = ProfileMe(
            userUuid = "u1",
            username = "viewer",
            displayName = "Viewer",
            avatarUuid = "a1",
            followersCount = 4,
            followingCount = 2,
        )
        cache.put(FloraPreloadKeys.AUTH_ME, me)

        patchCachedMeFollowingCount(cache, 1)
        assertEquals(me.copy(followingCount = 3), cache.peek<ProfileMe>(FloraPreloadKeys.AUTH_ME))

        patchCachedMeFollowingCount(cache, -5)
        assertEquals(me.copy(followingCount = 0), cache.peek<ProfileMe>(FloraPreloadKeys.AUTH_ME))

        patchCachedMeFollowingCount(cache, 0)
        patchCachedMeFollowingCount(null, 1)
        val empty = FloraDataCache { 0L }
        patchCachedMeFollowingCount(empty, 1)
        assertNull(empty.peek<ProfileMe>(FloraPreloadKeys.AUTH_ME))
    }
}
