package social.flora.mobile.feature.profile

import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import social.flora.mobile.feature.feed.FeedFixture
import social.flora.mobile.feature.feed.FeedPost
import social.flora.mobile.shell.FloraShellFixture

/**
 * Deterministic preview data for `profile` (own Эфа/@effka), `profile_bio_modal`
 * (own profile with the details modal open on the first frame) and
 * `profile_username` (other Алексей/@enalskiy). Any debug fixture renders the
 * offline profile data so drawer/people navigation stays deterministic; avatars
 * stay D7 placeholders.
 */
object ProfileFixture {
    const val OwnName: String = "Эфа"
    const val OwnUsername: String = "effka"
    const val OwnStatus: String = "Безумию нет предела"
    const val OwnUserUuid: String = "00000000-0000-4000-8000-000000000221"
    const val OwnFollowersCount: Int = 6
    const val OwnFollowingCount: Int = 5

    const val OtherName: String = "Алексей"
    const val OtherUsername: String = "enalskiy"
    const val OtherUserUuid: String = "00000000-0000-4000-8000-000000001001"
    const val OtherPostUuid: String = "00000000-0000-4000-8000-000000000231"

    /**
     * Other-profile post: the RN baseline renders 6 collapsed visual lines
     * (the truncation cut at the 6th line), while the full post stays long
     * enough to keep the «Показать полностью» toggle. Explicit newlines pin the
     * RN high-quality wrap; the 6th line ends with «на» so the word trim keeps
     * «ссылки» before the ellipsis.
     */
    const val OtherPostText: String =
        "Проверяю, что да как здесь\n" +
            "работает. О соцсети прочитал в\n" +
            "Хабре, решил попробовать.\n\n" +
            "Видео загрузить не смог\n" +
            "Проверю работают ли ссылки на\n" +
            "видео и фото, а также\n" +
            "другие разделы приложения."

    /** RN baseline: other profile post preview occupies this many visual lines. */
    const val OtherPostCollapsedLines: Int = 6

    private const val DAY_MS: Long = 24L * 60L * 60L * 1000L

    fun ownProfile(): PublicProfile = PublicProfile(
        userUuid = OwnUserUuid,
        username = OwnUsername,
        displayName = OwnName,
        status = OwnStatus,
        avatarUuid = null,
        followersCount = OwnFollowersCount,
        followingCount = OwnFollowingCount,
        isFollowingByMe = false,
        canMessageByMe = false,
        accountBlocked = false,
        isOnline = true,
    )

    fun otherProfile(): PublicProfile = PublicProfile(
        userUuid = OtherUserUuid,
        username = OtherUsername,
        displayName = OtherName,
        status = "",
        avatarUuid = null,
        followersCount = 0,
        followingCount = 0,
        isFollowingByMe = false,
        canMessageByMe = true,
        accountBlocked = false,
        isOnline = false,
    )

    /** Own-profile fixture post: the Эфа media post of dataset B (ratio 0.75). */
    fun ownPosts(): List<FeedPost> = listOf(FeedFixture.profilePost())

    /** Other-profile fixture post: text-only, 1 like, created 6 days ago. */
    fun otherPosts(nowMs: Long): List<FeedPost> = listOf(
        FeedPost(
            postUuid = OtherPostUuid,
            authorUserUuid = OtherUserUuid,
            authorUsername = OtherUsername,
            authorDisplayName = OtherName,
            authorAvatarUuid = null,
            authorAccountBlocked = false,
            communityUuid = null,
            communityName = null,
            communitySlug = null,
            communityAvatarUuid = null,
            text = OtherPostText,
            createdAt = isoUtc(nowMs - 6L * DAY_MS),
            likeCount = 1,
            commentCount = 0,
            repostCount = 0,
            viewCount = 0,
            likedByMe = false,
            repostedByMe = false,
            imageUuids = emptyList(),
            videoUuid = null,
            videoStatus = null,
        ),
    )

    /** Debug fixtures always render offline profile data. */
    fun isFixtureMode(fixture: FloraShellFixture): Boolean = fixture != FloraShellFixture.None

    /** `profile_bio_modal` starts with the details dialog open on the first frame. */
    fun initialDetailsOpen(fixture: FloraShellFixture): Boolean =
        fixture == FloraShellFixture.ProfileBioModal

    private fun isoUtc(millis: Long): String =
        SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.US).apply {
            timeZone = TimeZone.getTimeZone("UTC")
        }.format(Date(millis))
}
