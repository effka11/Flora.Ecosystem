package social.flora.mobile.preload

import java.io.File
import java.nio.file.Files
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.feature.feed.FeedListState
import social.flora.mobile.feature.feed.FeedPost

class FloraDiskSyncTest {
    private val dir: File = Files.createTempDirectory("flora_d1_sync_test").toFile()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    @After
    fun tearDown() {
        scope.cancel()
        dir.deleteRecursively()
    }

    private fun feedState(text: String) = FeedListState(
        items = listOf(
            FeedPost(
                postUuid = "p1",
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
            ),
        ),
        loading = false,
    )

    private fun awaitUntil(message: String, condition: () -> Boolean) {
        val deadline = System.currentTimeMillis() + 5_000
        while (System.currentTimeMillis() < deadline) {
            if (condition()) return
            Thread.sleep(10)
        }
        assertTrue(message, condition())
    }

    @Test
    fun writeThroughCoalescesInvalidatesAndWipes() = runBlocking {
        val snapshots = FloraDiskSnapshots(dir)
        val disk = FloraDiskSync(snapshots, scope)
        val cache = FloraDataCache.withListener(disk)
        disk.setOwner("owner-a")
        val key = FloraPreloadKeys.feed("recommendations")

        cache.put(key, feedState("stale"))
        cache.fetch(key, force = true) { feedState("fresh") }
        awaitUntil("latest put reaches disk") {
            (snapshots.read(key, "owner-a")?.value as? FeedListState)?.items?.firstOrNull()?.text == "fresh"
        }

        cache.put(FloraPreloadKeys.AUTH_ME, "not persisted")
        cache.put("search:feed:query", listOf("x"))
        cache.invalidate(key)
        awaitUntil("invalidate deletes disk snapshot") { snapshots.read(key, "owner-a") == null }

        cache.put(key, feedState("again"))
        awaitUntil("second put reaches disk") { snapshots.read(key, "owner-a") != null }
        disk.wipe()
        awaitUntil("wipe clears disk") { !snapshots.hasEntries() }
    }

    @Test
    fun putsBeforeOwnerBindingAreWrittenOnceOwnerArrives() = runBlocking {
        val snapshots = FloraDiskSnapshots(dir)
        val disk = FloraDiskSync(snapshots, scope)
        val cache = FloraDataCache.withListener(disk)
        val key = FloraPreloadKeys.feed("recommendations")
        cache.put(key, feedState("early"))
        Thread.sleep(150)
        assertNull(snapshots.read(key, "owner-a"))
        disk.setOwner("owner-a")
        awaitUntil("queued put flushes after owner binding") {
            (snapshots.read(key, "owner-a")?.value as? FeedListState)?.items?.firstOrNull()?.text == "early"
        }
    }

    @Test
    fun hydrationSeedsCacheWithSnapshotTimestampWithoutWriteThrough() {
        var now = 10_000L
        val snapshots = FloraDiskSnapshots(dir) { now }
        val key = FloraPreloadKeys.feed("recommendations")
        assertTrue(snapshots.put(key, feedState("cached"), "owner-a", now))
        now = 10_500L
        val disk = FloraDiskSync(snapshots, scope)
        val cache = FloraDataCache.withListener(disk) { now }
        disk.hydrateKeys(cache, listOf(key), "owner-a")
        val seeded = cache.peek<FeedListState>(key)
        assertNotNull(seeded)
        assertEquals("cached", seeded!!.items.single().text)
        assertEquals(500L, cache.ageMs(key))
        // Hydration is not a write-through; the file timestamp stays untouched.
        assertEquals(10_000L, snapshots.read(key, "owner-a")!!.updatedAt)

        val wrongOwner = FloraDataCache()
        disk.hydrateKeys(wrongOwner, listOf(key), "owner-b")
        assertNull(wrongOwner.peek<FeedListState>(key))
    }

    @Test
    fun deferredHydrationRestoresHandleScopedSnapshotsWithoutMe() = runBlocking {
        val snapshots = FloraDiskSnapshots(dir)
        val followers = listOf(
            social.flora.mobile.feature.people.PeopleUser(
                username = "bob",
                displayName = "Bob",
                avatarUuid = null,
                followerCount = 1,
                isFollowing = false,
                accountBlocked = false,
                userUuid = "u-bob",
                isOnline = false,
            ),
        )
        assertTrue(snapshots.put(FloraPreloadKeys.peopleFollowers("alice"), followers, "owner-a"))
        val disk = FloraDiskSync(snapshots, scope)
        val cache = FloraDataCache.withListener(disk)
        disk.hydrateDeferredRest(cache, "owner-a")
        awaitUntil("handle-scoped snapshot hydrated from index") {
            cache.peek<List<Any>>(FloraPreloadKeys.peopleFollowers("alice")) != null
        }
    }

    @Test
    fun invalidatePrefixAndClearListenerEventsAreForwarded() = runBlocking {
        val snapshots = FloraDiskSnapshots(dir)
        val disk = FloraDiskSync(snapshots, scope)
        val cache = FloraDataCache.withListener(disk)
        disk.setOwner("owner-a")
        val profileKey = FloraPreloadKeys.profile("alice")
        assertTrue(cache.fetch<Any>(FloraPreloadKeys.AUTH_ME) { "me" } != null)
        disk.hydrateKeys(cache, emptyList(), "owner-a")
        // Direct listener queue behavior via cache invalidation prefixes.
        disk.onPut(profileKey, social.flora.mobile.feature.profile.PublicProfile("u", "alice", "Alice"))
        awaitUntil("profile snapshot written") { snapshots.read(profileKey, "owner-a") != null }
        cache.invalidatePrefix("profile:")
        awaitUntil("prefix invalidation deletes snapshot") { snapshots.read(profileKey, "owner-a") == null }
        cache.clear()
        assertNull(cache.peek<Any>(FloraPreloadKeys.AUTH_ME))
    }
}
