package social.flora.mobile.feature.feed

import androidx.compose.ui.geometry.Rect
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.i18n.FloraI18nKeys
import social.flora.mobile.shell.FloraShellFixture

class ComposeLogicTest {

    @Test
    fun `compose mode ids map profile and community templates`() {
        assertEquals("primary", COMPOSE_PROFILE_MODE_ID)
        assertFalse(isComposeCommunityModeId(COMPOSE_PROFILE_MODE_ID))
        assertNull(composeModeCommunityId(COMPOSE_PROFILE_MODE_ID))

        val modeId = composeCommunityModeId("c-1")
        assertEquals("community:c-1", modeId)
        assertTrue(isComposeCommunityModeId(modeId))
        assertEquals("c-1", composeModeCommunityId(modeId))
        assertNull(composeModeCommunityId("community:   "))
        assertNull(composeModeCommunityId("community:"))
    }

    @Test
    fun `compose tabs put profile first and follow owned communities`() {
        val communities = listOf(
            ComposeCommunity("c1", "Flora Studio", "flora-studio"),
            ComposeCommunity("c2", "Aesthetics", "aesthetics"),
        )
        val tabs = composeTabs("Профиль", communities)
        assertEquals(
            listOf(
                ComposeTab("primary", "Профиль"),
                ComposeTab("community:c1", "Flora Studio"),
                ComposeTab("community:c2", "Aesthetics"),
            ),
            tabs,
        )
        assertEquals(listOf(ComposeTab("primary", "Профиль")), composeTabs("Профиль", emptyList()))
    }

    @Test
    fun `compose author resolves profile handle and community label`() {
        val viewer = ComposeViewer("Эфа", "@effka", avatarUuid = "viewer-av")
        val profile = composeAuthor("primary", viewer, null)
        assertEquals("Эфа", profile.label)
        assertEquals("effka", profile.username)
        assertTrue(profile.showHandle)
        assertEquals("@effka", feedFormatAtHandle(profile.username))
        assertNull(profile.communityName)
        assertEquals("ЭФ", profile.initials)
        assertEquals("viewer-av", profile.avatarUuid)

        val studio = ComposeCommunity("c1", "Flora Studio", "flora-studio", avatarUuid = "studio-av")
        val community = composeAuthor(composeCommunityModeId("c1"), viewer, studio)
        assertEquals("Flora Studio", community.label)
        assertEquals("flora-studio", community.username)
        assertFalse(community.showHandle)
        assertEquals("Flora Studio", community.communityName)
        assertEquals("FL", community.initials)
        assertEquals("studio-av", community.avatarUuid)

        val anonymous = composeAuthor("primary", null, null)
        assertEquals("Вы", anonymous.label)
        assertEquals("", anonymous.username)
        assertFalse(anonymous.showHandle)
        assertEquals("ВЫ", anonymous.initials)
        assertNull(anonymous.avatarUuid)

        val usernameOnly = composeAuthor("primary", ComposeViewer("", "effka"), null)
        assertEquals("effka", usernameOnly.label)
        assertEquals("effka", usernameOnly.username)
        assertTrue(usernameOnly.showHandle)
        assertEquals("EF", usernameOnly.initials)
    }

    @Test
    fun `compose viewer maps shared auth me payload`() {
        assertNull(composeViewerFromMe(null))
        val viewer = composeViewerFromMe(
            social.flora.mobile.feature.profile.ProfileMe(
                userUuid = "u1",
                username = "@effka",
                displayName = " Эфа ",
                avatarUuid = "av",
            ),
        )
        assertEquals(ComposeViewer("Эфа", "effka", "av"), viewer)
    }

    @Test
    fun `clamp limits content to 5000 UTF-16 code units like RN`() {
        val exact = "a".repeat(MAX_POST_CONTENT_LENGTH)
        assertEquals(exact, clampComposeContent(exact))
        assertEquals(MAX_POST_CONTENT_LENGTH, clampComposeContent(exact + "b").length)
        assertEquals(MAX_POST_CONTENT_LENGTH, clampComposeContent("a".repeat(6000)).length)

        // Emoji are surrogate pairs: 2500 emoji = 5000 UTF-16 units fit, 2501 do not.
        val emoji = "\uD83C\uDF3F"
        assertEquals(2, emoji.length)
        val fits = emoji.repeat(2500)
        assertEquals(fits, clampComposeContent(fits))
        val overflow = fits + emoji
        val clamped = clampComposeContent(overflow)
        assertEquals(5000, clamped.length)
        assertEquals(fits, clamped)

        // RN `slice(0, 5000)` may cut a surrogate pair; Kotlin substring matches.
        val split = "a".repeat(4999) + emoji
        val cut = clampComposeContent(split)
        assertEquals(5000, cut.length)
        assertEquals("a".repeat(4999) + "\uD83C", cut)
    }

    @Test
    fun `can publish requires non-blank text or media and no publication in flight`() {
        assertFalse(canPublishCompose(""))
        assertFalse(canPublishCompose("   \n\t "))
        assertTrue(canPublishCompose("hello"))
        assertTrue(canPublishCompose("  hello  "))
        assertTrue(canPublishCompose("", hasMedia = true))
        assertFalse(canPublishCompose("hello", publishing = true))
        assertFalse(canPublishCompose("", hasMedia = true, publishing = true))
        assertTrue(canPublishCompose("hello", hasMedia = true))
    }

    @Test
    fun `counter label and draft guard follow RN strings`() {
        assertEquals("0/5000", composeCounterLabel(0))
        assertEquals("5/5000", composeCounterLabel(5))
        assertEquals("5000/5000", composeCounterLabel(MAX_POST_CONTENT_LENGTH))
        assertEquals("3/10", composeCounterLabel(3, 10))
        assertFalse(canSaveComposeDraft(""))
        assertFalse(canSaveComposeDraft("  \n"))
        assertTrue(canSaveComposeDraft("text"))
    }

    @Test
    fun `header menu exposes drafts save and clear with RN icons and keys`() {
        val items = composeHeaderMenuItems()
        assertEquals(
            listOf(
                ComposeHeaderMenuItem(ComposeHeaderMenuAction.DRAFTS, "documents-outline", "mobile.compose.drafts"),
                ComposeHeaderMenuItem(ComposeHeaderMenuAction.SAVE, "save-outline", "mobile.common.save"),
                ComposeHeaderMenuItem(ComposeHeaderMenuAction.CLEAR, "trash-outline", "mobile.compose.clear"),
            ),
            items,
        )
    }

    @Test
    fun `menu anchor aligns to the end edge and sits 8 dp below the trigger`() {
        val anchor = Rect(left = 900f, top = 148f, right = 1035f, bottom = 283f)
        val placement = composeMenuAnchorLayout(
            anchor = anchor,
            windowWidthPx = 1080f,
            density = 3f,
        )
        assertEquals(45f, placement.rightPx, 0.001f)
        assertEquals(307f, placement.topPx, 0.001f)

        val clamped = composeMenuAnchorLayout(
            anchor = Rect(left = 1000f, top = 0f, right = 1200f, bottom = 100f),
            windowWidthPx = 1080f,
            density = 3f,
        )
        assertEquals(0f, clamped.rightPx, 0.001f)
        assertEquals(124f, clamped.topPx, 0.001f)

        assertEquals(
            Rect(900f, 148f, 1035f, 283f),
            composeHeaderMenuAnchorRect(windowWidthPx = 1080f, density = 3f, statusTopPx = 103f),
        )
    }

    @Test
    fun `placeholder list keeps the RN order and pins index 2 for fixtures`() {
        assertEquals(19, COMPOSE_BODY_PLACEHOLDERS.size)
        assertEquals("За окном пошел дождь...", pickComposeBodyPlaceholder(0.0))
        assertEquals("Вчера в Краснодарском крае...", pickComposeBodyPlaceholder(1.5 / 19.0))
        assertEquals("С точки зрения автора книги...", pickComposeBodyPlaceholder(2.0 / 19.0))
        assertEquals("Оцените мой...", pickComposeBodyPlaceholder(0.999999))
        assertEquals(2, COMPOSE_FIXTURE_PLACEHOLDER_INDEX)
        assertEquals("С точки зрения автора книги...", COMPOSE_FIXTURE_PLACEHOLDER)
    }

    @Test
    fun `compose fixtures select profile or community mode and menu visibility`() {
        val profile = ComposeFixture.initialState(FloraShellFixture.FeedCompose)
        assertEquals(COMPOSE_PROFILE_MODE_ID, profile.modeId)
        assertFalse(profile.headerMenuOpen)

        val menu = ComposeFixture.initialState(FloraShellFixture.FeedComposeMenu)
        assertEquals(composeCommunityModeId(ComposeFixture.FloraStudio.communityId), menu.modeId)
        assertTrue(menu.headerMenuOpen)

        assertEquals(2, ComposeFixture.ownedCommunities.size)
        assertEquals(
            listOf("Профиль", "Flora Studio", "Aesthetics"),
            composeTabs("Профиль", ComposeFixture.ownedCommunities).map { it.label },
        )
        assertEquals("Эфа", ComposeFixture.viewer.displayName)
        assertEquals("effka", ComposeFixture.viewer.username)
        assertFalse(ComposeFixture.isFixtureMode(FloraShellFixture.None))
        assertTrue(ComposeFixture.isFixtureMode(FloraShellFixture.FeedCompose))
        assertTrue(ComposeFixture.isFixtureMode(FloraShellFixture.FeedComposeMenu))
        assertEquals(0f, FeedFixture.initialScrollOffsetDp(FloraShellFixture.FeedCompose))
        assertEquals(0f, FeedFixture.initialScrollOffsetDp(FloraShellFixture.FeedComposeMenu))
    }

    @Test
    fun `compose state transitions clamp clear and reset on mode switch`() {
        val initial = ComposeUiState()
        assertEquals("primary", initial.modeId)
        assertEquals("0/5000", initial.counterLabel)
        assertFalse(initial.canPublish)
        assertFalse(initial.canSaveDraft)

        val typed = initial
            .afterTextChange("  Hello  ")
            .copy(error = "boom")
            .afterTextChange("Hello")
        assertEquals("Hello", typed.text)
        assertNull(typed.error)
        assertTrue(typed.canPublish)
        assertTrue(typed.canSaveDraft)
        assertEquals("5/5000", typed.counterLabel)

        val clamped = typed.afterTextChange("a".repeat(5001))
        assertEquals(MAX_POST_CONTENT_LENGTH, clamped.text.length)

        val cleared = typed.afterClear()
        assertEquals("", cleared.text)
        assertNull(cleared.error)
        assertFalse(cleared.canPublish)

        val switched = typed
            .copy(emojiOpen = true, error = "err")
            .afterModeSwitch("community:c1")
        assertEquals("community:c1", switched.modeId)
        assertEquals("c1", switched.communityId)
        assertEquals("", switched.text)
        assertNull(switched.error)
        assertFalse(switched.emojiOpen)
        assertEquals(switched, switched.afterModeSwitch("community:c1"))

        val publishing = typed.copy(publishing = true)
        assertFalse(publishing.canPublish)
        assertEquals("5/5000", publishing.counterLabel)
    }

    @Test
    fun `create post body and response parser match RN apiCreatePost`() {
        val profileBody = composeCreatePostBody("  hello  ", null).jsonObject
        assertEquals("hello", profileBody["content"]!!.jsonPrimitive.content)
        assertFalse(profileBody.containsKey("communityId"))

        val communityBody = composeCreatePostBody("  hi  ", " c1 ").jsonObject
        assertEquals("hi", communityBody["content"]!!.jsonPrimitive.content)
        assertEquals("c1", communityBody["communityId"]!!.jsonPrimitive.content)

        val trimmedBody = composeCreatePostBody(" ", null).jsonObject
        assertEquals("", trimmedBody["content"]!!.jsonPrimitive.content)

        val clampedBody = composeCreatePostBody("a".repeat(6000), null).jsonObject
        assertEquals(MAX_POST_CONTENT_LENGTH, clampedBody["content"]!!.jsonPrimitive.content.length)

        assertEquals(
            "p1",
            parseComposeCreatePostResponse(Json.parseToJsonElement("""{"postUuid":"p1"}""")),
        )
        assertEquals(
            "p2",
            parseComposeCreatePostResponse(Json.parseToJsonElement("""{"PostUuid":" p2 "}""")),
        )
        assertNull(parseComposeCreatePostResponse(Json.parseToJsonElement("""{"postUuid":""}""")))
        assertNull(parseComposeCreatePostResponse(Json.parseToJsonElement("""{"content":"x"}""")))
        assertNull(parseComposeCreatePostResponse(Json.parseToJsonElement("""[1]""")))
        assertNull(parseComposeCreatePostResponse(null))
    }

    @Test
    fun `owned communities and viewer parsers follow RN community and me rules`() {
        val list = parseComposeCommunities(
            Json.parseToJsonElement(
                """
                [
                  {"communityId":"c1","name":"Flora Studio","slug":"flora-studio","avatarUuid":"a1"},
                  {"CommunityId":"c2","Slug":"aesthetics"},
                  {"community_id":"c3","slug":"s3","name":"Studio 3","avatar_uuid":"a3"},
                  {"communityId":"no-slug"},
                  7
                ]
                """.trimIndent(),
            ),
        )
        assertEquals(3, list.size)
        assertEquals(ComposeCommunity("c1", "Flora Studio", "flora-studio", "a1"), list[0])
        assertEquals(ComposeCommunity("c2", "aesthetics", "aesthetics", null), list[1])
        assertEquals(ComposeCommunity("c3", "Studio 3", "s3", "a3"), list[2])

        val wrapped = parseComposeCommunities(
            Json.parseToJsonElement("""{"items":[{"communityId":"c4","name":"Four","slug":"four"}]}"""),
        )
        assertEquals(listOf(ComposeCommunity("c4", "Four", "four", null)), wrapped)
        assertTrue(parseComposeCommunities(Json.parseToJsonElement("""{"items":1}""")).isEmpty())
        assertTrue(parseComposeCommunities(null).isEmpty())

        val viewer = parseComposeViewer(
            Json.parseToJsonElement("""{"displayName":"Эфа","username":"@effka","avatarUuid":"av"}"""),
        )
        assertNotNull(viewer)
        assertEquals("Эфа", viewer!!.displayName)
        assertEquals("effka", viewer.username)
        assertEquals("av", viewer.avatarUuid)
        assertNull(parseComposeViewer(Json.parseToJsonElement("""[]""")))
        assertEquals(ComposeViewer(), parseComposeViewer(Json.parseToJsonElement("{}")))
    }

    @Test
    fun `compose strings are part of the generated catalog`() {
        for (key in listOf(
            "mobile.compose.title",
            "mobile.compose.profile",
            "mobile.compose.attach",
            "mobile.compose.emoji",
            "mobile.compose.save_draft",
            "mobile.compose.clear",
            "mobile.compose.drafts",
            "mobile.compose.publish_error",
            "mobile.common.publish",
            "mobile.common.back",
            "mobile.common.menu",
            "mobile.common.save",
            "mobile.common.close_menu",
        )) {
            assertTrue(key, key in FloraI18nKeys.ALL_KEYS)
        }
        assertEquals(1184, FloraI18nKeys.ALL_KEYS.size)
    }
}
