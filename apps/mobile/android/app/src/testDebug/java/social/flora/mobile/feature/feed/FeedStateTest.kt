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

class FeedStateTest {

    private fun post(
        uuid: String,
        text: String = "text",
        username: String = "flora",
        displayName: String = "Flora",
        comments: Int = 0,
    ): FeedPost = FeedPost(
        postUuid = uuid,
        authorUserUuid = "u-$uuid",
        authorUsername = username,
        authorDisplayName = displayName,
        authorAvatarUuid = null,
        authorAccountBlocked = false,
        communityUuid = null,
        communityName = null,
        communitySlug = null,
        communityAvatarUuid = null,
        text = text,
        createdAt = "2025-11-16T12:00:00Z",
        likeCount = 0,
        commentCount = comments,
        repostCount = 0,
        viewCount = 0,
        likedByMe = false,
        repostedByMe = false,
        imageUuids = emptyList(),
        videoUuid = null,
        videoStatus = null,
    )

    @Test
    fun `parsePostCommentsList reads nested replies and pascal fields`() {
        val list = parsePostCommentsList(
            Json.parseToJsonElement(
                """
                [
                  {
                    "commentUuid": "c1",
                    "authorUsername": "alice",
                    "authorDisplayName": "Alice",
                    "authorUserUuid": "u1",
                    "content": "note",
                    "createdAt": "2026-08-18T12:00:00.000Z",
                    "likesCount": 2,
                    "liked": true,
                    "repliesCount": 1,
                    "replies": [
                      {
                        "commentUuid": "c2",
                        "AuthorUsername": "bob",
                        "AuthorDisplayName": "",
                        "Content": "reply",
                        "LikesCount": "3",
                        "Liked": true,
                        "Replies": []
                      }
                    ]
                  },
                  {"commentUuid": ""},
                  7
                ]
                """.trimIndent(),
            ),
        )
        assertEquals(1, list.size)
        val first = list[0]
        assertEquals("c1", first.commentUuid)
        assertEquals("alice", first.authorUsername)
        assertEquals("Alice", first.authorDisplayName)
        assertEquals("u1", first.authorUserUuid)
        assertEquals("note", first.content)
        assertEquals(2, first.likesCount)
        assertTrue(first.liked)
        assertEquals(1, first.repliesCount)
        assertFalse(first.authorAccountBlocked)
        assertEquals(1, first.replies.size)
        val reply = first.replies[0]
        assertEquals("c2", reply.commentUuid)
        assertEquals("bob", reply.authorUsername)
        assertEquals("reply", reply.content)
        assertEquals(3, reply.likesCount)
        assertTrue(reply.liked)
        assertTrue(reply.replies.isEmpty())
    }

    @Test
    fun `parsePostComment handles add response defaults and text fallback`() {
        val created = parsePostComment(
            Json.parseToJsonElement(
                """
                {
                  "commentUuid": "c3",
                  "authorUsername": "flora",
                  "authorDisplayName": "Flora",
                  "authorAvatarUuid": "",
                  "authorAccountBlocked": true,
                  "text": "created",
                  "createdAt": "2026-08-18T12:00:00Z",
                  "likeCount": 4
                }
                """.trimIndent(),
            ),
        )!!
        assertEquals("c3", created.commentUuid)
        assertEquals("created", created.content)
        assertNull(created.authorAvatarUuid)
        assertNull(created.authorUserUuid)
        assertTrue(created.authorAccountBlocked)
        assertEquals(4, created.likesCount)
        assertFalse(created.liked)
        assertEquals(0, created.repliesCount)
        assertTrue(created.replies.isEmpty())

        assertNull(parsePostComment(null))
        assertNull(parsePostComment(Json.parseToJsonElement("{}")))
        assertTrue(parsePostCommentsList(Json.parseToJsonElement("""{"items":[]}""")).isEmpty())
    }

    @Test
    fun `parseFeedHasNew reads camel and pascal flags`() {
        assertTrue(parseFeedHasNew(Json.parseToJsonElement("""{"hasNew":true}""")))
        assertTrue(parseFeedHasNew(Json.parseToJsonElement("""{"HasNew":true}""")))
        assertFalse(parseFeedHasNew(Json.parseToJsonElement("""{"hasNew":false}""")))
        assertFalse(parseFeedHasNew(Json.parseToJsonElement("""{}""")))
        assertFalse(parseFeedHasNew(Json.parseToJsonElement("""[]""")))
        assertFalse(parseFeedHasNew(null))
    }

    @Test
    fun `applyFeedPage and appendFeedPage manage cursor and dedup`() {
        val first = post("p1")
        val second = post("p2")
        val loaded = applyFeedPage(
            FeedPage(
                items = listOf(first, first),
                nextCursor = "cursor-1",
                hasMore = true,
                generatedAt = "2026-12-25T10:00:00Z",
            ),
        )
        assertEquals(listOf("p1"), loaded.items.map { it.postUuid })
        assertFalse(loaded.loading)
        assertFalse(loaded.error)
        assertEquals("cursor-1", loaded.nextCursor)
        assertTrue(loaded.hasMore)
        assertEquals("2026-12-25T10:00:00Z", loaded.generatedAt)
        assertTrue(loaded.canLoadMore())

        val started = loaded.startLoadMore()
        assertTrue(started.loadingMore)
        // Guard: a second request while one is in flight is a no-op.
        assertEquals(started, started.startLoadMore())

        val appended = appendFeedPage(
            started,
            FeedPage(items = listOf(first, second, second), nextCursor = "cursor-2", hasMore = true),
        )
        assertEquals(listOf("p1", "p2"), appended.items.map { it.postUuid })
        assertEquals("cursor-2", appended.nextCursor)
        assertTrue(appended.hasMore)
        assertFalse(appended.loadingMore)
        assertEquals("2026-12-25T10:00:00Z", appended.generatedAt)

        val lastPage = appendFeedPage(
            appended,
            FeedPage(items = listOf(post("p3")), nextCursor = null, hasMore = false),
        )
        assertEquals(listOf("p1", "p2", "p3"), lastPage.items.map { it.postUuid })
        assertNull(lastPage.nextCursor)
        assertFalse(lastPage.hasMore)
        assertFalse(lastPage.canLoadMore())
    }

    @Test
    fun `startLoadMore guards loading refreshing and missing cursor`() {
        val base = FeedListState(items = listOf(post("p1")), loading = false, nextCursor = "c1", hasMore = true)
        assertTrue(base.startLoadMore().loadingMore)
        val loading = base.copy(loading = true)
        assertEquals(loading, loading.startLoadMore())
        val noCursor = base.copy(nextCursor = null)
        assertEquals(noCursor, noCursor.startLoadMore())
        val refreshing = base.copy(refreshing = true)
        assertEquals(refreshing, refreshing.startLoadMore())
        val loadingMore = base.copy(loadingMore = true)
        assertEquals(loadingMore, loadingMore.startLoadMore())
    }

    @Test
    fun `failLoadMore clears the flag and keeps items`() {
        val loaded = FeedListState(
            items = listOf(post("p1")),
            loading = false,
            nextCursor = "c1",
            hasMore = true,
            loadingMore = true,
        )
        val failed = loaded.failLoadMore()
        assertFalse(failed.loadingMore)
        assertEquals(loaded.items, failed.items)
        assertEquals("c1", failed.nextCursor)
        assertTrue(failed.hasMore)
    }

    @Test
    fun `beginRefresh applyRefresh and failRefresh replace or keep items`() {
        val loaded = FeedListState(
            items = listOf(post("p1"), post("p2")),
            loading = false,
            nextCursor = "c1",
            hasMore = true,
            generatedAt = "2026-12-25T09:00:00Z",
        )
        val refreshing = loaded.beginRefresh()
        assertTrue(refreshing.refreshing)
        assertEquals(2, refreshing.items.size)
        assertEquals(refreshing, refreshing.beginRefresh())

        val fresh = refreshing.applyRefresh(
            FeedPage(
                items = listOf(post("p9")),
                nextCursor = "c2",
                generatedAt = "2026-12-25T10:00:00Z",
            ),
        )
        assertEquals(listOf("p9"), fresh.items.map { it.postUuid })
        assertEquals("c2", fresh.nextCursor)
        assertEquals("2026-12-25T10:00:00Z", fresh.generatedAt)
        assertFalse(fresh.refreshing)
        assertFalse(fresh.error)
        assertFalse(fresh.loadingMore)

        val failed = refreshing.failRefresh()
        assertFalse(failed.refreshing)
        assertEquals(listOf("p1", "p2"), failed.items.map { it.postUuid })
        assertEquals("c1", failed.nextCursor)
        assertEquals("2026-12-25T09:00:00Z", failed.generatedAt)
    }

    @Test
    fun `shouldLoadMore triggers within the three post tail threshold`() {
        assertFalse(shouldLoadMore(visibleLastIndex = -1, itemCount = 5, hasNext = true))
        assertFalse(shouldLoadMore(visibleLastIndex = 1, itemCount = 5, hasNext = true))
        assertTrue(shouldLoadMore(visibleLastIndex = 2, itemCount = 5, hasNext = true))
        assertTrue(shouldLoadMore(visibleLastIndex = 4, itemCount = 5, hasNext = true))
        assertFalse(shouldLoadMore(visibleLastIndex = 4, itemCount = 5, hasNext = false))
        assertFalse(shouldLoadMore(visibleLastIndex = 0, itemCount = 0, hasNext = true))
        assertTrue(shouldLoadMore(visibleLastIndex = 0, itemCount = 2, hasNext = true))
    }

    @Test
    fun `shouldShowNewPostsBanner mirrors the RN recommendations guard`() {
        assertTrue(
            shouldShowNewPostsBanner(
                kind = FeedKind.RECOMMENDATIONS,
                hasSearch = false,
                hasNew = true,
            ),
        )
        assertFalse(
            shouldShowNewPostsBanner(
                kind = FeedKind.RECOMMENDATIONS,
                hasSearch = true,
                hasNew = true,
            ),
        )
        assertFalse(
            shouldShowNewPostsBanner(
                kind = FeedKind.RECOMMENDATIONS,
                hasSearch = false,
                hasNew = false,
            ),
        )
        assertFalse(
            shouldShowNewPostsBanner(
                kind = FeedKind.SUBSCRIPTIONS,
                hasSearch = false,
                hasNew = true,
            ),
        )
    }

    @Test
    fun `bumpCommentCount increments only the target post`() {
        val posts = listOf(post("p1", comments = 2), post("p2", comments = 0))
        val updated = bumpCommentCount(posts, "p1")
        assertEquals(3, updated[0].commentCount)
        assertEquals(0, updated[1].commentCount)
        assertEquals(posts, bumpCommentCount(posts, "missing"))
    }

    @Test
    fun `search state transitions and fixture filter are deterministic`() {
        assertFalse(hasSearchQuery("   "))
        assertTrue(hasSearchQuery("  Nya "))
        val loading = beginSearch(" Nya ")
        assertEquals("Nya", loading.query)
        assertTrue(loading.loading)
        assertFalse(searchEmpty(loading))

        val found = applySearchResult("Nya", listOf(post("p1")))
        assertEquals("Nya", found.query)
        assertFalse(found.loading)
        assertFalse(found.error)
        assertFalse(searchEmpty(found))

        val empty = applySearchResult("Nya", emptyList())
        assertTrue(searchEmpty(empty))
        assertFalse(empty.error)

        val failed = applySearchResult("Nya", null)
        assertTrue(failed.error)
        assertFalse(failed.loading)
        assertFalse(searchEmpty(failed))

        val dataset = FeedFixture.list(FeedKind.RECOMMENDATIONS, FloraShellFixture.FeedAfterScrollMedia)
        val nya = filterFeedPosts(dataset, "nYa")
        assertEquals(listOf("hellizart"), nya.map { it.authorUsername })
        val effa = filterFeedPosts(dataset, "ЭФА")
        assertEquals(listOf("effka"), effa.map { it.authorUsername })
        assertEquals(dataset, filterFeedPosts(dataset, "   "))
    }

    @Test
    fun `clampCommentContent trims caps at 1000 and submit rejects empty or too long`() {
        assertEquals("hi", clampCommentContent("  hi  "))
        val exact = "a".repeat(MAX_COMMENT_LENGTH)
        assertEquals(exact, clampCommentContent(exact))
        assertEquals(exact, clampCommentContent("  $exact  "))
        val over = "a".repeat(MAX_COMMENT_LENGTH + 5)
        assertEquals(MAX_COMMENT_LENGTH, clampCommentContent(over).length)
        assertEquals(1000, MAX_COMMENT_LENGTH)

        assertNull(submitCommentText(""))
        assertNull(submitCommentText("   \n "))
        assertNull(submitCommentText("a".repeat(MAX_COMMENT_LENGTH + 1)))
        assertEquals("hello", submitCommentText("  hello "))
        assertEquals(exact, submitCommentText(" $exact "))
    }

    @Test
    fun `formatCommentRelativeTime follows the RN thresholds and keeps the month dot`() {
        val base = parseFeedIsoMillis("2026-12-05T12:00:00Z")!!
        assertEquals("", formatCommentRelativeTime("", base))
        assertEquals("", formatCommentRelativeTime("garbage", base))
        assertEquals("сейчас", formatCommentRelativeTime("2026-12-05T12:00:00Z", base + 59_000L))
        assertEquals("сейчас", formatCommentRelativeTime("2026-12-05T12:00:00Z", base - 10_000L))
        assertEquals("1 мин", formatCommentRelativeTime("2026-12-05T12:00:00Z", base + 60_000L))
        assertEquals("59 мин", formatCommentRelativeTime("2026-12-05T12:00:00Z", base + 59 * 60_000L))
        assertEquals("1 ч", formatCommentRelativeTime("2026-12-05T12:00:00Z", base + 60 * 60_000L))
        assertEquals("23 ч", formatCommentRelativeTime("2026-12-05T12:00:00Z", base + 23 * 3_600_000L))
        assertEquals("1 д", formatCommentRelativeTime("2026-12-05T12:00:00Z", base + 24 * 3_600_000L))
        assertEquals("6 д", formatCommentRelativeTime("2026-12-05T12:00:00Z", base + 6 * 86_400_000L))
        assertEquals("05 дек.", formatCommentRelativeTime("2026-12-05T12:00:00Z", base + 7 * 86_400_000L))
    }

    @Test
    fun `buildFixtureFeedComment fills viewer fallback and deterministic fields`() {
        val anonymous = buildFixtureFeedComment(
            postUuid = "p1",
            content = "hello",
            nowMs = 1_766_000_000_000L,
            viewerUsername = null,
            ordinal = 1,
        )
        assertEquals("fixture-comment-p1-1", anonymous.commentUuid)
        assertEquals("flora", anonymous.authorUsername)
        assertEquals("Флора", anonymous.authorDisplayName)
        assertEquals("hello", anonymous.content)
        assertNotNull(parseFeedIsoMillis(anonymous.createdAt))
        assertEquals(0, anonymous.likesCount)
        assertFalse(anonymous.liked)
        assertTrue(anonymous.replies.isEmpty())

        val viewer = buildFixtureFeedComment(
            postUuid = "p2",
            content = "reply",
            nowMs = 1_766_000_000_000L,
            viewerUsername = "hellizart",
            ordinal = 2,
        )
        assertEquals("fixture-comment-p2-2", viewer.commentUuid)
        assertEquals("hellizart", viewer.authorUsername)
        assertEquals("Hellizart", viewer.authorDisplayName)
    }

    @Test
    fun `wave 9b2 strings are part of the generated catalog`() {
        for (key in listOf(
            "mobile.feed.comments.load_error",
            "mobile.feed.comments.submit_error",
            "mobile.feed.search_clear",
            "mobile.feed.search_placeholder",
            "mobile.shell.new_posts",
        )) {
            assertTrue(key, key in FloraI18nKeys.ALL_KEYS)
        }
        assertEquals(1086, FloraI18nKeys.ALL_KEYS.size)
    }
}
