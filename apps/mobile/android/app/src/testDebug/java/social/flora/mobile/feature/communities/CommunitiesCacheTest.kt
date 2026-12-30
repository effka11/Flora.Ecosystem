package social.flora.mobile.feature.communities

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import social.flora.mobile.feature.profile.ProfileMe
import social.flora.mobile.preload.FloraDataCache
import social.flora.mobile.preload.FloraPreloadKeys

class CommunitiesCacheTest {

    private fun community(id: String, role: CommunityRole? = null) = CommunityItem(
        communityId = id,
        name = "name-$id",
        slug = "slug-$id",
        memberCount = 0,
        avatarUuid = null,
        isPrivate = false,
        role = role,
    )

    @Test
    fun `communities cache seeds read preload keys and value types`() {
        val cache = FloraDataCache { 0L }
        val recommended = listOf(community("r1"))
        val owned = listOf(community("o1", CommunityRole.OWNER))
        val subscriptions = listOf(community("s1", CommunityRole.MEMBER))
        cache.put(FloraPreloadKeys.COMMUNITIES_RECOMMENDED, recommended)
        cache.put(FloraPreloadKeys.COMMUNITIES_OWNED, owned)
        cache.put(FloraPreloadKeys.communitiesSubscriptions("@Viewer"), subscriptions)

        val seeds = readCommunitiesCacheSeeds(cache, "@Viewer")
        assertEquals(recommended, seeds.recommended)
        assertEquals(owned, seeds.owned)
        assertEquals(subscriptions, seeds.subscriptions)
        assertEquals(
            subscriptions,
            cache.peek<List<CommunityItem>>("communities:subscriptions:viewer"),
        )

        val anonymous = readCommunitiesCacheSeeds(cache, null)
        assertEquals(recommended, anonymous.recommended)
        assertEquals(owned, anonymous.owned)
        assertNull(anonymous.subscriptions)
        assertNull(readCommunitiesCacheSeeds(null, "viewer").recommended)
    }

    @Test
    fun `invalidating communities cache clears hub keys and keeps unrelated entries`() {
        val cache = FloraDataCache { 0L }
        cache.put(FloraPreloadKeys.COMMUNITIES_RECOMMENDED, listOf(community("r1")))
        cache.put(FloraPreloadKeys.COMMUNITIES_OWNED, listOf(community("o1")))
        cache.put(FloraPreloadKeys.communitiesSubscriptions("viewer"), listOf(community("s1")))
        cache.put(FloraPreloadKeys.communitiesSubscriptions("other"), listOf(community("s2")))
        cache.put(FloraPreloadKeys.AUTH_ME, ProfileMe(userUuid = "u1", username = "viewer"))
        cache.put(FloraPreloadKeys.PEOPLE_RECOMMENDED, "people")

        invalidateCommunitiesCache(cache)

        assertNull(cache.peek<List<CommunityItem>>(FloraPreloadKeys.COMMUNITIES_RECOMMENDED))
        assertNull(cache.peek<List<CommunityItem>>(FloraPreloadKeys.COMMUNITIES_OWNED))
        assertNull(
            cache.peek<List<CommunityItem>>(FloraPreloadKeys.communitiesSubscriptions("viewer")),
        )
        assertNull(
            cache.peek<List<CommunityItem>>(FloraPreloadKeys.communitiesSubscriptions("other")),
        )
        assertEquals("viewer", cache.peek<ProfileMe>(FloraPreloadKeys.AUTH_ME)?.username)
        assertEquals("people", cache.peek<String>(FloraPreloadKeys.PEOPLE_RECOMMENDED))
        invalidateCommunitiesCache(null)
    }
}
