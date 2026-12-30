package social.flora.mobile.feature.communities

import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.i18n.FloraI18nKeys
import social.flora.i18n.FloraStrings
import social.flora.mobile.shell.FloraShellFixture

class CommunitiesLogicTest {

    private val ruStrings = object : FloraStrings {
        override fun get(key: String, args: Map<String, String>): String = when (key) {
            "mobile.communities.members" -> "${args["count"]} участников"
            else -> key
        }
    }

    private fun community(
        id: String = "00000000-0000-4000-8000-000000000301",
        name: String = "Flora Studio",
        slug: String = "flora",
        memberCount: Int = 5,
        role: CommunityRole? = null,
        isPrivate: Boolean? = false,
    ): CommunityItem = CommunityItem(
        communityId = id,
        name = name,
        slug = slug,
        memberCount = memberCount,
        avatarUuid = null,
        isPrivate = isPrivate,
        role = role,
    )

    @Test
    fun `slug normalization validates and trims like the RN helpers`() {
        assertEquals("", normalizeCommunitySlug("   "))
        assertEquals("florastudio", normalizeCommunitySlug(" Flora Studio "))
        assertEquals("flora_1", normalizeCommunitySlug("Flora_1!"))
        assertEquals("a".repeat(100), normalizeCommunitySlug("A".repeat(120)))
        assertTrue(hasOnlyCommunitySlugChars("flora_studio-2"))
        assertTrue(hasOnlyCommunitySlugChars("  flora  "))
        assertFalse(hasOnlyCommunitySlugChars(""))
        assertFalse(hasOnlyCommunitySlugChars("   "))
        assertFalse(hasOnlyCommunitySlugChars("flora studio"))
        assertFalse(hasOnlyCommunitySlugChars("флора"))
        assertEquals("florastudio", communityRouteSlug("Flora Studio"))
        assertEquals("!!!", communityRouteSlug("!!!"))
    }

    @Test
    fun `reserved slug table covers exact collapsed and prefix matches`() {
        assertTrue(isReservedCommunitySlug("settings"))
        assertTrue(isReservedCommunitySlug("Settings"))
        assertTrue(isReservedCommunitySlug("f-e-e-d"))
        assertTrue(isReservedCommunitySlug("flora-team-msk"))
        assertTrue(isReservedCommunitySlug("flora-studio"))
        assertTrue(isReservedCommunitySlug("admin-x"))
        assertTrue(isReservedCommunitySlug(""))
        assertFalse(isReservedCommunitySlug("studio-flora"))
        assertFalse(isReservedCommunitySlug("my-community"))
    }

    @Test
    fun `community uuid check accepts only canonical backend ids`() {
        assertTrue(isCommunityUuid("00000000-0000-4000-8000-000000000301"))
        assertTrue(isCommunityUuid("  00000000-0000-4000-8000-000000000301  "))
        assertFalse(isCommunityUuid("flora"))
        assertFalse(isCommunityUuid("00000000-0000-4000-8000-00000000030"))
        assertFalse(isCommunityUuid(""))
    }

    @Test
    fun `member count formats with ru grouping and plural copy`() {
        assertEquals("5", formatCommunityMemberCount(5))
        assertEquals(
            "1 234",
            formatCommunityMemberCount(1234).replace('\u00A0', ' ').replace('\u202F', ' '),
        )
        assertEquals("5 участников", formatCommunityMembers(5, ruStrings))
        assertEquals("0 участников", formatCommunityMembers(0, ruStrings))
    }

    @Test
    fun `hub tabs empty messages and search tags follow the RN catalog`() {
        assertEquals(
            "mobile.communities.empty_recommendations",
            communityEmptyMessageKey(CommunityTab.RECOMMENDED, hasSearch = false),
        )
        assertEquals(
            "mobile.communities.empty_subscriptions",
            communityEmptyMessageKey(CommunityTab.SUBSCRIPTIONS, hasSearch = false),
        )
        assertEquals(
            "mobile.common.empty_search",
            communityEmptyMessageKey(CommunityTab.RECOMMENDED, hasSearch = true),
        )
        assertEquals(
            "mobile.common.empty_search",
            communityEmptyMessageKey(CommunityTab.SUBSCRIPTIONS, hasSearch = true),
        )
        assertEquals("mobile.common.recommendations", communityTabLabelKey(CommunityTab.RECOMMENDED))
        assertEquals("mobile.common.subscriptions", communityTabLabelKey(CommunityTab.SUBSCRIPTIONS))
        assertEquals(0, communityTabIndex(CommunityTab.RECOMMENDED))
        assertEquals(1, communityTabIndex(CommunityTab.SUBSCRIPTIONS))
        assertEquals(
            listOf("mobile.common.search_scope_general", "mobile.common.search_scope_exact"),
            CommunitySearchTags.map { it.second },
        )
    }

    @Test
    fun `membership state derives from owned subscriptions roles and local overrides`() {
        val uuid = "00000000-0000-4000-8000-000000000301"
        val uuid2 = "00000000-0000-4000-8000-000000000302"
        val subscriptions = listOf(community(id = uuid2, name = "Sub", slug = "sub"))
        val recommended = listOf(community(id = uuid, role = CommunityRole.MEMBER))
        val ids = communityMemberIdsFromServer(
            owned = emptyList(),
            subscriptions = subscriptions,
            recommended = recommended,
            search = emptyList(),
        )
        assertEquals(setOf(uuid, uuid2), ids)
        assertTrue(isCommunityMember(recommended[0], emptySet(), emptyMap(), ids))
        assertTrue(isCommunityMember(community(role = CommunityRole.OWNER), emptySet(), emptyMap(), emptySet()))
        assertTrue(
            isCommunityMember(
                community(id = "flora"),
                ownedIds = emptySet(),
                localJoined = mapOf("flora" to true),
                memberIdsFromServer = emptySet(),
            ),
        )
        assertFalse(
            isCommunityMember(
                community(id = uuid),
                ownedIds = emptySet(),
                localJoined = emptyMap(),
                memberIdsFromServer = emptySet(),
            ),
        )
    }

    @Test
    fun `row actions hide buttons for owners and non uuid rows and follow the active tab`() {
        val uuid = "00000000-0000-4000-8000-000000000301"
        val own = community(role = CommunityRole.OWNER)
        val member = community(id = uuid, role = CommunityRole.MEMBER)
        val plain = community(id = uuid)

        assertEquals(
            CommunityRowActions(showJoin = false, showLeave = false),
            communityRowActions(own, CommunityTab.RECOMMENDED, searching = false, ownedIds = setOf(own.communityId), isMember = true),
        )
        assertEquals(
            CommunityRowActions(showJoin = false, showLeave = false),
            communityRowActions(community(id = "flora"), CommunityTab.RECOMMENDED, searching = false, ownedIds = emptySet(), isMember = false),
        )
        assertEquals(
            CommunityRowActions(showJoin = true, showLeave = false),
            communityRowActions(plain, CommunityTab.RECOMMENDED, searching = false, ownedIds = emptySet(), isMember = false),
        )
        assertEquals(
            CommunityRowActions(showJoin = false, showLeave = true),
            communityRowActions(plain, CommunityTab.RECOMMENDED, searching = true, ownedIds = emptySet(), isMember = true),
        )
        assertEquals(
            CommunityRowActions(showJoin = false, showLeave = true),
            communityRowActions(member, CommunityTab.RECOMMENDED, searching = false, ownedIds = emptySet(), isMember = true),
        )
        assertEquals(
            CommunityRowActions(showJoin = false, showLeave = true),
            communityRowActions(plain, CommunityTab.SUBSCRIPTIONS, searching = false, ownedIds = emptySet(), isMember = true),
        )
        assertEquals(
            CommunityRowActions(showJoin = false, showLeave = false),
            communityRowActions(plain, CommunityTab.RECOMMENDED, searching = false, ownedIds = emptySet(), isMember = true),
        )
    }

    @Test
    fun `subscriptions merge profile communities with the public list`() {
        val publicList = listOf(community(id = "id-1", name = "Flora Studio", slug = "flora", memberCount = 5))
        val merged = mergeCommunitySubscriptions(
            profileItems = listOf(
                ProfileCommunity(name = "Flora Studio", slug = "flora"),
                ProfileCommunity(name = "Local", slug = "local"),
            ),
            publicList = publicList,
        )
        assertEquals(2, merged.size)
        assertEquals("id-1", merged[0].communityId)
        assertEquals(5, merged[0].memberCount)
        assertEquals(CommunityRole.MEMBER, merged[0].role)
        assertEquals("local", merged[1].communityId)
        assertEquals("Local", merged[1].name)
        assertEquals(CommunityRole.MEMBER, merged[1].role)
        assertEquals("mobile.communities.follow_error", membershipErrorKey(join = true))
        assertEquals("mobile.communities.unfollow_error", membershipErrorKey(join = false))
    }

    @Test
    fun `create sheet validation checks name slug format and reserved table`() {
        assertEquals(
            CreateCommunityValidation.Invalid("mobile.communities.create_sheet.name_required"),
            validateCreateCommunityInput("  ", "", slugTouched = false),
        )
        assertEquals(
            CreateCommunityValidation.Invalid("mobile.communities.create_sheet.name_too_long"),
            validateCreateCommunityInput("a".repeat(101), "", slugTouched = false),
        )
        assertEquals(
            CreateCommunityValidation.Invalid("mobile.communities.slug_format"),
            validateCreateCommunityInput("Flora Studio", "bad slug!", slugTouched = true),
        )
        assertEquals(
            CreateCommunityValidation.Invalid("mobile.communities.create_sheet.slug_empty"),
            validateCreateCommunityInput("!!!", "", slugTouched = false),
        )
        assertEquals(
            CreateCommunityValidation.Invalid("mobile.communities.slug_reserved"),
            validateCreateCommunityInput("Settings", "settings", slugTouched = true),
        )
        assertEquals(
            CreateCommunityValidation.Invalid("mobile.communities.slug_reserved"),
            validateCreateCommunityInput("Flora Team", "flora-team-msk", slugTouched = true),
        )
        assertEquals(
            CreateCommunityValidation.Valid("Flora Studio", "florastudio"),
            validateCreateCommunityInput("  Flora Studio  ", "", slugTouched = false),
        )
        assertEquals(
            CreateCommunityValidation.Valid("Flora Studio", "designclub"),
            validateCreateCommunityInput("Flora Studio", "designclub", slugTouched = true),
        )
        assertEquals(
            CreateCommunityValidation.Invalid("mobile.communities.slug_format"),
            validateCreateCommunityInput("Flora Studio", "  ", slugTouched = true),
        )
    }

    @Test
    fun `settings draft mirrors profile fields and tracks changes`() {
        val privateProfile = community(isPrivate = null)
        val draft = communitySettingsDraftFromProfile(privateProfile)
        assertEquals(CommunitySettingsDraft(name = "Flora Studio", slug = "flora", isPrivate = true), draft)
        assertFalse(communitySettingsDraftHasChanges(draft, privateProfile))
        assertTrue(communitySettingsDraftHasChanges(draft.copy(name = " Flora Studio "), privateProfile).not())
        assertTrue(communitySettingsDraftHasChanges(draft.copy(name = "Other"), privateProfile))
        assertTrue(communitySettingsDraftHasChanges(draft.copy(slug = "Flora!"), privateProfile).not())
        assertTrue(communitySettingsDraftHasChanges(draft.copy(isPrivate = false), privateProfile))
        assertEquals(
            CommunitySettingsDraft(name = "Flora Studio", slug = "florastudio", isPrivate = false),
            communitySettingsDraftToPayload(
                CommunitySettingsDraft(name = "  Flora Studio  ", slug = "Flora Studio", isPrivate = false),
            ),
        )
    }

    @Test
    fun `settings draft validation returns catalog keys`() {
        assertEquals(
            "mobile.communities.create_sheet.name_required",
            validateCommunitySettingsDraft(CommunitySettingsDraft(name = " ", slug = "flora", isPrivate = false)),
        )
        assertEquals(
            "mobile.communities.create_sheet.name_too_long",
            validateCommunitySettingsDraft(CommunitySettingsDraft(name = "a".repeat(101), slug = "flora", isPrivate = false)),
        )
        assertEquals(
            "mobile.communities.slug_format",
            validateCommunitySettingsDraft(CommunitySettingsDraft(name = "Flora", slug = "bad slug", isPrivate = false)),
        )
        assertEquals(
            "mobile.communities.slug_format",
            validateCommunitySettingsDraft(CommunitySettingsDraft(name = "Flora", slug = "", isPrivate = false)),
        )
        assertEquals(
            "mobile.communities.slug_reserved",
            validateCommunitySettingsDraft(CommunitySettingsDraft(name = "Flora", slug = "settings", isPrivate = false)),
        )
        assertNull(validateCommunitySettingsDraft(CommunitySettingsDraft(name = "Flora", slug = "studio-flora", isPrivate = true)))
    }

    @Test
    fun `delete confirmation requires the exact trimmed community name`() {
        assertTrue(communityDeleteConfirmMatches(" Flora Studio ", "Flora Studio"))
        assertFalse(communityDeleteConfirmMatches("flora studio", "Flora Studio"))
        assertFalse(communityDeleteConfirmMatches("", "Flora Studio"))
    }

    @Test
    fun `community post maps onto the feed card with the community header`() {
        val model = community()
        val post = CommunityPost(
            postUuid = "p1",
            content = "Текст",
            createdAt = "2026-01-01T10:00:00Z",
            authorUserUuid = "u1",
            authorUsername = "effka",
            authorDisplayName = "Эфа",
            authorAvatarUuid = "av1",
            commentsCount = 2,
            likesCount = 3,
            repostsCount = 4,
            viewsCount = 5,
            liked = true,
            reposted = false,
            imageUuids = listOf("img1"),
            videoUuid = null,
            videoStatus = null,
        )
        val mapped = communityPostToFeedPost(post, model)
        assertEquals("p1", mapped.postUuid)
        assertEquals("Текст", mapped.text)
        assertEquals("Flora Studio", mapped.communityName)
        assertEquals("flora", mapped.communitySlug)
        assertEquals(model.communityId, mapped.communityUuid)
        assertEquals(3, mapped.likeCount)
        assertEquals(2, mapped.commentCount)
        assertEquals(4, mapped.repostCount)
        assertEquals(5, mapped.viewCount)
        assertTrue(mapped.likedByMe)
        assertFalse(mapped.repostedByMe)
        assertEquals(listOf("img1"), mapped.imageUuids)
        assertEquals("av1", mapped.authorAvatarUuid)
    }

    @Test
    fun `community posts messages cover loading not found forbidden failed and empty copy`() {
        assertNull(communityPostsMessageKey(true, false, false, false, false, false))
        assertEquals(
            "mobile.communities.not_found",
            communityPostsMessageKey(false, true, false, false, false, false),
        )
        assertNull(communityPostsMessageKey(false, false, true, false, false, false))
        assertEquals(
            "mobile.communities.posts_forbidden",
            communityPostsMessageKey(false, false, false, true, false, false),
        )
        assertEquals(
            "mobile.communities.posts_error",
            communityPostsMessageKey(false, false, false, false, true, false),
        )
        assertEquals(
            "mobile.communities.posts_empty_owner",
            communityPostsMessageKey(false, false, false, false, false, true),
        )
        assertEquals(
            "mobile.communities.posts_empty",
            communityPostsMessageKey(false, false, false, false, false, false),
        )
    }

    @Test
    fun `search filter and join leave update helpers behave deterministically`() {
        val flora = community()
        val other = community(id = "id-2", name = "Design Lab", slug = "design-lab")
        assertEquals(listOf(flora), filterCommunitySearch("  FLORA ", listOf(flora, other)))
        assertEquals(listOf(other), filterCommunitySearch("design", listOf(flora, other)))
        assertEquals(emptyList<CommunityItem>(), filterCommunitySearch("  ", listOf(flora, other)))
        assertEquals(emptyList<CommunityItem>(), filterCommunitySearch("missing", listOf(flora, other)))

        val joined = mergeJoinedCommunity(
            community(role = null),
            community(memberCount = 6, role = CommunityRole.MEMBER),
        )
        assertEquals(6, joined.memberCount)
        assertEquals(CommunityRole.MEMBER, joined.role)
        assertEquals("Flora Studio", joined.name)

        val left = mergeLeftCommunity(community(memberCount = 0, role = CommunityRole.MEMBER))
        assertEquals(0, left.memberCount)
        assertNull(left.role)
        assertEquals(4, mergeLeftCommunity(community(memberCount = 5, role = CommunityRole.MEMBER)).memberCount)

        assertEquals(CommunityRole.OWNER, mergeUpdatedCommunity(community(role = null)).role)
    }

    @Test
    fun `community list search and profile parsers accept camel pascal and snake payloads`() {
        val camel = parseCommunityListItem(
            Json.parseToJsonElement(
                """{"communityId":"c1","name":"Flora Studio","slug":"flora","memberCount":5,"avatarUuid":"a1","isPrivate":false,"role":"Owner"}""",
            ),
        )
        assertNotNull(camel)
        assertEquals("c1", camel?.communityId)
        assertEquals("Flora Studio", camel?.name)
        assertEquals(5, camel?.memberCount)
        assertEquals("a1", camel?.avatarUuid)
        assertEquals(CommunityRole.OWNER, camel?.role)
        assertEquals(false, camel?.isPrivate)

        val pascal = parseCommunityListItem(
            Json.parseToJsonElement(
                """{"CommunityId":"c2","Name":"Design","Slug":"design","MemberCount":"7","Role":"Member"}""",
            ),
        )
        assertEquals("c2", pascal?.communityId)
        assertEquals(0, pascal?.memberCount)
        assertEquals(CommunityRole.MEMBER, pascal?.role)

        val snake = parseCommunityListItem(
            Json.parseToJsonElement(
                """{"community_id":"c3","slug":"snake","member_count":3,"avatar_uuid":"a3","is_private":true}""",
            ),
        )
        assertEquals("c3", snake?.communityId)
        assertEquals("snake", snake?.name)
        assertEquals("a3", snake?.avatarUuid)
        assertEquals(0, snake?.memberCount)
        assertNull(snake?.isPrivate)

        assertNull(parseCommunityListItem(Json.parseToJsonElement("""{"slug":"no-id"}""")))
        assertNull(parseCommunityListItem(Json.parseToJsonElement("""{"communityId":"c4"}""")))
        assertNull(parseCommunityListItem(Json.parseToJsonElement("""[]""")))

        val wrapped = parseCommunityList(
            Json.parseToJsonElement("""{"items":[{"communityId":"c1","slug":"flora"},{"bad":true}]}"""),
        )
        assertEquals(1, wrapped.size)
        val pascalWrapped = parseCommunityList(
            Json.parseToJsonElement("""{"Items":[{"CommunityId":"c2","Slug":"design"}]}"""),
        )
        assertEquals(1, pascalWrapped.size)
        assertTrue(parseCommunityList(Json.parseToJsonElement("""[]""")).isEmpty())
        assertTrue(parseCommunityList(Json.parseToJsonElement("""{"items":null}""")).isEmpty())

        val search = parseCommunitySearch(
            Json.parseToJsonElement("""[{"communityId":"c1","slug":"flora"},{"nope":1}]"""),
        )
        assertEquals(1, search.size)
        assertTrue(parseCommunitySearch(Json.parseToJsonElement("""{"items":[{"communityId":"c1","slug":"flora"}]}""")).isEmpty())

        val profiles = parseProfileCommunityList(
            Json.parseToJsonElement("""[{"slug":"flora","name":"Flora Studio"},{"Slug":"design","Name":"Design"},{"slug":""}]"""),
        )
        assertEquals(listOf(ProfileCommunity("Flora Studio", "flora"), ProfileCommunity("Design", "design")), profiles)
        assertTrue(parseProfileCommunityList(Json.parseToJsonElement("""{"items":[]}""")).isEmpty())
    }

    @Test
    fun `community post parser reads counts media and video objects`() {
        val post = parseCommunityPost(
            Json.parseToJsonElement(
                """
                {
                  "postUuid": "p1",
                  "content": "Текст",
                  "createdAt": "2026-01-01T10:00:00Z",
                  "authorUserUuid": "u1",
                  "authorUsername": "@effka",
                  "authorDisplayName": "Эфа",
                  "authorAvatarUuid": "av1",
                  "commentsCount": 1,
                  "likesCount": 2,
                  "repostsCount": 3,
                  "viewsCount": 4,
                  "liked": true,
                  "reposted": false,
                  "imageUuids": ["i1", " ", null, 5],
                  "video": {"videoUuid": "v1", "status": "processing"}
                }
                """,
            ),
        )
        assertNotNull(post)
        assertEquals("p1", post?.postUuid)
        assertEquals("Текст", post?.content)
        assertEquals("u1", post?.authorUserUuid)
        assertEquals(1, post?.commentsCount)
        assertEquals(2, post?.likesCount)
        assertEquals(3, post?.repostsCount)
        assertEquals(4, post?.viewsCount)
        assertEquals(true, post?.liked)
        assertEquals(false, post?.reposted)
        assertEquals(listOf("i1"), post?.imageUuids)
        assertEquals("v1", post?.videoUuid)
        assertEquals("processing", post?.videoStatus)

        val pascal = parseCommunityPost(
            Json.parseToJsonElement(
                """{"PostUuid":"p2","Content":"Hi","CommentsCount":2,"LikesCount":3,"RepostsCount":4,"ViewsCount":5,"Liked":true,"Reposted":true,"ImageUuids":["i2"],"VideoUuid":"v2","VideoStatus":"ready"}""",
            ),
        )
        assertEquals("p2", pascal?.postUuid)
        assertEquals("ready", pascal?.videoStatus)
        assertEquals(listOf("i2"), pascal?.imageUuids)
        assertNull(parseCommunityPost(Json.parseToJsonElement("""{"content":"no id"}""")))

        val list = parseCommunityPostsList(
            Json.parseToJsonElement("""[{"postUuid":"p1"},{"bad":true}]"""),
        )
        assertEquals(1, list.size)
        assertTrue(parseCommunityPostsList(Json.parseToJsonElement("""{"items":[]}""")).isEmpty())
    }

    @Test
    fun `fixtures mirror the RN Flora Studio baselines`() {
        val studio = CommunitiesFixture.floraStudio()
        assertEquals("Flora Studio", studio.name)
        assertEquals("flora", studio.slug)
        assertEquals(5, studio.memberCount)
        assertEquals(CommunityRole.OWNER, studio.role)
        assertFalse(studio.isPrivate == true)

        assertEquals(CommunityTab.RECOMMENDED, CommunitiesFixture.initialTab(FloraShellFixture.Communities))
        assertEquals(CommunityTab.SUBSCRIPTIONS, CommunitiesFixture.initialTab(FloraShellFixture.CommunitiesSubscribed))
        assertEquals(CommunityTab.SUBSCRIPTIONS, CommunitiesFixture.initialTab(FloraShellFixture.CommunitiesSearchResults))
        assertEquals("", CommunitiesFixture.initialSearch(FloraShellFixture.Communities))
        assertEquals("flora", CommunitiesFixture.initialSearch(FloraShellFixture.CommunitiesSearchResults))
        assertTrue(CommunitiesFixture.initialCreateOpen(FloraShellFixture.CommunitiesCreateSheet))
        assertFalse(CommunitiesFixture.initialCreateOpen(FloraShellFixture.Communities))

        assertEquals(listOf(studio), CommunitiesFixture.search("flora"))
        assertTrue(CommunitiesFixture.search("other").isEmpty())
        assertTrue(CommunitiesFixture.recommended(FloraShellFixture.Communities).isEmpty())
        assertTrue(CommunitiesFixture.subscriptions(FloraShellFixture.CommunitiesSubscribed).isEmpty())

        val posts = CommunitiesFixture.posts(1_700_000_000_000L)
        assertEquals(2, posts.size)
        assertEquals(CommunitiesFixture.FirstPostUuid, posts[0].postUuid)

        assertEquals(studio, CommunitiesFixture.communityForSlug(""))
        assertEquals(studio, CommunitiesFixture.communityForSlug("flora"))
        assertNull(CommunitiesFixture.communityForSlug("missing"))

        val owner = CommunitiesFixture.settingsCommunity(FloraShellFixture.CommunitySettings)
        assertEquals(CommunityRole.OWNER, owner?.role)
        val member = CommunitiesFixture.settingsCommunity(FloraShellFixture.CommunitySettingsNoAccess)
        assertEquals(CommunityRole.MEMBER, member?.role)
        assertNull(CommunitiesFixture.settingsCommunity(FloraShellFixture.CommunitySettingsLoading))
        assertTrue(CommunitiesFixture.isHubFixture(FloraShellFixture.CommunitiesSearchResults))
        assertTrue(CommunitiesFixture.isCommunityFixture(FloraShellFixture.CommunitiesSearchResults))
        assertTrue(CommunitiesFixture.isCommunityFixture(FloraShellFixture.Community))
        assertTrue(CommunitiesFixture.isSettingsFixture(FloraShellFixture.CommunitySettings))
        assertFalse(CommunitiesFixture.isSettingsFixture(FloraShellFixture.Community))
    }

    @Test
    fun `communities strings are part of the generated catalog`() {
        val keys = listOf(
            "mobile.communities.title",
            "mobile.communities.empty_recommendations",
            "mobile.communities.empty_subscriptions",
            "mobile.communities.create_sheet.name_required",
            "mobile.communities.posts_forbidden",
            "mobile.community_settings.section_main",
            "mobile.community_settings.no_access",
            "mobile.shell.title.community_settings",
        )
        for (key in keys) {
            assertTrue("$key missing from generated keys", key in FloraI18nKeys.ALL_KEYS)
        }
        assertEquals(1184, FloraI18nKeys.ALL_KEYS.size)
    }
}
