package social.flora.mobile.feature.profile

import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.i18n.FloraI18nKeys
import social.flora.i18n.FloraStrings
import social.flora.mobile.feature.feed.FeedFixture
import social.flora.mobile.feature.feed.formatFeedTime
import social.flora.mobile.shell.FloraShellFixture

class ProfileLogicTest {

    private val ruStrings = object : FloraStrings {
        override fun get(key: String, args: Map<String, String>): String = when (key) {
            "mobile.profile.stats" -> "${args["followers"]} подписчиков · ${args["following"]} подписок"
            "mobile.profile.details_name" -> "Имя"
            "mobile.profile.details_username" -> "Юзернейм"
            "mobile.profile.details_status" -> "Статус"
            "mobile.profile.details_title" -> "Описание профиля"
            else -> key
        }
    }

    @Test
    fun `parsePublicProfile reads camel pascal snake fields and rejects incomplete payloads`() {
        val camel = parsePublicProfile(
            Json.parseToJsonElement(
                """
                {
                  "userUuid": "u1",
                  "username": "@effka",
                  "displayName": "Эфа",
                  "status": "Безумию нет предела",
                  "avatarUuid": "av1",
                  "followersCount": 6,
                  "followingCount": 5,
                  "isFollowingByMe": true,
                  "canMessageByMe": false,
                  "accountBlocked": false,
                  "isOnline": true,
                  "lastSeenAt": "2026-12-25T10:00:00Z"
                }
                """.trimIndent(),
            ),
        )!!
        assertEquals("u1", camel.userUuid)
        assertEquals("effka", camel.username)
        assertEquals("Эфа", camel.displayName)
        assertEquals("Безумию нет предела", camel.status)
        assertEquals("av1", camel.avatarUuid)
        assertEquals(6, camel.followersCount)
        assertEquals(5, camel.followingCount)
        assertTrue(camel.isFollowingByMe)
        assertFalse(camel.canMessageByMe)
        assertFalse(camel.accountBlocked)
        assertTrue(camel.isOnline)
        assertEquals("2026-12-25T10:00:00Z", camel.lastSeenAt)

        val pascal = parsePublicProfile(
            Json.parseToJsonElement(
                """{"UserUuid":"u2","Username":"@@Alice","FollowersCount":"7","FollowingCount":3.9,"IsFollowingByMe":true,"IsOnline":true}""",
            ),
        )!!
        assertEquals("u2", pascal.userUuid)
        assertEquals("Alice", pascal.username)
        assertEquals("Alice", pascal.displayName)
        assertEquals(0, pascal.followersCount)
        assertEquals(3, pascal.followingCount)
        assertTrue(pascal.isFollowingByMe)
        assertTrue(pascal.isOnline)
        assertNull(pascal.avatarUuid)
        assertNull(pascal.lastSeenAt)

        val snake = parsePublicProfile(
            Json.parseToJsonElement(
                """{"user_uuid":"u3","username":"bob","display_name":"Bob","avatar_uuid":"a3","status":null}""",
            ),
        )!!
        assertEquals("u3", snake.userUuid)
        assertEquals("Bob", snake.displayName)
        assertEquals("a3", snake.avatarUuid)
        assertEquals("", snake.status)

        assertNull(parsePublicProfile(null))
        assertNull(parsePublicProfile(Json.parseToJsonElement("\"text\"")))
        assertNull(parsePublicProfile(Json.parseToJsonElement("""{"username":"no-id"}""")))
        assertNull(parsePublicProfile(Json.parseToJsonElement("""{"userUuid":"u","username":"@@"}""")))
    }

    @Test
    fun `parseProfilePostsList reads arrays wrappers counts media and video`() {
        val list = parseProfilePostsList(
            Json.parseToJsonElement(
                """
                [
                  {
                    "postUuid": "p1",
                    "content": "hello",
                    "createdAt": "2026-12-19T12:00:00Z",
                    "commentsCount": 4,
                    "likesCount": 1,
                    "repostsCount": 2,
                    "viewsCount": 40,
                    "liked": true,
                    "reposted": true,
                    "imageUuids": ["img1", 7, " img2 ", ""],
                    "video": {"videoUuid": "vid1", "status": "processing"}
                  },
                  {"PostUuid": "p2", "Text": "pascal", "LikeCount": 3, "LikedByMe": true, "ImageUuids": ["i1"]},
                  {"content": "missing id"}
                ]
                """.trimIndent(),
            ),
        )
        assertEquals(2, list.size)
        val first = list[0]
        assertEquals("p1", first.postUuid)
        assertEquals("hello", first.content)
        assertEquals("2026-12-19T12:00:00Z", first.createdAt)
        assertEquals(4, first.commentsCount)
        assertEquals(1, first.likesCount)
        assertEquals(2, first.repostsCount)
        assertEquals(40, first.viewsCount)
        assertTrue(first.liked)
        assertTrue(first.reposted)
        assertEquals(listOf("img1", "img2"), first.imageUuids)
        assertEquals("vid1", first.videoUuid)
        assertEquals("processing", first.videoStatus)

        val pascal = list[1]
        assertEquals("p2", pascal.postUuid)
        assertEquals("pascal", pascal.content)
        assertEquals(3, pascal.likesCount)
        assertTrue(pascal.liked)
        assertEquals(listOf("i1"), pascal.imageUuids)
        assertNull(pascal.videoUuid)
        assertNull(pascal.videoStatus)

        val wrapped = parseProfilePostsList(
            Json.parseToJsonElement("""{"Items":[{"postUuid":"p3","videoUuid":"v3"}]}"""),
        )
        assertEquals("p3", wrapped.single().postUuid)
        assertEquals("v3", wrapped.single().videoUuid)
        assertNull(wrapped.single().videoStatus)
        assertTrue(parseProfilePostsList(null).isEmpty())
        assertTrue(parseProfilePostsList(Json.parseToJsonElement("\"text\"")).isEmpty())
    }

    @Test
    fun `parseProfileMe reads camel and snake account fields`() {
        val camel = parseProfileMe(
            Json.parseToJsonElement(
                """{"userUuid":"u1","username":"@effka","displayName":"Эфа","status":"s","avatarUuid":"a1","followersCount":6,"followingCount":5,"accountBlocked":true}""",
            ),
        )!!
        assertEquals("u1", camel.userUuid)
        assertEquals("effka", camel.username)
        assertEquals("Эфа", camel.displayName)
        assertEquals("s", camel.status)
        assertEquals("a1", camel.avatarUuid)
        assertEquals(6, camel.followersCount)
        assertEquals(5, camel.followingCount)
        assertTrue(camel.accountBlocked)

        val snake = parseProfileMe(
            Json.parseToJsonElement("""{"user_uuid":"u2","username":"a","display_name":"A","avatar_uuid":"av2"}"""),
        )!!
        assertEquals("u2", snake.userUuid)
        assertEquals("A", snake.displayName)
        assertEquals("av2", snake.avatarUuid)
        assertNull(snake.status)
        assertFalse(snake.accountBlocked)
        assertNull(parseProfileMe(null))
        assertNull(parseProfileMe(Json.parseToJsonElement("[]")))
    }

    @Test
    fun `profilePostToFeedPost maps profile post with the author`() {
        val post = ProfilePost(
            postUuid = "p1",
            content = "hello",
            createdAt = "2026-12-19T12:00:00Z",
            commentsCount = 1,
            likesCount = 2,
            repostsCount = 3,
            viewsCount = 4,
            liked = true,
            reposted = true,
            imageUuids = listOf("img"),
            videoUuid = "vid",
            videoStatus = "ready",
        )
        val author = ProfilePostAuthor(
            userUuid = "u1",
            username = "enalskiy",
            displayName = "Алексей",
            avatarUuid = "av1",
        )
        val feed = profilePostToFeedPost(post, author)
        assertEquals("p1", feed.postUuid)
        assertEquals("u1", feed.authorUserUuid)
        assertEquals("enalskiy", feed.authorUsername)
        assertEquals("Алексей", feed.authorDisplayName)
        assertEquals("av1", feed.authorAvatarUuid)
        assertFalse(feed.authorAccountBlocked)
        assertNull(feed.communityUuid)
        assertNull(feed.communityName)
        assertEquals("hello", feed.text)
        assertEquals("2026-12-19T12:00:00Z", feed.createdAt)
        assertEquals(2, feed.likeCount)
        assertEquals(1, feed.commentCount)
        assertEquals(3, feed.repostCount)
        assertEquals(4, feed.viewCount)
        assertTrue(feed.likedByMe)
        assertTrue(feed.repostedByMe)
        assertEquals(listOf("img"), feed.imageUuids)
        assertEquals("vid", feed.videoUuid)
        assertEquals("ready", feed.videoStatus)
    }

    @Test
    fun `profile header geometry matches the RN grid constants`() {
        assertEquals(105, profileCoverHeightDp(1.0))
        assertEquals(98, profileAvatarOuterDp(1.0))
        assertEquals(90, profileAvatarInnerDp(1.0))
        assertEquals(118, profileAvatarOuterDp(1.2))
        assertEquals(108, profileAvatarInnerDp(1.2))

        val dot = profileOnlineDotLayout(98f)
        assertEquals(21.7778f, dot.sizeDp, 0.001f)
        assertEquals(5.0815f, dot.borderDp, 0.001f)
        assertEquals(4.4629f, dot.rightDp, 0.001f)
        assertEquals(4.4629f, dot.bottomDp, 0.001f)
    }

    @Test
    fun `stats label details rows and summary follow the RN copy`() {
        assertEquals("6 подписчиков · 5 подписок", profileStatsLabel(6, 5, ruStrings))
        assertEquals("0 подписчиков · 0 подписок", profileStatsLabel(0, 0, ruStrings))

        val profile = PublicProfile(
            userUuid = "u",
            username = "effka",
            displayName = "Эфа",
            status = "  Безумию нет предела  ",
        )
        val rows = profileDetailsRows(profile)
        assertEquals(
            listOf(
                ProfileDetailRow("mobile.profile.details_name", "Эфа"),
                ProfileDetailRow("mobile.profile.details_username", "@effka"),
                ProfileDetailRow("mobile.profile.details_status", "Безумию нет предела"),
            ),
            rows,
        )
        assertEquals(
            "Описание профиля, Имя, Эфа, Юзернейм, @effka, Статус, Безумию нет предела",
            profileDetailsSummary("Описание профиля", rows) { ruStrings.get(it) },
        )

        val withoutStatus = profile.copy(displayName = "", username = "", status = "   ")
        assertEquals(
            listOf(
                ProfileDetailRow("mobile.profile.details_name", "—"),
                ProfileDetailRow("mobile.profile.details_username", "@—"),
            ),
            profileDetailsRows(withoutStatus),
        )
        assertEquals(
            "Описание профиля, Имя, —, Юзернейм, @—",
            profileDetailsSummary("Описание профиля", profileDetailsRows(withoutStatus)) {
                ruStrings.get(it)
            },
        )
    }

    @Test
    fun `follow own and online dot predicates`() {
        assertTrue(followToggleNext(false))
        assertFalse(followToggleNext(true))

        assertTrue(profileCanEdit("enalskiy", "@Enalskiy"))
        assertFalse(profileCanEdit("effka", "enalskiy"))
        assertFalse(profileCanEdit(null, "enalskiy"))
        assertFalse(profileCanEdit("effka", ""))

        assertTrue(profileIsOwn("u1", "U1"))
        assertFalse(profileIsOwn("u1", "u2"))
        assertFalse(profileIsOwn(null, "u1"))
        assertFalse(profileIsOwn("", ""))

        assertTrue(profileShouldShowOnlineDot(isOwn = true, isOnline = true))
        assertFalse(profileShouldShowOnlineDot(isOwn = true, isOnline = false))
        assertTrue(profileShouldShowOnlineDot(isOwn = false, isOnline = true))
        assertFalse(profileShouldShowOnlineDot(isOwn = false, isOnline = false))
    }

    @Test
    fun `own header prefers session me and falls back to the public profile`() {
        val me = ProfileMe(
            userUuid = "u1",
            username = "effka",
            displayName = "Эфа",
            status = "me-status",
            avatarUuid = "me-avatar",
            followersCount = 7,
            followingCount = 5,
            accountBlocked = true,
        )
        val public = PublicProfile(
            userUuid = "u1",
            username = "effka",
            displayName = "Эфа Public",
            status = "public-status",
            avatarUuid = "pub-avatar",
            followersCount = 6,
            followingCount = 4,
        )
        val header = profileOwnHeader(me, public)!!
        assertEquals("Эфа", header.displayName)
        assertEquals("u1", header.userUuid)
        assertEquals("public-status", header.status)
        assertEquals("me-avatar", header.avatarUuid)
        assertEquals(6, header.followersCount)
        assertEquals(4, header.followingCount)
        assertTrue(header.accountBlocked)

        val onlyMe = profileOwnHeader(me, null)!!
        assertEquals("me-status", onlyMe.status)
        assertEquals("me-avatar", onlyMe.avatarUuid)
        assertEquals(7, onlyMe.followersCount)
        assertEquals(5, onlyMe.followingCount)

        val onlyPublic = profileOwnHeader(null, public)!!
        assertEquals("Эфа Public", onlyPublic.displayName)
        assertFalse(onlyPublic.accountBlocked)
        assertNull(profileOwnHeader(null, null))
    }

    @Test
    fun `posts list messages cover loading error and empty states`() {
        assertNull(profilePostsMessageKey(loading = true, profileFailed = false, postsFailed = false))
        assertEquals(
            "mobile.profile.load_error",
            profilePostsMessageKey(loading = false, profileFailed = true, postsFailed = true),
        )
        assertEquals(
            "mobile.profile.posts_error",
            profilePostsMessageKey(loading = false, profileFailed = false, postsFailed = true),
        )
        assertEquals(
            "mobile.profile.posts_empty",
            profilePostsMessageKey(loading = false, profileFailed = false, postsFailed = false),
        )
    }

    @Test
    fun `fixtures mirror the RN profiles and the 6 day other post`() {
        val own = ProfileFixture.ownProfile()
        assertEquals("Эфа", own.displayName)
        assertEquals("effka", own.username)
        assertEquals("Безумию нет предела", own.status)
        assertEquals(6, own.followersCount)
        assertEquals(5, own.followingCount)
        assertTrue(own.isOnline)
        assertNull(own.avatarUuid)

        val other = ProfileFixture.otherProfile()
        assertEquals("Алексей", other.displayName)
        assertEquals("enalskiy", other.username)
        assertEquals(0, other.followersCount)
        assertEquals(0, other.followingCount)
        assertFalse(other.isOnline)
        assertTrue(other.canMessageByMe)
        assertNull(other.avatarUuid)

        val ownPosts = ProfileFixture.ownPosts()
        assertEquals(1, ownPosts.size)
        assertEquals(FeedFixture.AfterScrollMediaEffaPostUuid, ownPosts[0].postUuid)
        assertEquals(
            FeedFixture.AfterScrollMediaEffaImageRatio,
            FeedFixture.imageRatioFor(ownPosts[0].postUuid),
        )

        val now = 1_800_000_000_000L
        val otherPost = ProfileFixture.otherPosts(now).single()
        assertEquals(ProfileFixture.OtherPostText, otherPost.text)
        assertEquals(1, otherPost.likeCount)
        assertEquals(0, otherPost.commentCount)
        assertEquals(0, otherPost.repostCount)
        assertFalse(otherPost.likedByMe)
        assertEquals("6 д", formatFeedTime(otherPost.createdAt, now))
        assertTrue(otherPost.imageUuids.isEmpty())
        assertNull(otherPost.videoUuid)
        assertEquals(8, ProfileFixture.OtherPostText.split('\n').size)
        assertEquals(6, ProfileFixture.OtherPostCollapsedLines)

        assertTrue(ProfileFixture.isFixtureMode(FloraShellFixture.Profile))
        assertTrue(ProfileFixture.isFixtureMode(FloraShellFixture.ProfileBioModal))
        assertTrue(ProfileFixture.isFixtureMode(FloraShellFixture.ProfileUsername))
        assertFalse(ProfileFixture.isFixtureMode(FloraShellFixture.None))
        assertTrue(ProfileFixture.initialDetailsOpen(FloraShellFixture.ProfileBioModal))
        assertFalse(ProfileFixture.initialDetailsOpen(FloraShellFixture.Profile))
    }

    @Test
    fun `profile strings are part of the generated catalog`() {
        for (key in listOf(
            "mobile.profile.avatar",
            "mobile.profile.avatar_delete",
            "mobile.profile.avatar_delete_body",
            "mobile.profile.avatar_pick",
            "mobile.profile.avatar_pick_error",
            "mobile.profile.avatar_upload_error",
            "mobile.profile.details_open",
            "mobile.profile.details_status",
            "mobile.profile.details_title",
            "mobile.profile.follow",
            "mobile.profile.follow_title",
            "mobile.profile.posts_error",
            "mobile.profile.stats",
            "mobile.profile.unfollow",
            "mobile.profile.write",
        )) {
            assertTrue(key, key in FloraI18nKeys.ALL_KEYS)
        }
        assertEquals(1184, FloraI18nKeys.ALL_KEYS.size)
    }
}
