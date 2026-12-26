package social.flora.mobile.feature.feed

import social.flora.mobile.shell.FloraShellFixture

/**
 * Deterministic posts matching the RN visual-parity baselines for the `feed`
 * surface. Used only with the debug extras `flora_shell_fixture=feed`,
 * `feed_scrolled`, `feed_menu_sheet`, `feed_after_scroll_media` and
 * `feed_lightbox`; the real API path stays default. Avatars and post media are
 * declared dynamic content (D7): the fixture renders initials and neutral
 * media placeholders.
 */
object FeedFixture {
    /**
     * Actions bar top of the first (media-only) post, in dp from the card top:
     * paddingTop 30 + avatar 45 + bodyMarginTop 5 + media 260 + media margin
     * bottom 15 + actionsBar marginTop 20.
     */
    const val Post0ActionsTopDp: Float = 375f

    /** RN `feed/default/flora|light` baseline: actions row top at 549 px (183 dp). */
    const val FeedTargetActionsTopDp: Float = 183f

    /** RN `feed/after_scroll/dark` baseline: actions row top at 202 px (67.33 dp). */
    const val ScrolledTargetActionsTopDp: Float = 202f / 3f

    /** RN `feed` baseline: collapsed post text displayed with the expand link. */
    const val StudioPostBaselineText: String =
        "Trellis v0.2.1-alpha  – \n" +
            "–  Новый релиз нашего графического движка в экосистеме Flora 🌿\n\n" +
            "Что нового в свежем альфа релизе?..."

    const val StudioPostText: String =
        "Trellis v0.2.1-alpha  – \n" +
            "–  Новый релиз нашего графического движка в экосистеме Flora 🌿\n\n" +
            "Что нового в свежем альфа релизе?\n" +
            "Подробности\n" +
            "Собрали список изменений и исправлений в этом выпуске."

    const val AestheticsPostText: String = "И тут тяжелые ботинки прошлись по асфальту"

    /** Current post of RN `feed/menu_sheet`: 8-line preview, 1 like, 08 Aug. */
    const val MenuSheetEffaPostBody: String =
        "«И, заглушая в своей душе отчаяние песнями, развратом и водкой, " +
            "побредут оторванные от мирного труда, от своих жен, матерей, детей  –  " +
            "люди, сотни тысяч простых, добрых людей с орудиями убийства в руках " +
            "туда, куда их погонят. Будут"

    const val MenuSheetEffaPostPreview: String = "$MenuSheetEffaPostBody..."

    /**
     * RN `ReactTextView` defaults to `BREAK_STRATEGY_HIGH_QUALITY`, while Compose
     * paragraphs wrap greedily; the baseline's 8 preview line breaks are pinned
     * as explicit newlines. The 8th line ends with a partial word after «Будут»
     * so `truncatePostText` trims the partial and keeps «Будут», matching the RN
     * mid-word line end.
     */
    const val MenuSheetEffaPostText: String =
        "«И, заглушая в своей душе\n" +
            "отчаяние песнями, развратом\n" +
            "и водкой, побредут оторванные\n" +
            "от мирного труда, от своих жен,\n" +
            "матерей, детей  –  люди, сотни\n" +
            "тысяч простых, добрых людей с\n" +
            "орудиями убийства в руках туда,\n" +
            "куда их погонят. Будут про\n" +
            "должаться ещё много лет, и никто не остановит их."

    /** Next post of RN `feed/menu_sheet`: 4-line preview with media placeholder. */
    const val MenuSheetVoidPostBody: String =
        "Очень любопытный проект. Впечатляет!\n\nХотел для своих родных"

    const val MenuSheetVoidPostPreview: String = "$MenuSheetVoidPostBody..."

    /** Same RN high-quality line break pinning as [MenuSheetEffaPostText]. */
    const val MenuSheetVoidPostText: String =
        "Очень любопытный проект.\n" +
            "Впечатляет!\n\n" +
            "Хотел для своих родных род\n" +
            "ственников и друзей, которых давно не видел, " +
            "и очень хотел бы снова увидеть всех."

    /**
     * Off-screen previous post of the `feed/menu_sheet` baseline: same 8-line
     * text-only height as the Эфа post so its actions row sits at 28 px and the
     * next card starts at 211 px after the 1046 px scroll offset.
     */
    const val MenuSheetPrevPostText: String = MenuSheetEffaPostText

    /** RN `feed/menu_sheet` account card fixture: «Эфа» / `@effka`. */
    const val MenuSheetAccountName: String = "Эфа"
    const val MenuSheetAccountHandle: String = "@effka"

    /** 8-line text-only card height: 1257 px at 3 px/dp (419 dp). */
    const val MenuSheetCardHeightPx: Int = 1257

    /** Scroll offset (px) into the previous post; puts Эфа at 211 px. */
    const val MenuSheetScrollOffsetPx: Int = 1046

    const val MenuSheetScrollOffsetDp: Float = MenuSheetScrollOffsetPx / 3f

    /** Media post UUID of dataset B (`feed_after_scroll_media`, `feed_lightbox`). */
    const val AfterScrollMediaEffaPostUuid: String =
        "00000000-0000-4000-8000-000000000121"

    /** RN baseline single-photo ratio of the Эфа post (`feed_post_images` 260×346.67 dp). */
    const val AfterScrollMediaEffaImageRatio: Float = 0.75f

    /** Two-image collage: 127×210 dp cells, 5 dp gap, 10 dp radius. */
    const val AfterScrollMediaCollageCellHeightDp: Float = 210f
    const val AfterScrollMediaCollageGapDp: Float = 5f

    /** Scroll offset (px) into the first post; puts the Эфа card top at −134 px. */
    const val AfterScrollMediaScrollOffsetPx: Int = 134

    const val AfterScrollMediaScrollOffsetDp: Float = AfterScrollMediaScrollOffsetPx / 3f

    /** RN `feed/after_scroll_media` / `feed/lightbox`: 4-line preview, kept with «...». */
    const val AfterScrollMediaEffaPostPreview: String =
        "\u2013\u00A0 Болото само себя не боится.\n\n" +
            "Хтонический ужас\u00A0 \u2013\u00A0 реакция живого на мертвое,..."

    /**
     * The RN high-quality wrap after «реакция» is pinned as an explicit newline,
     * and the 4th line ends with the partial word «лед» so `truncatePostText`
     * drops it, keeps «мертвое,» and appends `...` — matching the baseline
     * preview including the NBSP spacing around the dashes.
     */
    const val AfterScrollMediaEffaPostText: String =
        "\u2013\u00A0 Болото само себя не боится.\n\n" +
            "Хтонический ужас\u00A0 \u2013\u00A0 реакция\n" +
            "живого на мертвое, лед\n" +
            "енящий душу холод и древний страх перед мертвым болотом."

    private val posts: List<FeedPost> = listOf(
        FeedPost(
            postUuid = "00000000-0000-4000-8000-000000000101",
            authorUserUuid = "00000000-0000-4000-8000-000000000201",
            authorUsername = "flora",
            authorDisplayName = "Flora",
            authorAvatarUuid = null,
            authorAccountBlocked = false,
            communityUuid = "00000000-0000-4000-8000-000000000201",
            communityName = "Flora",
            communitySlug = "flora",
            communityAvatarUuid = null,
            text = "",
            createdAt = "2025-11-16T12:00:00Z",
            likeCount = 2,
            commentCount = 0,
            repostCount = 0,
            viewCount = 0,
            likedByMe = true,
            repostedByMe = false,
            imageUuids = listOf("00000000-0000-4000-8000-000000000301"),
            videoUuid = null,
            videoStatus = null,
        ),
        FeedPost(
            postUuid = "00000000-0000-4000-8000-000000000102",
            authorUserUuid = "00000000-0000-4000-8000-000000000202",
            authorUsername = "florastudio",
            authorDisplayName = "Flora Studio",
            authorAvatarUuid = null,
            authorAccountBlocked = false,
            communityUuid = "00000000-0000-4000-8000-000000000202",
            communityName = "Flora Studio",
            communitySlug = "flora-studio",
            communityAvatarUuid = null,
            text = StudioPostText,
            createdAt = "2025-11-01T12:00:00Z",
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
        FeedPost(
            postUuid = "00000000-0000-4000-8000-000000000103",
            authorUserUuid = "00000000-0000-4000-8000-000000000203",
            authorUsername = "aesthetics",
            authorDisplayName = "Aesthetics",
            authorAvatarUuid = null,
            authorAccountBlocked = false,
            communityUuid = "00000000-0000-4000-8000-000000000203",
            communityName = "Aesthetics",
            communitySlug = "aesthetics",
            communityAvatarUuid = null,
            text = AestheticsPostText,
            createdAt = "2025-10-20T12:00:00Z",
            likeCount = 0,
            commentCount = 0,
            repostCount = 0,
            viewCount = 0,
            likedByMe = false,
            repostedByMe = false,
            imageUuids = listOf("00000000-0000-4000-8000-000000000303"),
            videoUuid = null,
            videoStatus = null,
        ),
    )

    private val menuSheetPosts: List<FeedPost> = listOf(
        FeedPost(
            postUuid = "00000000-0000-4000-8000-000000000111",
            authorUserUuid = "00000000-0000-4000-8000-000000000211",
            authorUsername = "reader",
            authorDisplayName = "Читатель",
            authorAvatarUuid = null,
            authorAccountBlocked = false,
            communityUuid = null,
            communityName = null,
            communitySlug = null,
            communityAvatarUuid = null,
            text = MenuSheetPrevPostText,
            createdAt = "2025-08-14T12:00:00Z",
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
        FeedPost(
            postUuid = "00000000-0000-4000-8000-000000000112",
            authorUserUuid = "00000000-0000-4000-8000-000000000212",
            authorUsername = "effka",
            authorDisplayName = "Эфа",
            authorAvatarUuid = null,
            authorAccountBlocked = false,
            communityUuid = null,
            communityName = null,
            communitySlug = null,
            communityAvatarUuid = null,
            text = MenuSheetEffaPostText,
            createdAt = "2025-08-08T12:00:00Z",
            likeCount = 1,
            commentCount = 0,
            repostCount = 0,
            viewCount = 0,
            likedByMe = true,
            repostedByMe = false,
            imageUuids = emptyList(),
            videoUuid = null,
            videoStatus = null,
        ),
        FeedPost(
            postUuid = "00000000-0000-4000-8000-000000000113",
            authorUserUuid = "00000000-0000-4000-8000-000000000213",
            authorUsername = "void",
            authorDisplayName = "Void",
            authorAvatarUuid = null,
            authorAccountBlocked = false,
            communityUuid = null,
            communityName = null,
            communitySlug = null,
            communityAvatarUuid = null,
            text = MenuSheetVoidPostText,
            createdAt = "2025-08-05T12:00:00Z",
            likeCount = 0,
            commentCount = 0,
            repostCount = 0,
            viewCount = 0,
            likedByMe = false,
            repostedByMe = false,
            imageUuids = listOf("00000000-0000-4000-8000-000000000313"),
            videoUuid = null,
            videoStatus = null,
        ),
    )

    private val afterScrollMediaPosts: List<FeedPost> = listOf(
        FeedPost(
            postUuid = AfterScrollMediaEffaPostUuid,
            authorUserUuid = "00000000-0000-4000-8000-000000000221",
            authorUsername = "effka",
            authorDisplayName = "Эфа",
            authorAvatarUuid = null,
            authorAccountBlocked = false,
            communityUuid = null,
            communityName = null,
            communitySlug = null,
            communityAvatarUuid = null,
            text = AfterScrollMediaEffaPostText,
            createdAt = "2025-10-10T12:00:00Z",
            likeCount = 0,
            commentCount = 0,
            repostCount = 0,
            viewCount = 0,
            likedByMe = false,
            repostedByMe = false,
            imageUuids = listOf("00000000-0000-4000-8000-000000000321"),
            videoUuid = null,
            videoStatus = null,
        ),
        FeedPost(
            postUuid = "00000000-0000-4000-8000-000000000122",
            authorUserUuid = "00000000-0000-4000-8000-000000000222",
            authorUsername = "hellizart",
            authorDisplayName = "Hellizart",
            authorAvatarUuid = null,
            authorAccountBlocked = false,
            communityUuid = null,
            communityName = null,
            communitySlug = null,
            communityAvatarUuid = null,
            text = "Nya",
            createdAt = "2025-10-09T12:00:00Z",
            likeCount = 0,
            commentCount = 0,
            repostCount = 0,
            viewCount = 0,
            likedByMe = false,
            repostedByMe = false,
            imageUuids = listOf(
                "00000000-0000-4000-8000-000000000322",
                "00000000-0000-4000-8000-000000000323",
            ),
            videoUuid = null,
            videoStatus = null,
        ),
    )

    /**
     * Fixture list for both pager tabs; `feed_menu_sheet` and dataset B keep
     * their own data sets.
     */
    fun list(kind: FeedKind, fixture: FloraShellFixture = FloraShellFixture.Feed): List<FeedPost> =
        when (fixture) {
            FloraShellFixture.FeedMenuSheet -> menuSheetPosts
            FloraShellFixture.FeedAfterScrollMedia,
            FloraShellFixture.FeedLightbox,
            -> afterScrollMediaPosts
            else -> posts
        }

    /**
     * Initial LazyColumn offset (dp within the first post item) that places the
     * top fragment actions row at the baseline Y for [fixture]; null for real
     * (non-fixture) runs.
     */
    fun initialScrollOffsetDp(fixture: FloraShellFixture): Float? = when (fixture) {
        FloraShellFixture.Feed -> Post0ActionsTopDp - FeedTargetActionsTopDp
        FloraShellFixture.FeedScrolled -> Post0ActionsTopDp - ScrolledTargetActionsTopDp
        FloraShellFixture.FeedMenuSheet -> MenuSheetScrollOffsetDp
        FloraShellFixture.FeedAfterScrollMedia,
        FloraShellFixture.FeedLightbox,
        -> AfterScrollMediaScrollOffsetDp
        FloraShellFixture.FeedCompose,
        FloraShellFixture.FeedComposeMenu,
        -> 0f
        else -> null
    }

    /**
     * Known first-image ratio for a fixture post (the 0.75 portrait photo of
     * Эфа in dataset B); other posts keep the square 260×260 dp placeholder.
     */
    fun imageRatioFor(postUuid: String): Float? =
        if (postUuid == AfterScrollMediaEffaPostUuid) AfterScrollMediaEffaImageRatio else null

    /** Эфа media post of dataset B reused by the own-profile fixture (ratio 0.75). */
    fun profilePost(): FeedPost = afterScrollMediaPosts.first()

    /**
     * Viewer handle for own-post affordances in fixture states; null keeps
     * every fixture post foreign. Dataset B signs in as `hellizart` so the
     * post ⋮ menu exposes edit/delete on device smoke runs.
     */
    fun viewerUsernameFor(fixture: FloraShellFixture): String? = when (fixture) {
        FloraShellFixture.FeedAfterScrollMedia,
        FloraShellFixture.FeedLightbox,
        -> "hellizart"
        else -> null
    }
}
