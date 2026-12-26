package social.flora.mobile.feature.feed

import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.i18n.FloraI18nKeys
import social.flora.mobile.shell.FloraShellFixture

class FeedInteractionTest {

    private fun post(
        uuid: String = "p1",
        liked: Boolean = false,
        reposted: Boolean = false,
        likes: Int = 0,
        reposts: Int = 0,
        username: String = "flora",
        authorUuid: String = "u1",
    ): FeedPost = FeedPost(
        postUuid = uuid,
        authorUserUuid = authorUuid,
        authorUsername = username,
        authorDisplayName = "Flora",
        authorAvatarUuid = null,
        authorAccountBlocked = false,
        communityUuid = null,
        communityName = null,
        communitySlug = null,
        communityAvatarUuid = null,
        text = "text",
        createdAt = "2025-11-16T12:00:00Z",
        likeCount = likes,
        commentCount = 0,
        repostCount = reposts,
        viewCount = 0,
        likedByMe = liked,
        repostedByMe = reposted,
        imageUuids = emptyList(),
        videoUuid = null,
        videoStatus = null,
    )

    @Test
    fun `mergeEngagementCount matches the RN cases`() {
        assertEquals(12847, mergeEngagementCount(12847, true, null, null))
        assertEquals(12847, mergeEngagementCount(12847, true, true, 1))
        assertEquals(1842, mergeEngagementCount(1842, true, true, 1))
        assertEquals(12848, mergeEngagementCount(12847, false, true, 12848))
        assertEquals(0, mergeEngagementCount(1, true, false, 0))
        assertEquals(11, mergeEngagementCount(10, false, true, null))
        assertEquals(9, mergeEngagementCount(10, true, false, null))
        assertEquals(0, mergeEngagementCount(0, true, false, null))
    }

    @Test
    fun `snapshotFor merges overrides with the feed source`() {
        val source = post(liked = true, likes = 10, reposted = false, reposts = 2)
        val initial = FeedEngagementState()
        assertEquals(FeedEngagementSnapshot(true, false, 10, 2), initial.snapshotFor(source))

        val caughtUp = initial.withOverride(
            source.postUuid,
            FeedEngagementSnapshot(liked = true, reposted = false, likesCount = 3, repostsCount = 2),
        )
        assertEquals(10, caughtUp.snapshotFor(source).likesCount)

        val diverged = initial.withOverride(
            source.postUuid,
            FeedEngagementSnapshot(liked = false, reposted = true, likesCount = 0, repostsCount = 3),
        )
        assertEquals(FeedEngagementSnapshot(false, true, 0, 3), diverged.snapshotFor(source))
    }

    @Test
    fun `beginLike toggles optimistically and applies the API result`() {
        val source = post(likes = 3, liked = false)
        val state = FeedEngagementState()
        val transition = state.beginLike(source)
        assertNotNull(transition)
        transition!!
        assertTrue(transition.nextLiked)
        val optimistic = transition.optimisticState
        assertEquals(FeedEngagementSnapshot(true, false, 4, 0), optimistic.snapshotFor(source))
        assertTrue(optimistic.isLikePending(source.postUuid))
        assertFalse(optimistic.isRepostPending(source.postUuid))

        val done = optimistic.completeLike(transition, FeedLikeMutation(liked = true, likesCount = 9))
        assertEquals(FeedEngagementSnapshot(true, false, 9, 0), done.snapshotFor(source))
        assertFalse(done.isPending(source.postUuid))
    }

    @Test
    fun `beginLike supports unlike and clamps counts at zero`() {
        val source = post(likes = 0, liked = true)
        val transition = FeedEngagementState().beginLike(source)!!
        assertFalse(transition.nextLiked)
        assertEquals(0, transition.optimisticState.snapshotFor(source).likesCount)
        val done = transition.optimisticState.completeLike(
            transition,
            FeedLikeMutation(liked = false, likesCount = 0),
        )
        assertEquals(FeedEngagementSnapshot(false, false, 0, 0), done.snapshotFor(source))
    }

    @Test
    fun `failed like rolls back to the before snapshot`() {
        val source = post(likes = 3, liked = false)
        val transition = FeedEngagementState().beginLike(source)!!
        val rolledBack = transition.optimisticState.completeLike(transition, null)
        assertEquals(FeedEngagementSnapshot(false, false, 3, 0), rolledBack.snapshotFor(source))
        assertFalse(rolledBack.isPending(source.postUuid))
    }

    @Test
    fun `pending post ignores another toggle until the first settles`() {
        val source = post(likes = 3, liked = false)
        val transition = FeedEngagementState().beginLike(source)!!
        val pending = transition.optimisticState
        assertNull(pending.beginLike(source))
        assertNull(pending.beginRepost(source))
        assertTrue(pending.isPending(source.postUuid))
        assertFalse(pending.isPending("other"))
    }

    @Test
    fun `fixture like keeps the optimistic snapshot without an API call`() {
        val source = post(likes = 3, liked = false)
        val transition = FeedEngagementState().beginLike(source)!!
        val done = transition.optimisticState.completeLikeFixture(transition)
        assertEquals(FeedEngagementSnapshot(true, false, 4, 0), done.snapshotFor(source))
        assertFalse(done.isLikePending(source.postUuid))
    }

    @Test
    fun `beginRepost toggles optimistically applies the result and rolls back`() {
        val source = post(reposts = 2, reposted = false)
        val transition = FeedEngagementState().beginRepost(source)!!
        assertTrue(transition.nextReposted)
        val optimistic = transition.optimisticState
        assertEquals(3, optimistic.snapshotFor(source).repostsCount)
        assertTrue(optimistic.isRepostPending(source.postUuid))
        val done = optimistic.completeRepost(
            transition,
            FeedRepostMutation(reposted = true, repostsCount = 7),
        )
        assertEquals(FeedEngagementSnapshot(false, true, 0, 7), done.snapshotFor(source))
        assertFalse(done.isPending(source.postUuid))

        val rollbackTransition = FeedEngagementState().beginRepost(source)!!
        val rolledBack = rollbackTransition.optimisticState.completeRepost(rollbackTransition, null)
        assertEquals(FeedEngagementSnapshot(false, false, 0, 2), rolledBack.snapshotFor(source))

        val fixture = FeedEngagementState().beginRepost(source)!!
        val fixtureDone = fixture.optimisticState.completeRepostFixture(fixture)
        assertEquals(FeedEngagementSnapshot(false, true, 0, 3), fixtureDone.snapshotFor(source))
        assertFalse(fixtureDone.isPending(source.postUuid))
    }

    @Test
    fun `postMoreMenuItems mirrors the RN menu composition`() {
        assertEquals(
            listOf(
                FeedPostMenuAction.SAVE,
                FeedPostMenuAction.SHARE,
                FeedPostMenuAction.EDIT,
                FeedPostMenuAction.DELETE,
            ),
            postMoreMenuItems(isOwnPost = true, canDeletePost = true),
        )
        assertEquals(
            listOf(
                FeedPostMenuAction.SAVE,
                FeedPostMenuAction.SHARE,
                FeedPostMenuAction.NOT_INTERESTED,
                FeedPostMenuAction.HIDE_AUTHOR,
                FeedPostMenuAction.REPORT,
            ),
            postMoreMenuItems(isOwnPost = false, canDeletePost = false),
        )
        assertEquals(
            listOf(
                FeedPostMenuAction.SAVE,
                FeedPostMenuAction.SHARE,
                FeedPostMenuAction.NOT_INTERESTED,
                FeedPostMenuAction.EDIT,
                FeedPostMenuAction.REPORT,
            ),
            postMoreMenuItems(isOwnPost = true, canDeletePost = false),
        )
        assertEquals(
            listOf(
                FeedPostMenuAction.SAVE,
                FeedPostMenuAction.SHARE,
                FeedPostMenuAction.DELETE,
            ),
            postMoreMenuItems(isOwnPost = false, canDeletePost = true),
        )
        assertTrue(FeedPostMenuAction.DELETE.danger)
        assertEquals("trash-outline", FeedPostMenuAction.DELETE.icon)
        assertEquals("bookmark-outline", FeedPostMenuAction.SAVE.icon)
        assertEquals("share-outline", FeedPostMenuAction.SHARE.icon)
        assertEquals("eye-off-outline", FeedPostMenuAction.NOT_INTERESTED.icon)
        assertEquals("person-remove-outline", FeedPostMenuAction.HIDE_AUTHOR.icon)
        assertEquals("create-outline", FeedPostMenuAction.EDIT.icon)
        assertEquals("flag-outline", FeedPostMenuAction.REPORT.icon)
        assertFalse(FeedPostMenuAction.SHARE.danger)
    }

    @Test
    fun `isOwnFeedPost matches by uuid then by handle`() {
        val source = post(username = "hellizart", authorUuid = "00000000-0000-4000-8000-000000000222")
        assertTrue(isOwnFeedPost(source, "00000000-0000-4000-8000-000000000222", null))
        assertTrue(isOwnFeedPost(source, "00000000-0000-4000-8000-000000000222".uppercase(), null))
        assertTrue(isOwnFeedPost(source, null, " @Hellizart "))
        assertTrue(isOwnFeedPost(source, "other", "@@hellizart"))
        assertFalse(isOwnFeedPost(source, "other", "effka"))
        assertFalse(isOwnFeedPost(source, null, null))
        assertFalse(isOwnFeedPost(source, "  ", "  "))
        assertTrue(feedHandlesEqual("@Effka", "effka"))
        assertFalse(feedHandlesEqual("effka", "hellizart"))
    }

    @Test
    fun `fixture viewer is hellizart on dataset B and unset elsewhere`() {
        assertEquals("hellizart", FeedFixture.viewerUsernameFor(FloraShellFixture.FeedAfterScrollMedia))
        assertEquals("hellizart", FeedFixture.viewerUsernameFor(FloraShellFixture.FeedLightbox))
        assertNull(FeedFixture.viewerUsernameFor(FloraShellFixture.Feed))
        assertNull(FeedFixture.viewerUsernameFor(FloraShellFixture.FeedScrolled))
        assertNull(FeedFixture.viewerUsernameFor(FloraShellFixture.FeedMenuSheet))
        assertNull(FeedFixture.viewerUsernameFor(FloraShellFixture.None))
    }

    @Test
    fun `clampFeedPostContent caps at the RN limit`() {
        assertEquals("", clampFeedPostContent(""))
        val exact = "a".repeat(MAX_POST_CONTENT_LENGTH)
        assertEquals(exact, clampFeedPostContent(exact))
        val over = exact + "bcd"
        assertEquals(exact, clampFeedPostContent(over))
        assertEquals(MAX_POST_CONTENT_LENGTH, clampFeedPostContent(over).length)
        assertEquals(5000, MAX_POST_CONTENT_LENGTH)
    }

    @Test
    fun `feedPostMenuAnchor places the panel below the trigger clamped to the grid`() {
        val anchor = feedPostMenuAnchor(
            triggerLeftPx = 300f,
            triggerTopPx = -21f,
            triggerWidthPx = 45f,
            triggerHeightPx = 45f,
            windowWidthPx = 360f,
            gridPx = 15f,
            gapPx = 38f,
        )
        assertEquals(62f, anchor.topPx, 0.001f)
        assertEquals(15f, anchor.rightPx, 0.001f)

        val centered = feedPostMenuAnchor(
            triggerLeftPx = 100f,
            triggerTopPx = 50f,
            triggerWidthPx = 45f,
            triggerHeightPx = 45f,
            windowWidthPx = 360f,
            gridPx = 15f,
            gapPx = 38f,
        )
        assertEquals(133f, centered.topPx, 0.001f)
        assertEquals(215f, centered.rightPx, 0.001f)

        val overflowing = feedPostMenuAnchor(
            triggerLeftPx = 320f,
            triggerTopPx = 0f,
            triggerWidthPx = 45f,
            triggerHeightPx = 45f,
            windowWidthPx = 360f,
            gridPx = 15f,
            gapPx = 38f,
        )
        assertEquals(15f, overflowing.rightPx, 0.001f)
    }

    @Test
    fun `parseLikeMutation reads camel and pascal fields with fallbacks`() {
        val camel = parseLikeMutation(Json.parseToJsonElement("""{"liked":true,"likesCount":7}"""))
        assertEquals(FeedLikeMutation(liked = true, likesCount = 7), camel)

        val pascal = parseLikeMutation(
            Json.parseToJsonElement("""{"Liked":true,"LikesCount":"9","LikeCount":9}"""),
        )
        assertEquals(FeedLikeMutation(liked = true, likesCount = 9), pascal)

        val singleCount = parseLikeMutation(Json.parseToJsonElement("""{"liked":false,"likeCount":4}"""))
        assertEquals(FeedLikeMutation(liked = false, likesCount = 4), singleCount)

        val empty = parseLikeMutation(Json.parseToJsonElement("{}"))
        assertEquals(FeedLikeMutation(liked = false, likesCount = 0), empty)
        assertEquals(FeedLikeMutation(liked = false, likesCount = 0), parseLikeMutation(null))
        assertEquals(FeedLikeMutation(liked = false, likesCount = 0), parseLikeMutation(Json.parseToJsonElement("[]")))
    }

    @Test
    fun `parseRepostMutation reads all flag and count aliases`() {
        val camel = parseRepostMutation(Json.parseToJsonElement("""{"reposted":true,"repostsCount":3}"""))
        assertEquals(FeedRepostMutation(reposted = true, repostsCount = 3), camel)

        val alias = parseRepostMutation(
            Json.parseToJsonElement("""{"repostedByMe":true,"repostCount":2}"""),
        )
        assertEquals(FeedRepostMutation(reposted = true, repostsCount = 2), alias)

        val pascal = parseRepostMutation(
            Json.parseToJsonElement("""{"RepostedByMe":false,"RepostsCount":12}"""),
        )
        assertEquals(FeedRepostMutation(reposted = false, repostsCount = 12), pascal)

        assertEquals(FeedRepostMutation(false, 0), parseRepostMutation(null))
        assertEquals(FeedRepostMutation(false, 0), parseRepostMutation(Json.parseToJsonElement(""""x"""")))
    }

    @Test
    fun `parseUpdatedPost reads content media and video variants`() {
        val flat = parseUpdatedPost(
            Json.parseToJsonElement(
                """
                {
                  "postUuid": "p1",
                  "content": "edited",
                  "createdAt": "2025-11-16T12:00:00Z",
                  "imageUuids": ["img1", 7, " ", "img2"],
                  "videoUuid": "vid1",
                  "videoStatus": "ready"
                }
                """.trimIndent(),
            ),
        )!!
        assertEquals("p1", flat.postUuid)
        assertEquals("edited", flat.content)
        assertEquals("2025-11-16T12:00:00Z", flat.createdAt)
        assertEquals(listOf("img1", "img2"), flat.imageUuids)
        assertEquals("vid1", flat.videoUuid)
        assertEquals("ready", flat.videoStatus)

        val nested = parseUpdatedPost(
            Json.parseToJsonElement(
                """
                {
                  "PostUuid": "p2",
                  "Content": "pascal",
                  "ImageUuids": ["i1"],
                  "Video": {"VideoUuid": "vid2", "Status": "processing"}
                }
                """.trimIndent(),
            ),
        )!!
        assertEquals("p2", nested.postUuid)
        assertEquals("pascal", nested.content)
        assertEquals("", nested.createdAt)
        assertEquals(listOf("i1"), nested.imageUuids)
        assertEquals("vid2", nested.videoUuid)
        assertEquals("processing", nested.videoStatus)

        val sparse = parseUpdatedPost(Json.parseToJsonElement("""{"postUuid":"p3"}"""))!!
        assertEquals("", sparse.content)
        assertTrue(sparse.imageUuids.isEmpty())
        assertNull(sparse.videoUuid)
        assertNull(sparse.videoStatus)

        assertNull(parseUpdatedPost(Json.parseToJsonElement("""{"content":"no id"}""")))
        assertNull(parseUpdatedPost(Json.parseToJsonElement("""{"postUuid":""}""")))
        assertNull(parseUpdatedPost(null))
    }

    @Test
    fun `interaction strings are part of the generated catalog`() {
        for (key in listOf(
            "mobile.feed.post_more.edit",
            "mobile.feed.post_more.menu_close",
            "mobile.feed.post_more.report",
            "mobile.feed.delete.error_title",
            "mobile.feed.delete.error_body",
            "mobile.feed.edit.save_error",
        )) {
            assertTrue(key, key in FloraI18nKeys.ALL_KEYS)
        }
        assertEquals(1086, FloraI18nKeys.ALL_KEYS.size)
    }
}
