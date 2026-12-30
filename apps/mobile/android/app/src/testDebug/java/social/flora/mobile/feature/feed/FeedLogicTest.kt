package social.flora.mobile.feature.feed

import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.i18n.FloraI18nKeys
import social.flora.mobile.shell.FloraShellFixture

class FeedLogicTest {

    @Test
    fun `parseFeedPage reads items wrappers pascal fields and media ids`() {
        val raw = Json.parseToJsonElement(
            """
            {
              "items": [
                {
                  "postUuid": "p1",
                  "authorUserUuid": "u1",
                  "authorUsername": "florastudio",
                  "authorDisplayName": "Flora Studio",
                  "authorAvatarUuid": "av1",
                  "authorAccountBlocked": true,
                  "communityUuid": "c1",
                  "communityName": "Flora Studio",
                  "communitySlug": "flora-studio",
                  "communityAvatarUuid": "cav1",
                  "content": "hello",
                  "createdAt": "2025-11-01T12:00:00Z",
                  "likesCount": 12,
                  "commentsCount": "3",
                  "repostsCount": 2,
                  "viewsCount": 40,
                  "liked": true,
                  "reposted": true,
                  "imageUuids": ["img1", 7, "img2"],
                  "videoUuid": "vid1",
                  "videoStatus": "ready"
                },
                {"text": "missing uuid"},
                {
                  "PostUuid": "p2",
                  "AuthorUsername": "alice",
                  "Content": "pascal",
                  "LikesCount": 5.9,
                  "LikedByMe": true,
                  "ImageUuids": ["i1"]
                }
              ],
              "nextCursor": "cursor-1",
              "hasMore": true,
              "generatedAt": "2025-11-16T12:00:00Z",
              "expiresAt": "2025-11-16T13:00:00Z"
            }
            """.trimIndent(),
        )
        val page = parseFeedPage(raw)
        assertEquals(2, page.items.size)
        assertEquals("cursor-1", page.nextCursor)
        assertTrue(page.hasMore)
        assertEquals("2025-11-16T12:00:00Z", page.generatedAt)
        assertEquals("2025-11-16T13:00:00Z", page.expiresAt)

        val post = page.items[0]
        assertEquals("p1", post.postUuid)
        assertEquals("u1", post.authorUserUuid)
        assertEquals("florastudio", post.authorUsername)
        assertEquals("Flora Studio", post.authorDisplayName)
        assertEquals("av1", post.authorAvatarUuid)
        assertTrue(post.authorAccountBlocked)
        assertEquals("c1", post.communityUuid)
        assertEquals("Flora Studio", post.communityName)
        assertEquals("flora-studio", post.communitySlug)
        assertEquals("cav1", post.communityAvatarUuid)
        assertEquals("hello", post.text)
        assertEquals("2025-11-01T12:00:00Z", post.createdAt)
        assertEquals(12, post.likeCount)
        assertEquals(3, post.commentCount)
        assertEquals(2, post.repostCount)
        assertEquals(40, post.viewCount)
        assertTrue(post.likedByMe)
        assertTrue(post.repostedByMe)
        assertEquals(listOf("img1", "img2"), post.imageUuids)
        assertEquals("vid1", post.videoUuid)
        assertEquals("ready", post.videoStatus)

        val pascal = page.items[1]
        assertEquals("p2", pascal.postUuid)
        assertEquals("alice", pascal.authorUsername)
        assertEquals("pascal", pascal.text)
        assertEquals(5, pascal.likeCount)
        assertTrue(pascal.likedByMe)
        assertEquals(listOf("i1"), pascal.imageUuids)
        assertNull(pascal.authorAvatarUuid)
        assertFalse(pascal.authorAccountBlocked)
    }

    @Test
    fun `parseFeedPage handles pascal wrapper communityId and invalid bodies`() {
        val pascalWrapped = parseFeedPage(
            Json.parseToJsonElement(
                """{"Items":[{"postUuid":"p3","CommunityId":"cid","Text":"t","LikeCount":2}]}""",
            ),
        )
        assertEquals(1, pascalWrapped.items.size)
        assertEquals("cid", pascalWrapped.items[0].communityUuid)
        assertEquals("t", pascalWrapped.items[0].text)
        assertEquals(2, pascalWrapped.items[0].likeCount)
        assertFalse(pascalWrapped.hasMore)
        assertNull(pascalWrapped.nextCursor)

        val empty = parseFeedPage(null)
        assertTrue(empty.items.isEmpty())
        assertFalse(empty.hasMore)
        assertTrue(parseFeedPage(Json.parseToJsonElement("\"text\"")).items.isEmpty())
        assertTrue(parseFeedPage(Json.parseToJsonElement("[1,2]")).items.isEmpty())
    }

    @Test
    fun `parseFeedPostsList accepts only a bare array`() {
        val array = parseFeedPostsList(
            Json.parseToJsonElement("""[{"postUuid":"a"},{"postUuid":"b","Text":"two"},{"Text":"x"}]"""),
        )
        assertEquals(listOf("a", "b"), array.map { it.postUuid })
        assertEquals("two", array[1].text)
        assertTrue(
            parseFeedPostsList(Json.parseToJsonElement("""{"items":[{"postUuid":"a"}]}""")).isEmpty(),
        )
        assertTrue(parseFeedPostsList(null).isEmpty())
    }

    @Test
    fun `formatCompactCount matches the RN integer buckets`() {
        assertEquals("0", formatCompactCount(0))
        assertEquals("0", formatCompactCount(-5))
        assertEquals("999", formatCompactCount(999))
        assertEquals("1к", formatCompactCount(1000))
        assertEquals("3к", formatCompactCount(3921))
        assertEquals("12к", formatCompactCount(12847))
        assertEquals("999к", formatCompactCount(999_999))
        assertEquals("1м", formatCompactCount(1_000_000))
        assertEquals("12м", formatCompactCount(12_999_999))
    }

    @Test
    fun `formatFeedTime follows the RN thresholds and strips the month dot`() {
        val now = parseFeedIsoMillis("2026-12-25T12:00:00Z")!!
        assertEquals("сейчас", formatFeedTime("2026-12-25T11:59:30Z", now))
        assertEquals("5 мин", formatFeedTime("2026-12-25T11:55:00Z", now))
        assertEquals("2 ч", formatFeedTime("2026-12-25T10:00:00Z", now))
        assertEquals("3 д", formatFeedTime("2026-12-22T12:00:00Z", now))
        assertEquals("16 нояб", formatFeedTime("2025-11-16T12:00:00Z", now))
        assertEquals("01 нояб", formatFeedTime("2025-11-01T12:00:00Z", now))
        assertEquals("", formatFeedTime("garbage", now))
        assertEquals("", formatFeedTime("", now))
    }

    @Test
    fun `parseFeedIsoMillis accepts utc offsets and millis and rejects garbage`() {
        val utc = parseFeedIsoMillis("2025-11-16T12:00:00Z")
        assertEquals(utc, parseFeedIsoMillis("2025-11-16T15:00:00+03:00"))
        assertEquals(utc, parseFeedIsoMillis("2025-11-16T12:00:00.000Z"))
        assertNull(parseFeedIsoMillis(""))
        assertNull(parseFeedIsoMillis("not-a-date"))
    }

    @Test
    fun `truncatePostText cuts on the RN collapsed line budget and word boundary`() {
        val lines = listOf(
            "Trellis v0.2.1-alpha  – \n",
            "–  Новый релиз нашего ",
            "графического движка в ",
            "экосистеме Flora 🌿\n",
            "\n",
            "Что нового в свежем альфа ",
            "релизе?\n",
            "Подробности\n",
            "Собрали список изменений и ",
            "исправлений в этом выпуске.",
        )
        val lineEnds = buildList {
            var offset = 0
            for (line in lines) {
                offset += line.length
                add(offset)
            }
        }
        assertEquals(FeedFixture.StudioPostText, lines.joinToString(""))
        assertEquals(
            FeedFixture.StudioPostBaselineText,
            truncatePostText(FeedFixture.StudioPostText, lineEnds, 8),
        )

        assertEquals("one two...", truncatePostText("one two three four five", listOf(8, 14, 19), 2))
        assertNull(truncatePostText("one two three", listOf(8, 13), 2))
        assertNull(truncatePostText("one two three", listOf(8, 13, 20), 3))
        assertNull(truncatePostText("one", listOf(3), 0))
    }

    @Test
    fun `trimTrailingEmptyPostLines drops trailing blank lines`() {
        assertEquals("a\nb", trimTrailingEmptyPostLines("a\nb\n\n  \n"))
        assertEquals("a\nb", trimTrailingEmptyPostLines("a\nb"))
        assertEquals("", trimTrailingEmptyPostLines("\n\n"))
    }

    @Test
    fun `fixture mirrors the RN baseline posts and scroll calibration`() {
        for (kind in FeedKind.entries) {
            val posts = FeedFixture.list(kind)
            assertEquals(3, posts.size)
            assertEquals(
                listOf("Flora", "Flora Studio", "Aesthetics"),
                posts.map { it.communityName },
            )
        }
        val posts = FeedFixture.list(FeedKind.RECOMMENDATIONS)
        val top = posts[0]
        assertEquals(listOf("00000000-0000-4000-8000-000000000301"), top.imageUuids)
        assertTrue(top.likedByMe)
        assertEquals(2, top.likeCount)
        assertEquals("2025-11-16T12:00:00Z", top.createdAt)
        assertEquals("", top.text)

        val studio = posts[1]
        assertEquals(FeedFixture.StudioPostText, studio.text)
        assertTrue(studio.imageUuids.isEmpty())
        assertEquals(1, studio.likeCount)
        assertFalse(studio.likedByMe)
        assertEquals("2025-11-01T12:00:00Z", studio.createdAt)

        val aesthetics = posts[2]
        assertEquals(FeedFixture.AestheticsPostText, aesthetics.text)
        assertEquals(1, aesthetics.imageUuids.size)

        assertEquals(192f, FeedFixture.initialScrollOffsetDp(FloraShellFixture.Feed)!!, 0.001f)
        assertEquals(
            307.6667f,
            FeedFixture.initialScrollOffsetDp(FloraShellFixture.FeedScrolled)!!,
            0.001f,
        )
        assertNull(FeedFixture.initialScrollOffsetDp(FloraShellFixture.None))
        assertNull(FeedFixture.initialScrollOffsetDp(FloraShellFixture.People))
    }

    @Test
    fun `menu sheet fixture mirrors the RN baseline list and offsets`() {
        for (kind in FeedKind.entries) {
            val posts = FeedFixture.list(kind, FloraShellFixture.FeedMenuSheet)
            assertEquals(3, posts.size)
            assertEquals(listOf(null, null, null), posts.map { it.communityName })
            assertEquals(listOf("reader", "effka", "void"), posts.map { it.authorUsername })
            assertEquals(listOf("Читатель", "Эфа", "Void"), posts.map { it.authorDisplayName })
        }
        val posts = FeedFixture.list(FeedKind.RECOMMENDATIONS, FloraShellFixture.FeedMenuSheet)
        assertEquals(
            listOf("2025-08-14T12:00:00Z", "2025-08-08T12:00:00Z", "2025-08-05T12:00:00Z"),
            posts.map { it.createdAt },
        )
        assertEquals(listOf(1, 1, 0), posts.map { it.likeCount })
        assertEquals(listOf(0, 0, 0), posts.map { it.commentCount })
        assertEquals(listOf(0, 0, 0), posts.map { it.repostCount })
        assertFalse(posts[0].likedByMe)
        assertTrue(posts[1].likedByMe)
        assertTrue(posts[0].imageUuids.isEmpty())
        assertTrue(posts[1].imageUuids.isEmpty())
        assertEquals(1, posts[2].imageUuids.size)
        assertEquals(FeedFixture.MenuSheetPrevPostText, posts[0].text)
        assertEquals(FeedFixture.MenuSheetEffaPostText, posts[1].text)
        assertEquals(FeedFixture.MenuSheetVoidPostText, posts[2].text)
        assertEquals(
            "«И, заглушая в своей душе отчаяние песнями, развратом и водкой, побредут " +
                "оторванные от мирного труда, от своих жен, матерей, детей  –  люди, сотни " +
                "тысяч простых, добрых людей с орудиями убийства в руках туда, куда их " +
                "погонят. Будут...",
            FeedFixture.MenuSheetEffaPostPreview,
        )
        assertEquals(
            "Очень любопытный проект. Впечатляет!\n\nХотел для своих родных...",
            FeedFixture.MenuSheetVoidPostPreview,
        )
        val effaLineEnds = explicitLineEnds(FeedFixture.MenuSheetEffaPostText)
        assertEquals(
            FeedFixture.MenuSheetEffaPostPreview,
            truncatePostText(FeedFixture.MenuSheetEffaPostText, effaLineEnds, 8)!!
                .replace("\n", " "),
        )
        val voidLineEnds = explicitLineEnds(FeedFixture.MenuSheetVoidPostText)
        assertEquals(
            FeedFixture.MenuSheetVoidPostPreview,
            truncatePostText(FeedFixture.MenuSheetVoidPostText, voidLineEnds, 4)!!
                .replaceFirst("\n", " "),
        )
        assertEquals("Эфа", FeedFixture.MenuSheetAccountName)
        assertEquals("@effka", FeedFixture.MenuSheetAccountHandle)
        assertEquals(1257, FeedFixture.MenuSheetCardHeightPx)
        assertEquals(1046, FeedFixture.MenuSheetScrollOffsetPx)
        assertEquals(
            348.6667f,
            FeedFixture.initialScrollOffsetDp(FloraShellFixture.FeedMenuSheet)!!,
            0.001f,
        )
    }

    @Test
    fun `dataset B mirrors the after scroll media and lightbox baselines`() {
        for (fixture in listOf(FloraShellFixture.FeedAfterScrollMedia, FloraShellFixture.FeedLightbox)) {
            for (kind in FeedKind.entries) {
                val posts = FeedFixture.list(kind, fixture)
                assertEquals(2, posts.size)
                assertEquals(listOf("effka", "hellizart"), posts.map { it.authorUsername })
                assertEquals(listOf("Эфа", "Hellizart"), posts.map { it.authorDisplayName })
                assertEquals(listOf(null, null), posts.map { it.communityName })
            }
            val posts = FeedFixture.list(FeedKind.RECOMMENDATIONS, fixture)
            val effa = posts[0]
            assertEquals(FeedFixture.AfterScrollMediaEffaPostUuid, effa.postUuid)
            assertEquals(FeedFixture.AfterScrollMediaEffaPostText, effa.text)
            assertEquals("2025-10-10T12:00:00Z", effa.createdAt)
            assertEquals(1, effa.imageUuids.size)
            assertEquals(0, effa.likeCount)
            assertEquals(0, effa.commentCount)
            assertEquals(0, effa.repostCount)
            assertFalse(effa.likedByMe)
            assertEquals(0.75f, FeedFixture.imageRatioFor(effa.postUuid)!!, 0.0001f)
            assertEquals(134, FeedFixture.AfterScrollMediaScrollOffsetPx)
            assertEquals(44.6667f, FeedFixture.initialScrollOffsetDp(fixture)!!, 0.001f)

            val hellizart = posts[1]
            assertEquals("Nya", hellizart.text)
            assertEquals(2, hellizart.imageUuids.size)
            assertEquals("2025-10-09T12:00:00Z", hellizart.createdAt)
            assertEquals(0, hellizart.likeCount)
            assertNull(FeedFixture.imageRatioFor(hellizart.postUuid))
        }
        assertNull(FeedFixture.imageRatioFor("00000000-0000-4000-8000-000000000101"))
    }

    @Test
    fun `dataset B effa text collapses to the four-line preview with NBSP`() {
        val lineEnds = explicitLineEnds(FeedFixture.AfterScrollMediaEffaPostText)
        val collapsed = truncatePostText(FeedFixture.AfterScrollMediaEffaPostText, lineEnds, 4)!!
        // The pinned soft wrap before «живого» renders as lines 3→4, matching
        // the RN high-quality break of the baseline text node.
        assertEquals(
            FeedFixture.AfterScrollMediaEffaPostPreview,
            collapsed.replace("реакция\nживого", "реакция живого"),
        )
        assertTrue(collapsed.contains("\u00A0"))
        assertTrue(collapsed.endsWith("мертвое,..."))
        assertTrue(FeedFixture.AfterScrollMediaEffaPostPreview.contains("\u00A0 \u2013\u00A0"))
        assertNull(truncatePostText("Nya", listOf(3), 4))
    }

    @Test
    fun `media geometry follows RN computeSingleImageSize and collage width`() {
        val portrait = feedSingleImageSizeDp(260f, 0.75f, 3f)
        assertEquals(260f, portrait.widthDp, 0.001f)
        assertEquals(1040f / 3f, portrait.heightDp, 0.001f)
        val square = feedSingleImageSizeDp(260f, null, 3f)
        assertEquals(260f, square.widthDp, 0.001f)
        assertEquals(260f, square.heightDp, 0.001f)
        val narrow = feedSingleImageSizeDp(260f, 0.5f, 3f)
        assertEquals(165f, narrow.widthDp, 0.001f)
        assertEquals(330f, narrow.heightDp, 0.001f)
        val wide = feedSingleImageSizeDp(260f, 2f, 3f)
        assertEquals(260f, wide.widthDp, 0.001f)
        assertEquals(130f, wide.heightDp, 0.001f)
        assertEquals(
            127f,
            feedCollageCellWidthDp(260f, 2, FeedFixture.AfterScrollMediaCollageGapDp),
            0.001f,
        )
        assertEquals(210f, FeedFixture.AfterScrollMediaCollageCellHeightDp, 0.001f)
        assertEquals(5f, FeedFixture.AfterScrollMediaCollageGapDp, 0.001f)
        assertEquals(260f, feedRoundToNearestPixelDp(259.9f, 3f), 0.001f)
    }

    @Test
    fun `lightbox opens only existing images and the fixture starts on post one`() {
        val posts = FeedFixture.list(FeedKind.RECOMMENDATIONS, FloraShellFixture.FeedLightbox)
        val effa = posts[0]
        assertEquals(FeedLightboxTarget(effa.postUuid, 0), openFeedLightbox(effa, 0))
        assertNull(openFeedLightbox(effa, 1))
        assertNull(openFeedLightbox(effa, -1))
        val hellizart = posts[1]
        assertEquals(
            FeedLightboxTarget(hellizart.postUuid, 1),
            openFeedLightbox(hellizart, 1),
        )
        assertEquals(
            FeedLightboxTarget(effa.postUuid, 0),
            feedLightboxFixtureTarget(FloraShellFixture.FeedLightbox, posts),
        )
        assertNull(feedLightboxFixtureTarget(FloraShellFixture.FeedAfterScrollMedia, posts))
        assertNull(
            feedLightboxFixtureTarget(
                FloraShellFixture.Feed,
                FeedFixture.list(FeedKind.RECOMMENDATIONS),
            ),
        )
        assertNull(feedLightboxFixtureTarget(FloraShellFixture.FeedLightbox, emptyList()))
    }

    @Test
    fun `lightbox close string is part of the generated catalog`() {
        assertTrue("mobile.feed.lightbox_close" in FloraI18nKeys.ALL_KEYS)
        assertEquals(1184, FloraI18nKeys.ALL_KEYS.size)
    }

    @Test
    fun `author label handle and avatar initials follow RN display rules`() {
        val posts = FeedFixture.list(FeedKind.RECOMMENDATIONS)
        assertEquals("Flora Studio", feedAuthorLabel(posts[1]))
        assertFalse(feedShowHandle(posts[1]))
        assertEquals("FL", feedAvatarInitials(posts[1]))
        assertEquals("AE", feedAvatarInitials(posts[2]))

        val person = posts[1].copy(
            communityName = null,
            authorDisplayName = "Алексей",
            authorUsername = "@enalskiy",
        )
        assertEquals("Алексей", feedAuthorLabel(person))
        assertTrue(feedShowHandle(person))
        assertEquals("@enalskiy", feedFormatAtHandle(person.authorUsername))
        assertEquals("АЛ", feedAvatarInitials(person))

        val handleOnly = person.copy(authorDisplayName = " ", authorUsername = "@@ab")
        assertEquals("ab", feedAuthorLabel(handleOnly))
        assertEquals("AB", feedAvatarInitials(handleOnly))
        assertEquals("@ab", feedFormatAtHandle("@@ab"))

        val invalid = person.copy(authorDisplayName = " ", authorUsername = "___")
        assertEquals("Профиль", feedAuthorLabel(invalid))
        assertEquals("?", feedAvatarInitials(invalid))
        assertEquals("@…", feedFormatAtHandle("___"))

        val single = person.copy(authorDisplayName = "A", authorUsername = "enalskiy")
        assertEquals("AE", feedAvatarInitials(single))
    }

    @Test
    fun `avatar uuid picks the community photo and hides blocked authors`() {
        val posts = FeedFixture.list(FeedKind.RECOMMENDATIONS)
        val communityPost = posts[1].copy(
            communityName = "Flora Studio",
            communityAvatarUuid = "community-avatar",
            authorAvatarUuid = "author-avatar",
            authorAccountBlocked = false,
        )
        assertEquals("community-avatar", feedAvatarUuid(communityPost))
        assertEquals("community-avatar", feedAvatarUuid(communityPost.copy(authorAccountBlocked = true)))

        val person = communityPost.copy(
            communityName = null,
            communityAvatarUuid = null,
        )
        assertEquals("author-avatar", feedAvatarUuid(person))
        assertNull(feedAvatarUuid(person.copy(authorAccountBlocked = true)))
        assertNull(feedAvatarUuid(person.copy(authorAvatarUuid = null)))
    }

    private fun explicitLineEnds(text: String): List<Int> = buildList {
        var offset = 0
        for (line in text.split("\n").dropLast(1)) {
            offset += line.length + 1
            add(offset)
        }
        add(text.length)
    }
}
