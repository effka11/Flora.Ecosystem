package social.flora.mobile.feature.communities

import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import social.flora.mobile.shell.FloraShellFixture

/**
 * Deterministic preview data for the communities surfaces:
 * - `communities` (default recommendations empty),
 * - `communities_subscribed` (subscriptions empty),
 * - `communities_search_results` (query «flora» → Flora Studio),
 * - `communities_create_sheet` (creation sheet open on the hub),
 * - `community` (Flora Studio page),
 * - `community_settings` / `community_settings_no_access` /
 *   `community_settings_loading`.
 *
 * Avatars and media stay D7 placeholders: the fixture never touches the
 * network, and the real path loads the same DTOs through [CommunitiesApi].
 */
object CommunitiesFixture {
    const val FloraCommunityId: String = "00000000-0000-4000-8000-000000000301"
    const val FloraName: String = "Flora Studio"
    const val FloraSlug: String = "flora"
    const val FloraMemberCount: Int = 5

    const val ViewerUsername: String = "effka"
    const val ViewerUserUuid: String = "00000000-0000-4000-8000-000000000221"
    const val OtherUserUuid: String = "00000000-0000-4000-8000-000000001001"
    const val OtherUsername: String = "enalskiy"
    const val FirstPostUuid: String = "00000000-0000-4000-8000-000000000311"
    const val SecondPostUuid: String = "00000000-0000-4000-8000-000000000312"

    private const val HOUR_MS: Long = 60L * 60L * 1000L
    private const val DAY_MS: Long = 24L * HOUR_MS

    /** In-memory result of the fixture create sheet (fresh process per capture). */
    var createdCommunity: CommunityItem? = null

    fun isHubFixture(fixture: FloraShellFixture): Boolean = fixture in setOf(
        FloraShellFixture.Communities,
        FloraShellFixture.CommunitiesSubscribed,
        FloraShellFixture.CommunitiesSearchResults,
        FloraShellFixture.CommunitiesCreateSheet,
    )

    fun isCommunityFixture(fixture: FloraShellFixture): Boolean = fixture in setOf(
        FloraShellFixture.Community,
        FloraShellFixture.Communities,
        FloraShellFixture.CommunitiesSubscribed,
        FloraShellFixture.CommunitiesSearchResults,
        FloraShellFixture.CommunitiesCreateSheet,
    )

    fun isSettingsFixture(fixture: FloraShellFixture): Boolean = fixture in setOf(
        FloraShellFixture.CommunitySettings,
        FloraShellFixture.CommunitySettingsNoAccess,
        FloraShellFixture.CommunitySettingsLoading,
    )

    fun isFixtureMode(fixture: FloraShellFixture): Boolean =
        isHubFixture(fixture) || isCommunityFixture(fixture) || isSettingsFixture(fixture)

    fun initialTab(fixture: FloraShellFixture): CommunityTab = when (fixture) {
        FloraShellFixture.CommunitiesSubscribed,
        FloraShellFixture.CommunitiesSearchResults,
        -> CommunityTab.SUBSCRIPTIONS

        else -> CommunityTab.RECOMMENDED
    }

    fun initialSearch(fixture: FloraShellFixture): String =
        if (fixture == FloraShellFixture.CommunitiesSearchResults) "flora" else ""

    fun initialCreateOpen(fixture: FloraShellFixture): Boolean =
        fixture == FloraShellFixture.CommunitiesCreateSheet

    fun floraStudio(
        role: CommunityRole? = CommunityRole.OWNER,
        memberCount: Int = FloraMemberCount,
        isPrivate: Boolean = false,
    ): CommunityItem = CommunityItem(
        communityId = FloraCommunityId,
        name = FloraName,
        slug = FloraSlug,
        memberCount = memberCount,
        avatarUuid = null,
        isPrivate = isPrivate,
        role = role,
    )

    /** Hub recommendations pane: the default baseline renders the empty hint. */
    fun recommended(fixture: FloraShellFixture): List<CommunityItem> = emptyList()

    /** Hub subscriptions pane: the subscribed baseline renders the empty hint. */
    fun subscriptions(fixture: FloraShellFixture): List<CommunityItem> = emptyList()

    /** Hub search pane: «flora» resolves to the Flora Studio row. */
    fun search(query: String): List<CommunityItem> =
        filterCommunitySearch(query, listOf(floraStudio(role = CommunityRole.OWNER)))

    /** Community page model for the requested slug. */
    fun communityForSlug(slug: String): CommunityItem? {
        val created = createdCommunity
        if (created != null && created.slug == slug) return created
        return if (slug.isEmpty() || slug == FloraSlug) {
            floraStudio()
        } else {
            null
        }
    }

    /** Community page fixture posts: deterministic posts of Flora Studio. */
    fun posts(nowMs: Long): List<CommunityPost> = listOf(
        CommunityPost(
            postUuid = FirstPostUuid,
            content = "Первый пост Flora Studio: собираем идеи и макеты вместе.",
            createdAt = isoUtc(nowMs - 2L * HOUR_MS),
            authorUserUuid = ViewerUserUuid,
            authorUsername = ViewerUsername,
            authorDisplayName = "Эфа",
            authorAvatarUuid = null,
            commentsCount = 1,
            likesCount = 3,
            repostsCount = 0,
            viewsCount = 12,
            liked = false,
            reposted = false,
            imageUuids = emptyList(),
            videoUuid = null,
            videoStatus = null,
        ),
        CommunityPost(
            postUuid = SecondPostUuid,
            content = "Показываем, как устроены сообщества в Flora: подписки, посты и настройки.",
            createdAt = isoUtc(nowMs - 3L * DAY_MS),
            authorUserUuid = OtherUserUuid,
            authorUsername = OtherUsername,
            authorDisplayName = "Алексей",
            authorAvatarUuid = null,
            commentsCount = 0,
            likesCount = 1,
            repostsCount = 0,
            viewsCount = 5,
            liked = false,
            reposted = false,
            imageUuids = emptyList(),
            videoUuid = null,
            videoStatus = null,
        ),
    )

    /** Settings screen fixture model (null only for the loading fixture). */
    fun settingsCommunity(fixture: FloraShellFixture): CommunityItem? = when (fixture) {
        FloraShellFixture.CommunitySettingsLoading -> null
        FloraShellFixture.CommunitySettingsNoAccess -> floraStudio(role = CommunityRole.MEMBER)
        else -> floraStudio()
    }

    private fun isoUtc(millis: Long): String =
        SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.US).apply {
            timeZone = TimeZone.getTimeZone("UTC")
        }.format(Date(millis))
}
