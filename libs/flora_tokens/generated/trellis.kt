// Generated from design/layout SoT by flora-tokens; do not edit.

package social.flora.tokens

object FloraTrellis {
    data class Box(
        val platform: String,
        val surface: String,
        val id: String,
        val parent: String?,
        val kind: String,
        val anchorLeft: Int?,
        val anchorTop: Int?,
        val anchorRight: Int?,
        val anchorBottom: Int?,
        val sizeWidth: Int?,
        val sizeHeight: Int?,
        val gap: Int,
        val repeatAxis: String?,
        val repeatItem: String?,
        val repeatItemH: Int?,
        val repeatGap: Int?,
        val repeatFill: Boolean?,
        val nudgeLeft: Int,
        val nudgeTop: Int,
        val nudgeRight: Int,
        val nudgeBottom: Int,
        val cellsLeft: Int?,
        val cellsTop: Int?,
        val cellsRight: Int?,
        val cellsBottom: Int?,
    )

    val boxes: List<Box> = buildList {
        addAll(boxesChunk0())
        addAll(boxesChunk1())
        addAll(boxesChunk2())
        addAll(boxesChunk3())
        addAll(boxesChunk4())
        addAll(boxesChunk5())
        addAll(boxesChunk6())
        addAll(boxesChunk7())
        addAll(boxesChunk8())
        addAll(boxesChunk9())
        addAll(boxesChunk10())
        addAll(boxesChunk11())
        addAll(boxesChunk12())
        addAll(boxesChunk13())
        addAll(boxesChunk14())
        addAll(boxesChunk15())
        addAll(boxesChunk16())
        addAll(boxesChunk17())
        addAll(boxesChunk18())
        addAll(boxesChunk19())
        addAll(boxesChunk20())
        addAll(boxesChunk21())
        addAll(boxesChunk22())
    }

    fun box(platform: String, surface: String, id: String): Box? =
        boxes.firstOrNull { it.platform == platform && it.surface == surface && it.id == id }

    object Web {
        object Communities {
            val title: Box get() = FloraTrellis.box("web", "communities", "title")!!
            val empty: Box get() = FloraTrellis.box("web", "communities", "empty")!!
            val list: Box get() = FloraTrellis.box("web", "communities", "list")!!
            val card: Box get() = FloraTrellis.box("web", "communities", "card")!!
            val own: Box get() = FloraTrellis.box("web", "communities", "own")!!
        }
        object CommunitiesOwn {
            val title: Box get() = FloraTrellis.box("web", "communities_own", "title")!!
            val empty: Box get() = FloraTrellis.box("web", "communities_own", "empty")!!
        }
        object Community {
            val title: Box get() = FloraTrellis.box("web", "community", "title")!!
            val members: Box get() = FloraTrellis.box("web", "community", "members")!!
            val privacy: Box get() = FloraTrellis.box("web", "community", "privacy")!!
            val back: Box get() = FloraTrellis.box("web", "community", "back")!!
        }
        object CommunitySettings {
            val title: Box get() = FloraTrellis.box("web", "community_settings", "title")!!
            val tabs: Box get() = FloraTrellis.box("web", "community_settings", "tabs")!!
            val generalHeading: Box get() = FloraTrellis.box("web", "community_settings", "general_heading")!!
            val generalFields: Box get() = FloraTrellis.box("web", "community_settings", "general_fields")!!
            val privacyHeading: Box get() = FloraTrellis.box("web", "community_settings", "privacy_heading")!!
            val privacyCard: Box get() = FloraTrellis.box("web", "community_settings", "privacy_card")!!
            val dangerHeading: Box get() = FloraTrellis.box("web", "community_settings", "danger_heading")!!
            val dangerHint: Box get() = FloraTrellis.box("web", "community_settings", "danger_hint")!!
            val dangerAction: Box get() = FloraTrellis.box("web", "community_settings", "danger_action")!!
            val back: Box get() = FloraTrellis.box("web", "community_settings", "back")!!
        }
        object Compose {
            val title: Box get() = FloraTrellis.box("web", "compose", "title")!!
            val intro: Box get() = FloraTrellis.box("web", "compose", "intro")!!
            val form: Box get() = FloraTrellis.box("web", "compose", "form")!!
            val cancel: Box get() = FloraTrellis.box("web", "compose", "cancel")!!
        }
        object Download {
            val title: Box get() = FloraTrellis.box("web", "download", "title")!!
            val intro: Box get() = FloraTrellis.box("web", "download", "intro")!!
            val cta: Box get() = FloraTrellis.box("web", "download", "cta")!!
            val meta: Box get() = FloraTrellis.box("web", "download", "meta")!!
            val versionsHeading: Box get() = FloraTrellis.box("web", "download", "versions_heading")!!
            val versionsList: Box get() = FloraTrellis.box("web", "download", "versions_list")!!
            val version: Box get() = FloraTrellis.box("web", "download", "version")!!
        }
        object Feed {
            val title: Box get() = FloraTrellis.box("web", "feed", "title")!!
            val intro: Box get() = FloraTrellis.box("web", "feed", "intro")!!
            val compose: Box get() = FloraTrellis.box("web", "feed", "compose")!!
            val list: Box get() = FloraTrellis.box("web", "feed", "list")!!
            val post: Box get() = FloraTrellis.box("web", "feed", "post")!!
            val pagination: Box get() = FloraTrellis.box("web", "feed", "pagination")!!
        }
        object FeedCompose {
            val title: Box get() = FloraTrellis.box("web", "feed_compose", "title")!!
            val intro: Box get() = FloraTrellis.box("web", "feed_compose", "intro")!!
            val form: Box get() = FloraTrellis.box("web", "feed_compose", "form")!!
            val cancel: Box get() = FloraTrellis.box("web", "feed_compose", "cancel")!!
        }
        object Login {
            val title: Box get() = FloraTrellis.box("web", "login", "title")!!
            val intro: Box get() = FloraTrellis.box("web", "login", "intro")!!
            val form: Box get() = FloraTrellis.box("web", "login", "form")!!
        }
        object Messages {
            val title: Box get() = FloraTrellis.box("web", "messages", "title")!!
            val search: Box get() = FloraTrellis.box("web", "messages", "search")!!
            val sort: Box get() = FloraTrellis.box("web", "messages", "sort")!!
            val filter: Box get() = FloraTrellis.box("web", "messages", "filter")!!
            val folders: Box get() = FloraTrellis.box("web", "messages", "folders")!!
            val empty: Box get() = FloraTrellis.box("web", "messages", "empty")!!
        }
        object Music {
            val title: Box get() = FloraTrellis.box("web", "music", "title")!!
            val search: Box get() = FloraTrellis.box("web", "music", "search")!!
            val tabs: Box get() = FloraTrellis.box("web", "music", "tabs")!!
            val genresHeading: Box get() = FloraTrellis.box("web", "music", "genres_heading")!!
            val genres: Box get() = FloraTrellis.box("web", "music", "genres")!!
            val genre: Box get() = FloraTrellis.box("web", "music", "genre")!!
        }
        object MusicArtist {
            val kicker: Box get() = FloraTrellis.box("web", "music_artist", "kicker")!!
            val title: Box get() = FloraTrellis.box("web", "music_artist", "title")!!
            val meta: Box get() = FloraTrellis.box("web", "music_artist", "meta")!!
            val actions: Box get() = FloraTrellis.box("web", "music_artist", "actions")!!
            val divider: Box get() = FloraTrellis.box("web", "music_artist", "divider")!!
            val tracks: Box get() = FloraTrellis.box("web", "music_artist", "tracks")!!
            val track: Box get() = FloraTrellis.box("web", "music_artist", "track")!!
        }
        object MusicGenre {
            val title: Box get() = FloraTrellis.box("web", "music_genre", "title")!!
            val chips: Box get() = FloraTrellis.box("web", "music_genre", "chips")!!
            val chip: Box get() = FloraTrellis.box("web", "music_genre", "chip")!!
            val popular: Box get() = FloraTrellis.box("web", "music_genre", "popular")!!
            val fresh: Box get() = FloraTrellis.box("web", "music_genre", "fresh")!!
        }
        object MusicPlaylist {
            val cover: Box get() = FloraTrellis.box("web", "music_playlist", "cover")!!
            val kicker: Box get() = FloraTrellis.box("web", "music_playlist", "kicker")!!
            val title: Box get() = FloraTrellis.box("web", "music_playlist", "title")!!
            val meta: Box get() = FloraTrellis.box("web", "music_playlist", "meta")!!
            val actions: Box get() = FloraTrellis.box("web", "music_playlist", "actions")!!
            val divider: Box get() = FloraTrellis.box("web", "music_playlist", "divider")!!
            val tracks: Box get() = FloraTrellis.box("web", "music_playlist", "tracks")!!
            val track: Box get() = FloraTrellis.box("web", "music_playlist", "track")!!
        }
        object MusicSubgenre {
            val title: Box get() = FloraTrellis.box("web", "music_subgenre", "title")!!
            val chips: Box get() = FloraTrellis.box("web", "music_subgenre", "chips")!!
            val chip: Box get() = FloraTrellis.box("web", "music_subgenre", "chip")!!
            val popular: Box get() = FloraTrellis.box("web", "music_subgenre", "popular")!!
            val fresh: Box get() = FloraTrellis.box("web", "music_subgenre", "fresh")!!
        }
        object Notifications {
            val title: Box get() = FloraTrellis.box("web", "notifications", "title")!!
            val intro: Box get() = FloraTrellis.box("web", "notifications", "intro")!!
            val unread: Box get() = FloraTrellis.box("web", "notifications", "unread")!!
            val list: Box get() = FloraTrellis.box("web", "notifications", "list")!!
            val notification: Box get() = FloraTrellis.box("web", "notifications", "notification")!!
        }
        object People {
            val title: Box get() = FloraTrellis.box("web", "people", "title")!!
            val intro: Box get() = FloraTrellis.box("web", "people", "intro")!!
            val search: Box get() = FloraTrellis.box("web", "people", "search")!!
            val summary: Box get() = FloraTrellis.box("web", "people", "summary")!!
            val list: Box get() = FloraTrellis.box("web", "people", "list")!!
            val person: Box get() = FloraTrellis.box("web", "people", "person")!!
        }
        object Profile {
            val avatar: Box get() = FloraTrellis.box("web", "profile", "avatar")!!
            val title: Box get() = FloraTrellis.box("web", "profile", "title")!!
            val handle: Box get() = FloraTrellis.box("web", "profile", "handle")!!
            val bio: Box get() = FloraTrellis.box("web", "profile", "bio")!!
            val postsHeading: Box get() = FloraTrellis.box("web", "profile", "posts_heading")!!
            val list: Box get() = FloraTrellis.box("web", "profile", "list")!!
            val profilePost: Box get() = FloraTrellis.box("web", "profile", "profile_post")!!
            val links: Box get() = FloraTrellis.box("web", "profile", "links")!!
            val back: Box get() = FloraTrellis.box("web", "profile", "back")!!
        }
        object ProfileUsername {
            val avatar: Box get() = FloraTrellis.box("web", "profile_username", "avatar")!!
            val title: Box get() = FloraTrellis.box("web", "profile_username", "title")!!
            val handle: Box get() = FloraTrellis.box("web", "profile_username", "handle")!!
            val bio: Box get() = FloraTrellis.box("web", "profile_username", "bio")!!
            val postsHeading: Box get() = FloraTrellis.box("web", "profile_username", "posts_heading")!!
            val list: Box get() = FloraTrellis.box("web", "profile_username", "list")!!
            val profilePost: Box get() = FloraTrellis.box("web", "profile_username", "profile_post")!!
            val back: Box get() = FloraTrellis.box("web", "profile_username", "back")!!
        }
        object Rules {
            val title: Box get() = FloraTrellis.box("web", "rules", "title")!!
            val intro: Box get() = FloraTrellis.box("web", "rules", "intro")!!
            val list: Box get() = FloraTrellis.box("web", "rules", "list")!!
            val rule: Box get() = FloraTrellis.box("web", "rules", "rule")!!
        }
        object Settings {
            val title: Box get() = FloraTrellis.box("web", "settings", "title")!!
            val intro: Box get() = FloraTrellis.box("web", "settings", "intro")!!
            val alerts: Box get() = FloraTrellis.box("web", "settings", "alerts")!!
            val securityHeading: Box get() = FloraTrellis.box("web", "settings", "security_heading")!!
            val securityIntro: Box get() = FloraTrellis.box("web", "settings", "security_intro")!!
            val setup: Box get() = FloraTrellis.box("web", "settings", "setup")!!
            val disable: Box get() = FloraTrellis.box("web", "settings", "disable")!!
            val back: Box get() = FloraTrellis.box("web", "settings", "back")!!
        }
    }
    object Gov {
        object Circles {
            val content: Box get() = FloraTrellis.box("gov", "circles", "content")!!
            val title: Box get() = FloraTrellis.box("gov", "circles", "title")!!
            val block1: Box get() = FloraTrellis.box("gov", "circles", "block1")!!
        }
        object Constitution {
            val content: Box get() = FloraTrellis.box("gov", "constitution", "content")!!
            val title: Box get() = FloraTrellis.box("gov", "constitution", "title")!!
            val block1: Box get() = FloraTrellis.box("gov", "constitution", "block1")!!
            val block2: Box get() = FloraTrellis.box("gov", "constitution", "block2")!!
            val block3: Box get() = FloraTrellis.box("gov", "constitution", "block3")!!
            val block3Item: Box get() = FloraTrellis.box("gov", "constitution", "block3_item")!!
            val block4: Box get() = FloraTrellis.box("gov", "constitution", "block4")!!
            val block5: Box get() = FloraTrellis.box("gov", "constitution", "block5")!!
            val block6: Box get() = FloraTrellis.box("gov", "constitution", "block6")!!
            val block6Item: Box get() = FloraTrellis.box("gov", "constitution", "block6_item")!!
            val block7: Box get() = FloraTrellis.box("gov", "constitution", "block7")!!
            val block8: Box get() = FloraTrellis.box("gov", "constitution", "block8")!!
            val block9: Box get() = FloraTrellis.box("gov", "constitution", "block9")!!
            val block10: Box get() = FloraTrellis.box("gov", "constitution", "block10")!!
        }
        object Journal {
            val content: Box get() = FloraTrellis.box("gov", "journal", "content")!!
            val title: Box get() = FloraTrellis.box("gov", "journal", "title")!!
            val block1: Box get() = FloraTrellis.box("gov", "journal", "block1")!!
        }
        object Login {
            val content: Box get() = FloraTrellis.box("gov", "login", "content")!!
            val title: Box get() = FloraTrellis.box("gov", "login", "title")!!
            val intro: Box get() = FloraTrellis.box("gov", "login", "intro")!!
            val form: Box get() = FloraTrellis.box("gov", "login", "form")!!
        }
        object Moderation {
            val content: Box get() = FloraTrellis.box("gov", "moderation", "content")!!
            val title: Box get() = FloraTrellis.box("gov", "moderation", "title")!!
            val block1: Box get() = FloraTrellis.box("gov", "moderation", "block1")!!
            val block2: Box get() = FloraTrellis.box("gov", "moderation", "block2")!!
            val block3: Box get() = FloraTrellis.box("gov", "moderation", "block3")!!
            val block3Item: Box get() = FloraTrellis.box("gov", "moderation", "block3_item")!!
            val block4: Box get() = FloraTrellis.box("gov", "moderation", "block4")!!
            val block5: Box get() = FloraTrellis.box("gov", "moderation", "block5")!!
            val block5Item: Box get() = FloraTrellis.box("gov", "moderation", "block5_item")!!
            val block6: Box get() = FloraTrellis.box("gov", "moderation", "block6")!!
            val block7: Box get() = FloraTrellis.box("gov", "moderation", "block7")!!
            val block7Item: Box get() = FloraTrellis.box("gov", "moderation", "block7_item")!!
            val block8: Box get() = FloraTrellis.box("gov", "moderation", "block8")!!
            val block9: Box get() = FloraTrellis.box("gov", "moderation", "block9")!!
            val block9Item: Box get() = FloraTrellis.box("gov", "moderation", "block9_item")!!
            val block10: Box get() = FloraTrellis.box("gov", "moderation", "block10")!!
            val block11: Box get() = FloraTrellis.box("gov", "moderation", "block11")!!
            val block12: Box get() = FloraTrellis.box("gov", "moderation", "block12")!!
            val block13: Box get() = FloraTrellis.box("gov", "moderation", "block13")!!
            val block13Item: Box get() = FloraTrellis.box("gov", "moderation", "block13_item")!!
        }
        object Overview {
            val content: Box get() = FloraTrellis.box("gov", "overview", "content")!!
            val title: Box get() = FloraTrellis.box("gov", "overview", "title")!!
            val block1: Box get() = FloraTrellis.box("gov", "overview", "block1")!!
            val block2: Box get() = FloraTrellis.box("gov", "overview", "block2")!!
            val block3: Box get() = FloraTrellis.box("gov", "overview", "block3")!!
        }
        object Proposals {
            val content: Box get() = FloraTrellis.box("gov", "proposals", "content")!!
            val title: Box get() = FloraTrellis.box("gov", "proposals", "title")!!
            val block1: Box get() = FloraTrellis.box("gov", "proposals", "block1")!!
        }
        object Sortition {
            val content: Box get() = FloraTrellis.box("gov", "sortition", "content")!!
            val title: Box get() = FloraTrellis.box("gov", "sortition", "title")!!
            val block1: Box get() = FloraTrellis.box("gov", "sortition", "block1")!!
        }
        object Treasury {
            val content: Box get() = FloraTrellis.box("gov", "treasury", "content")!!
            val title: Box get() = FloraTrellis.box("gov", "treasury", "title")!!
            val block1: Box get() = FloraTrellis.box("gov", "treasury", "block1")!!
        }
    }
    object Mobile {
        object Communities {
            val topBar: Box get() = FloraTrellis.box("mobile", "communities", "top_bar")!!
            val topBarMenu: Box get() = FloraTrellis.box("mobile", "communities", "top_bar_menu")!!
            val topBarTitle: Box get() = FloraTrellis.box("mobile", "communities", "top_bar_title")!!
            val topBarSearchButton: Box get() = FloraTrellis.box("mobile", "communities", "top_bar_search_button")!!
            val topBarCreateButton: Box get() = FloraTrellis.box("mobile", "communities", "top_bar_create_button")!!
            val searchBar: Box get() = FloraTrellis.box("mobile", "communities", "search_bar")!!
            val searchIcon: Box get() = FloraTrellis.box("mobile", "communities", "search_icon")!!
            val searchInput: Box get() = FloraTrellis.box("mobile", "communities", "search_input")!!
            val searchClearButton: Box get() = FloraTrellis.box("mobile", "communities", "search_clear_button")!!
            val statusBarFill: Box get() = FloraTrellis.box("mobile", "communities", "status_bar_fill")!!
            val communitiesTabs: Box get() = FloraTrellis.box("mobile", "communities", "communities_tabs")!!
            val tabRecommendations: Box get() = FloraTrellis.box("mobile", "communities", "tab_recommendations")!!
            val tabSubscriptions: Box get() = FloraTrellis.box("mobile", "communities", "tab_subscriptions")!!
            val tabIndicator: Box get() = FloraTrellis.box("mobile", "communities", "tab_indicator")!!
            val communitiesList: Box get() = FloraTrellis.box("mobile", "communities", "communities_list")!!
            val communityRow: Box get() = FloraTrellis.box("mobile", "communities", "community_row")!!
            val communityAvatar: Box get() = FloraTrellis.box("mobile", "communities", "community_avatar")!!
            val communityBody: Box get() = FloraTrellis.box("mobile", "communities", "community_body")!!
            val communityName: Box get() = FloraTrellis.box("mobile", "communities", "community_name")!!
            val communityMembers: Box get() = FloraTrellis.box("mobile", "communities", "community_members")!!
            val communityActionButton: Box get() = FloraTrellis.box("mobile", "communities", "community_action_button")!!
            val empty: Box get() = FloraTrellis.box("mobile", "communities", "empty")!!
            val createCommunitySheet: Box get() = FloraTrellis.box("mobile", "communities", "create_community_sheet")!!
            val createHeader: Box get() = FloraTrellis.box("mobile", "communities", "create_header")!!
            val createClose: Box get() = FloraTrellis.box("mobile", "communities", "create_close")!!
            val createTitle: Box get() = FloraTrellis.box("mobile", "communities", "create_title")!!
            val createSubmit: Box get() = FloraTrellis.box("mobile", "communities", "create_submit")!!
            val createForm: Box get() = FloraTrellis.box("mobile", "communities", "create_form")!!
            val nameField: Box get() = FloraTrellis.box("mobile", "communities", "name_field")!!
            val slugField: Box get() = FloraTrellis.box("mobile", "communities", "slug_field")!!
            val publicSwitchRow: Box get() = FloraTrellis.box("mobile", "communities", "public_switch_row")!!
            val createError: Box get() = FloraTrellis.box("mobile", "communities", "create_error")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "communities", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "communities", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "communities", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "communities", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "communities", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "communities", "tab_profile")!!
        }
        object Community {
            val topBar: Box get() = FloraTrellis.box("mobile", "community", "top_bar")!!
            val header: Box get() = FloraTrellis.box("mobile", "community", "header")!!
            val headerCover: Box get() = FloraTrellis.box("mobile", "community", "header_cover")!!
            val headerAvatar: Box get() = FloraTrellis.box("mobile", "community", "header_avatar")!!
            val headerName: Box get() = FloraTrellis.box("mobile", "community", "header_name")!!
            val headerMembers: Box get() = FloraTrellis.box("mobile", "community", "header_members")!!
            val headerActions: Box get() = FloraTrellis.box("mobile", "community", "header_actions")!!
            val composeButton: Box get() = FloraTrellis.box("mobile", "community", "compose_button")!!
            val settingsButton: Box get() = FloraTrellis.box("mobile", "community", "settings_button")!!
            val communityPosts: Box get() = FloraTrellis.box("mobile", "community", "community_posts")!!
            val postCard: Box get() = FloraTrellis.box("mobile", "community", "post_card")!!
            val postAvatar: Box get() = FloraTrellis.box("mobile", "community", "post_avatar")!!
            val postBody: Box get() = FloraTrellis.box("mobile", "community", "post_body")!!
            val postHeader: Box get() = FloraTrellis.box("mobile", "community", "post_header")!!
            val postAuthor: Box get() = FloraTrellis.box("mobile", "community", "post_author")!!
            val postHandle: Box get() = FloraTrellis.box("mobile", "community", "post_handle")!!
            val postMoreButton: Box get() = FloraTrellis.box("mobile", "community", "post_more_button")!!
            val postText: Box get() = FloraTrellis.box("mobile", "community", "post_text")!!
            val postMedia: Box get() = FloraTrellis.box("mobile", "community", "post_media")!!
            val postActions: Box get() = FloraTrellis.box("mobile", "community", "post_actions")!!
            val postLike: Box get() = FloraTrellis.box("mobile", "community", "post_like")!!
            val postComment: Box get() = FloraTrellis.box("mobile", "community", "post_comment")!!
            val postRepost: Box get() = FloraTrellis.box("mobile", "community", "post_repost")!!
            val postTime: Box get() = FloraTrellis.box("mobile", "community", "post_time")!!
            val empty: Box get() = FloraTrellis.box("mobile", "community", "empty")!!
            val editPostSheet: Box get() = FloraTrellis.box("mobile", "community", "edit_post_sheet")!!
            val editPostHeader: Box get() = FloraTrellis.box("mobile", "community", "edit_post_header")!!
            val editPostBody: Box get() = FloraTrellis.box("mobile", "community", "edit_post_body")!!
            val editPostToolbar: Box get() = FloraTrellis.box("mobile", "community", "edit_post_toolbar")!!
            val lightboxOverlay: Box get() = FloraTrellis.box("mobile", "community", "lightbox_overlay")!!
            val lightboxImage: Box get() = FloraTrellis.box("mobile", "community", "lightbox_image")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "community", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "community", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "community", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "community", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "community", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "community", "tab_profile")!!
        }
        object CommunitySettings {
            val topBar: Box get() = FloraTrellis.box("mobile", "community_settings", "top_bar")!!
            val topBarBack: Box get() = FloraTrellis.box("mobile", "community_settings", "top_bar_back")!!
            val topBarTitle: Box get() = FloraTrellis.box("mobile", "community_settings", "top_bar_title")!!
            val settingsContent: Box get() = FloraTrellis.box("mobile", "community_settings", "settings_content")!!
            val sectionMain: Box get() = FloraTrellis.box("mobile", "community_settings", "section_main")!!
            val sectionMainTitle: Box get() = FloraTrellis.box("mobile", "community_settings", "section_main_title")!!
            val avatarRow: Box get() = FloraTrellis.box("mobile", "community_settings", "avatar_row")!!
            val communityAvatar: Box get() = FloraTrellis.box("mobile", "community_settings", "community_avatar")!!
            val avatarHint: Box get() = FloraTrellis.box("mobile", "community_settings", "avatar_hint")!!
            val nameField: Box get() = FloraTrellis.box("mobile", "community_settings", "name_field")!!
            val nameLabel: Box get() = FloraTrellis.box("mobile", "community_settings", "name_label")!!
            val nameInput: Box get() = FloraTrellis.box("mobile", "community_settings", "name_input")!!
            val slugField: Box get() = FloraTrellis.box("mobile", "community_settings", "slug_field")!!
            val slugLabel: Box get() = FloraTrellis.box("mobile", "community_settings", "slug_label")!!
            val slugInput: Box get() = FloraTrellis.box("mobile", "community_settings", "slug_input")!!
            val slugHint: Box get() = FloraTrellis.box("mobile", "community_settings", "slug_hint")!!
            val sectionPrivacy: Box get() = FloraTrellis.box("mobile", "community_settings", "section_privacy")!!
            val sectionPrivacyTitle: Box get() = FloraTrellis.box("mobile", "community_settings", "section_privacy_title")!!
            val privacyRow: Box get() = FloraTrellis.box("mobile", "community_settings", "privacy_row")!!
            val privacyTitle: Box get() = FloraTrellis.box("mobile", "community_settings", "privacy_title")!!
            val privacyDesc: Box get() = FloraTrellis.box("mobile", "community_settings", "privacy_desc")!!
            val privacySwitch: Box get() = FloraTrellis.box("mobile", "community_settings", "privacy_switch")!!
            val saveButton: Box get() = FloraTrellis.box("mobile", "community_settings", "save_button")!!
            val sectionDanger: Box get() = FloraTrellis.box("mobile", "community_settings", "section_danger")!!
            val sectionDangerTitle: Box get() = FloraTrellis.box("mobile", "community_settings", "section_danger_title")!!
            val dangerHint: Box get() = FloraTrellis.box("mobile", "community_settings", "danger_hint")!!
            val confirmField: Box get() = FloraTrellis.box("mobile", "community_settings", "confirm_field")!!
            val confirmLabel: Box get() = FloraTrellis.box("mobile", "community_settings", "confirm_label")!!
            val confirmInput: Box get() = FloraTrellis.box("mobile", "community_settings", "confirm_input")!!
            val deleteButton: Box get() = FloraTrellis.box("mobile", "community_settings", "delete_button")!!
            val noAccessOverlay: Box get() = FloraTrellis.box("mobile", "community_settings", "no_access_overlay")!!
            val message: Box get() = FloraTrellis.box("mobile", "community_settings", "message")!!
            val back: Box get() = FloraTrellis.box("mobile", "community_settings", "back")!!
            val loadingOverlay: Box get() = FloraTrellis.box("mobile", "community_settings", "loading_overlay")!!
            val loadingIndicator: Box get() = FloraTrellis.box("mobile", "community_settings", "loading_indicator")!!
        }
        object CompleteProfile {
            val topBar: Box get() = FloraTrellis.box("mobile", "complete_profile", "top_bar")!!
            val authContent: Box get() = FloraTrellis.box("mobile", "complete_profile", "auth_content")!!
            val logo: Box get() = FloraTrellis.box("mobile", "complete_profile", "logo")!!
            val authForm: Box get() = FloraTrellis.box("mobile", "complete_profile", "auth_form")!!
            val nameField: Box get() = FloraTrellis.box("mobile", "complete_profile", "name_field")!!
            val usernameField: Box get() = FloraTrellis.box("mobile", "complete_profile", "username_field")!!
            val submit: Box get() = FloraTrellis.box("mobile", "complete_profile", "submit")!!
            val backLink: Box get() = FloraTrellis.box("mobile", "complete_profile", "back_link")!!
            val busyOverlay: Box get() = FloraTrellis.box("mobile", "complete_profile", "busy_overlay")!!
            val busyIndicator: Box get() = FloraTrellis.box("mobile", "complete_profile", "busy_indicator")!!
            val error: Box get() = FloraTrellis.box("mobile", "complete_profile", "error")!!
            val errorText: Box get() = FloraTrellis.box("mobile", "complete_profile", "error_text")!!
        }
        object Contribute {
            val topBar: Box get() = FloraTrellis.box("mobile", "contribute", "top_bar")!!
            val menuButton: Box get() = FloraTrellis.box("mobile", "contribute", "menu_button")!!
            val title: Box get() = FloraTrellis.box("mobile", "contribute", "title")!!
            val tabs: Box get() = FloraTrellis.box("mobile", "contribute", "tabs")!!
            val tabDevelopment: Box get() = FloraTrellis.box("mobile", "contribute", "tab_development")!!
            val tabDonations: Box get() = FloraTrellis.box("mobile", "contribute", "tab_donations")!!
            val tabIndicator: Box get() = FloraTrellis.box("mobile", "contribute", "tab_indicator")!!
            val content: Box get() = FloraTrellis.box("mobile", "contribute", "content")!!
            val copyBlock: Box get() = FloraTrellis.box("mobile", "contribute", "copy_block")!!
            val leadText: Box get() = FloraTrellis.box("mobile", "contribute", "lead_text")!!
            val noteText: Box get() = FloraTrellis.box("mobile", "contribute", "note_text")!!
            val actionButton: Box get() = FloraTrellis.box("mobile", "contribute", "action_button")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "contribute", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "contribute", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "contribute", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "contribute", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "contribute", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "contribute", "tab_profile")!!
        }
        object Feed {
            val topBar: Box get() = FloraTrellis.box("mobile", "feed", "top_bar")!!
            val topBarMenu: Box get() = FloraTrellis.box("mobile", "feed", "top_bar_menu")!!
            val topBarTitle: Box get() = FloraTrellis.box("mobile", "feed", "top_bar_title")!!
            val topBarSearchButton: Box get() = FloraTrellis.box("mobile", "feed", "top_bar_search_button")!!
            val topBarCreateButton: Box get() = FloraTrellis.box("mobile", "feed", "top_bar_create_button")!!
            val searchBar: Box get() = FloraTrellis.box("mobile", "feed", "search_bar")!!
            val searchIcon: Box get() = FloraTrellis.box("mobile", "feed", "search_icon")!!
            val searchInput: Box get() = FloraTrellis.box("mobile", "feed", "search_input")!!
            val searchClearButton: Box get() = FloraTrellis.box("mobile", "feed", "search_clear_button")!!
            val statusBarFill: Box get() = FloraTrellis.box("mobile", "feed", "status_bar_fill")!!
            val feedTabs: Box get() = FloraTrellis.box("mobile", "feed", "feed_tabs")!!
            val tabRecommendations: Box get() = FloraTrellis.box("mobile", "feed", "tab_recommendations")!!
            val tabSubscriptions: Box get() = FloraTrellis.box("mobile", "feed", "tab_subscriptions")!!
            val tabIndicator: Box get() = FloraTrellis.box("mobile", "feed", "tab_indicator")!!
            val feedList: Box get() = FloraTrellis.box("mobile", "feed", "feed_list")!!
            val postCard: Box get() = FloraTrellis.box("mobile", "feed", "post_card")!!
            val postAvatar: Box get() = FloraTrellis.box("mobile", "feed", "post_avatar")!!
            val postBody: Box get() = FloraTrellis.box("mobile", "feed", "post_body")!!
            val postHeader: Box get() = FloraTrellis.box("mobile", "feed", "post_header")!!
            val postAuthor: Box get() = FloraTrellis.box("mobile", "feed", "post_author")!!
            val postHandle: Box get() = FloraTrellis.box("mobile", "feed", "post_handle")!!
            val postMoreButton: Box get() = FloraTrellis.box("mobile", "feed", "post_more_button")!!
            val postText: Box get() = FloraTrellis.box("mobile", "feed", "post_text")!!
            val postMedia: Box get() = FloraTrellis.box("mobile", "feed", "post_media")!!
            val postActions: Box get() = FloraTrellis.box("mobile", "feed", "post_actions")!!
            val postLike: Box get() = FloraTrellis.box("mobile", "feed", "post_like")!!
            val postComment: Box get() = FloraTrellis.box("mobile", "feed", "post_comment")!!
            val postRepost: Box get() = FloraTrellis.box("mobile", "feed", "post_repost")!!
            val postTime: Box get() = FloraTrellis.box("mobile", "feed", "post_time")!!
            val newPostsBanner: Box get() = FloraTrellis.box("mobile", "feed", "new_posts_banner")!!
            val empty: Box get() = FloraTrellis.box("mobile", "feed", "empty")!!
            val composePushDim: Box get() = FloraTrellis.box("mobile", "feed", "compose_push_dim")!!
            val editPostSheet: Box get() = FloraTrellis.box("mobile", "feed", "edit_post_sheet")!!
            val editPostHeader: Box get() = FloraTrellis.box("mobile", "feed", "edit_post_header")!!
            val editPostBody: Box get() = FloraTrellis.box("mobile", "feed", "edit_post_body")!!
            val editPostToolbar: Box get() = FloraTrellis.box("mobile", "feed", "edit_post_toolbar")!!
            val lightboxOverlay: Box get() = FloraTrellis.box("mobile", "feed", "lightbox_overlay")!!
            val lightboxImage: Box get() = FloraTrellis.box("mobile", "feed", "lightbox_image")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "feed", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "feed", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "feed", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "feed", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "feed", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "feed", "tab_profile")!!
        }
        object FeedCompose {
            val topBar: Box get() = FloraTrellis.box("mobile", "feed_compose", "top_bar")!!
            val topBarBack: Box get() = FloraTrellis.box("mobile", "feed_compose", "top_bar_back")!!
            val topBarTitle: Box get() = FloraTrellis.box("mobile", "feed_compose", "top_bar_title")!!
            val topBarMore: Box get() = FloraTrellis.box("mobile", "feed_compose", "top_bar_more")!!
            val modeTab: Box get() = FloraTrellis.box("mobile", "feed_compose", "mode_tab")!!
            val modeTabProfile: Box get() = FloraTrellis.box("mobile", "feed_compose", "mode_tab_profile")!!
            val modeTabCommunity: Box get() = FloraTrellis.box("mobile", "feed_compose", "mode_tab_community")!!
            val modeTabIndicator: Box get() = FloraTrellis.box("mobile", "feed_compose", "mode_tab_indicator")!!
            val composeCard: Box get() = FloraTrellis.box("mobile", "feed_compose", "compose_card")!!
            val author: Box get() = FloraTrellis.box("mobile", "feed_compose", "author")!!
            val authorAvatar: Box get() = FloraTrellis.box("mobile", "feed_compose", "author_avatar")!!
            val authorName: Box get() = FloraTrellis.box("mobile", "feed_compose", "author_name")!!
            val body: Box get() = FloraTrellis.box("mobile", "feed_compose", "body")!!
            val mediaPreview: Box get() = FloraTrellis.box("mobile", "feed_compose", "media_preview")!!
            val counter: Box get() = FloraTrellis.box("mobile", "feed_compose", "counter")!!
            val error: Box get() = FloraTrellis.box("mobile", "feed_compose", "error")!!
            val toolbar: Box get() = FloraTrellis.box("mobile", "feed_compose", "toolbar")!!
            val toolbarAttach: Box get() = FloraTrellis.box("mobile", "feed_compose", "toolbar_attach")!!
            val toolbarEmoji: Box get() = FloraTrellis.box("mobile", "feed_compose", "toolbar_emoji")!!
            val toolbarSave: Box get() = FloraTrellis.box("mobile", "feed_compose", "toolbar_save")!!
            val toolbarClear: Box get() = FloraTrellis.box("mobile", "feed_compose", "toolbar_clear")!!
            val toolbarPublish: Box get() = FloraTrellis.box("mobile", "feed_compose", "toolbar_publish")!!
            val headerMenu: Box get() = FloraTrellis.box("mobile", "feed_compose", "header_menu")!!
            val menuDrafts: Box get() = FloraTrellis.box("mobile", "feed_compose", "menu_drafts")!!
            val menuSave: Box get() = FloraTrellis.box("mobile", "feed_compose", "menu_save")!!
            val menuClear: Box get() = FloraTrellis.box("mobile", "feed_compose", "menu_clear")!!
            val emojiBackdrop: Box get() = FloraTrellis.box("mobile", "feed_compose", "emoji_backdrop")!!
            val emojiSheet: Box get() = FloraTrellis.box("mobile", "feed_compose", "emoji_sheet")!!
            val emojiCard: Box get() = FloraTrellis.box("mobile", "feed_compose", "emoji_card")!!
            val draftsSheet: Box get() = FloraTrellis.box("mobile", "feed_compose", "drafts_sheet")!!
            val draftsHeader: Box get() = FloraTrellis.box("mobile", "feed_compose", "drafts_header")!!
            val draftsHeaderClose: Box get() = FloraTrellis.box("mobile", "feed_compose", "drafts_header_close")!!
            val draftsHeaderTitle: Box get() = FloraTrellis.box("mobile", "feed_compose", "drafts_header_title")!!
            val draftsHeaderSearchButton: Box get() = FloraTrellis.box("mobile", "feed_compose", "drafts_header_search_button")!!
            val draftsHeaderAddButton: Box get() = FloraTrellis.box("mobile", "feed_compose", "drafts_header_add_button")!!
            val draftsTabs: Box get() = FloraTrellis.box("mobile", "feed_compose", "drafts_tabs")!!
            val draftsTabProfile: Box get() = FloraTrellis.box("mobile", "feed_compose", "drafts_tab_profile")!!
            val draftsTabCommunity: Box get() = FloraTrellis.box("mobile", "feed_compose", "drafts_tab_community")!!
            val draftsTabIndicator: Box get() = FloraTrellis.box("mobile", "feed_compose", "drafts_tab_indicator")!!
            val draftsList: Box get() = FloraTrellis.box("mobile", "feed_compose", "drafts_list")!!
            val draftRow: Box get() = FloraTrellis.box("mobile", "feed_compose", "draft_row")!!
            val draftTitle: Box get() = FloraTrellis.box("mobile", "feed_compose", "draft_title")!!
            val draftPreview: Box get() = FloraTrellis.box("mobile", "feed_compose", "draft_preview")!!
            val draftDeleteButton: Box get() = FloraTrellis.box("mobile", "feed_compose", "draft_delete_button")!!
            val draftsRenameDialog: Box get() = FloraTrellis.box("mobile", "feed_compose", "drafts_rename_dialog")!!
            val renameTitle: Box get() = FloraTrellis.box("mobile", "feed_compose", "rename_title")!!
            val renameInput: Box get() = FloraTrellis.box("mobile", "feed_compose", "rename_input")!!
            val renameCancel: Box get() = FloraTrellis.box("mobile", "feed_compose", "rename_cancel")!!
            val renameSave: Box get() = FloraTrellis.box("mobile", "feed_compose", "rename_save")!!
            val attachMenu: Box get() = FloraTrellis.box("mobile", "feed_compose", "attach_menu")!!
            val attachPhoto: Box get() = FloraTrellis.box("mobile", "feed_compose", "attach_photo")!!
            val attachVideo: Box get() = FloraTrellis.box("mobile", "feed_compose", "attach_video")!!
        }
        object Login {
            val topBar: Box get() = FloraTrellis.box("mobile", "login", "top_bar")!!
            val authContent: Box get() = FloraTrellis.box("mobile", "login", "auth_content")!!
            val logo: Box get() = FloraTrellis.box("mobile", "login", "logo")!!
            val authForm: Box get() = FloraTrellis.box("mobile", "login", "auth_form")!!
            val emailField: Box get() = FloraTrellis.box("mobile", "login", "email_field")!!
            val passwordField: Box get() = FloraTrellis.box("mobile", "login", "password_field")!!
            val preSubmitSlot: Box get() = FloraTrellis.box("mobile", "login", "pre_submit_slot")!!
            val forgotPasswordLink: Box get() = FloraTrellis.box("mobile", "login", "forgot_password_link")!!
            val submitButton: Box get() = FloraTrellis.box("mobile", "login", "submit_button")!!
            val footer: Box get() = FloraTrellis.box("mobile", "login", "footer")!!
            val footerPrompt: Box get() = FloraTrellis.box("mobile", "login", "footer_prompt")!!
            val footerArrow: Box get() = FloraTrellis.box("mobile", "login", "footer_arrow")!!
            val footerAction: Box get() = FloraTrellis.box("mobile", "login", "footer_action")!!
            val busyOverlay: Box get() = FloraTrellis.box("mobile", "login", "busy_overlay")!!
            val busyIndicator: Box get() = FloraTrellis.box("mobile", "login", "busy_indicator")!!
            val loginError: Box get() = FloraTrellis.box("mobile", "login", "login_error")!!
            val loginErrorText: Box get() = FloraTrellis.box("mobile", "login", "login_error_text")!!
        }
        object Messages {
            val topBar: Box get() = FloraTrellis.box("mobile", "messages", "top_bar")!!
            val menuButton: Box get() = FloraTrellis.box("mobile", "messages", "menu_button")!!
            val title: Box get() = FloraTrellis.box("mobile", "messages", "title")!!
            val searchButton: Box get() = FloraTrellis.box("mobile", "messages", "search_button")!!
            val createButton: Box get() = FloraTrellis.box("mobile", "messages", "create_button")!!
            val filterRow: Box get() = FloraTrellis.box("mobile", "messages", "filter_row")!!
            val sortPicker: Box get() = FloraTrellis.box("mobile", "messages", "sort_picker")!!
            val chatFolders: Box get() = FloraTrellis.box("mobile", "messages", "chat_folders")!!
            val folderItem: Box get() = FloraTrellis.box("mobile", "messages", "folder_item")!!
            val content: Box get() = FloraTrellis.box("mobile", "messages", "content")!!
            val conversationsList: Box get() = FloraTrellis.box("mobile", "messages", "conversations_list")!!
            val conversationRow: Box get() = FloraTrellis.box("mobile", "messages", "conversation_row")!!
            val convAvatar: Box get() = FloraTrellis.box("mobile", "messages", "conv_avatar")!!
            val convBody: Box get() = FloraTrellis.box("mobile", "messages", "conv_body")!!
            val convName: Box get() = FloraTrellis.box("mobile", "messages", "conv_name")!!
            val convPreview: Box get() = FloraTrellis.box("mobile", "messages", "conv_preview")!!
            val convBadge: Box get() = FloraTrellis.box("mobile", "messages", "conv_badge")!!
            val searchOverlay: Box get() = FloraTrellis.box("mobile", "messages", "search_overlay")!!
            val searchList: Box get() = FloraTrellis.box("mobile", "messages", "search_list")!!
            val searchRow: Box get() = FloraTrellis.box("mobile", "messages", "search_row")!!
            val searchAvatar: Box get() = FloraTrellis.box("mobile", "messages", "search_avatar")!!
            val searchName: Box get() = FloraTrellis.box("mobile", "messages", "search_name")!!
            val searchPreview: Box get() = FloraTrellis.box("mobile", "messages", "search_preview")!!
            val createFolderSheet: Box get() = FloraTrellis.box("mobile", "messages", "create_folder_sheet")!!
            val sheetHeader: Box get() = FloraTrellis.box("mobile", "messages", "sheet_header")!!
            val sheetClose: Box get() = FloraTrellis.box("mobile", "messages", "sheet_close")!!
            val sheetTitle: Box get() = FloraTrellis.box("mobile", "messages", "sheet_title")!!
            val sheetCreateAction: Box get() = FloraTrellis.box("mobile", "messages", "sheet_create_action")!!
            val folderNameField: Box get() = FloraTrellis.box("mobile", "messages", "folder_name_field")!!
            val folderIconPicker: Box get() = FloraTrellis.box("mobile", "messages", "folder_icon_picker")!!
            val folderIconChip: Box get() = FloraTrellis.box("mobile", "messages", "folder_icon_chip")!!
            val folderMembersList: Box get() = FloraTrellis.box("mobile", "messages", "folder_members_list")!!
            val folderMemberRow: Box get() = FloraTrellis.box("mobile", "messages", "folder_member_row")!!
            val memberAvatar: Box get() = FloraTrellis.box("mobile", "messages", "member_avatar")!!
            val memberName: Box get() = FloraTrellis.box("mobile", "messages", "member_name")!!
            val memberHandle: Box get() = FloraTrellis.box("mobile", "messages", "member_handle")!!
            val createGroupSheet: Box get() = FloraTrellis.box("mobile", "messages", "create_group_sheet")!!
            val groupHeader: Box get() = FloraTrellis.box("mobile", "messages", "group_header")!!
            val groupClose: Box get() = FloraTrellis.box("mobile", "messages", "group_close")!!
            val groupTitle: Box get() = FloraTrellis.box("mobile", "messages", "group_title")!!
            val groupCreateAction: Box get() = FloraTrellis.box("mobile", "messages", "group_create_action")!!
            val groupTitleField: Box get() = FloraTrellis.box("mobile", "messages", "group_title_field")!!
            val groupSearchField: Box get() = FloraTrellis.box("mobile", "messages", "group_search_field")!!
            val groupCandidatesList: Box get() = FloraTrellis.box("mobile", "messages", "group_candidates_list")!!
            val groupCandidateRow: Box get() = FloraTrellis.box("mobile", "messages", "group_candidate_row")!!
            val candidateAvatar: Box get() = FloraTrellis.box("mobile", "messages", "candidate_avatar")!!
            val candidateName: Box get() = FloraTrellis.box("mobile", "messages", "candidate_name")!!
            val candidateHandle: Box get() = FloraTrellis.box("mobile", "messages", "candidate_handle")!!
            val fscpUnlockSheet: Box get() = FloraTrellis.box("mobile", "messages", "fscp_unlock_sheet")!!
            val unlockSheet: Box get() = FloraTrellis.box("mobile", "messages", "unlock_sheet")!!
            val unlockTitle: Box get() = FloraTrellis.box("mobile", "messages", "unlock_title")!!
            val unlockText: Box get() = FloraTrellis.box("mobile", "messages", "unlock_text")!!
            val unlockPasswordField: Box get() = FloraTrellis.box("mobile", "messages", "unlock_password_field")!!
            val unlockActions: Box get() = FloraTrellis.box("mobile", "messages", "unlock_actions")!!
            val unlockLaterButton: Box get() = FloraTrellis.box("mobile", "messages", "unlock_later_button")!!
            val unlockRestoreButton: Box get() = FloraTrellis.box("mobile", "messages", "unlock_restore_button")!!
            val createMenu: Box get() = FloraTrellis.box("mobile", "messages", "create_menu")!!
            val menuItemFolder: Box get() = FloraTrellis.box("mobile", "messages", "menu_item_folder")!!
            val menuItemGroup: Box get() = FloraTrellis.box("mobile", "messages", "menu_item_group")!!
            val chatPushDim: Box get() = FloraTrellis.box("mobile", "messages", "chat_push_dim")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "messages", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "messages", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "messages", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "messages", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "messages", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "messages", "tab_profile")!!
        }
        object MessagesThread {
            val topBar: Box get() = FloraTrellis.box("mobile", "messages_thread", "top_bar")!!
            val backButton: Box get() = FloraTrellis.box("mobile", "messages_thread", "back_button")!!
            val threadAvatar: Box get() = FloraTrellis.box("mobile", "messages_thread", "thread_avatar")!!
            val threadInfo: Box get() = FloraTrellis.box("mobile", "messages_thread", "thread_info")!!
            val threadName: Box get() = FloraTrellis.box("mobile", "messages_thread", "thread_name")!!
            val threadStatus: Box get() = FloraTrellis.box("mobile", "messages_thread", "thread_status")!!
            val threadMore: Box get() = FloraTrellis.box("mobile", "messages_thread", "thread_more")!!
            val messagesArea: Box get() = FloraTrellis.box("mobile", "messages_thread", "messages_area")!!
            val messagesList: Box get() = FloraTrellis.box("mobile", "messages_thread", "messages_list")!!
            val messageRow: Box get() = FloraTrellis.box("mobile", "messages_thread", "message_row")!!
            val messageAvatar: Box get() = FloraTrellis.box("mobile", "messages_thread", "message_avatar")!!
            val messageBubble: Box get() = FloraTrellis.box("mobile", "messages_thread", "message_bubble")!!
            val jumpToLatest: Box get() = FloraTrellis.box("mobile", "messages_thread", "jump_to_latest")!!
            val composer: Box get() = FloraTrellis.box("mobile", "messages_thread", "composer")!!
            val composeField: Box get() = FloraTrellis.box("mobile", "messages_thread", "compose_field")!!
            val emojiButton: Box get() = FloraTrellis.box("mobile", "messages_thread", "emoji_button")!!
            val composeInput: Box get() = FloraTrellis.box("mobile", "messages_thread", "compose_input")!!
            val attachButton: Box get() = FloraTrellis.box("mobile", "messages_thread", "attach_button")!!
            val sendButton: Box get() = FloraTrellis.box("mobile", "messages_thread", "send_button")!!
            val voiceBar: Box get() = FloraTrellis.box("mobile", "messages_thread", "voice_bar")!!
            val voiceDiscard: Box get() = FloraTrellis.box("mobile", "messages_thread", "voice_discard")!!
            val voiceTimer: Box get() = FloraTrellis.box("mobile", "messages_thread", "voice_timer")!!
            val voiceWaveform: Box get() = FloraTrellis.box("mobile", "messages_thread", "voice_waveform")!!
            val voiceSend: Box get() = FloraTrellis.box("mobile", "messages_thread", "voice_send")!!
            val chatMoreMenu: Box get() = FloraTrellis.box("mobile", "messages_thread", "chat_more_menu")!!
            val menuSearch: Box get() = FloraTrellis.box("mobile", "messages_thread", "menu_search")!!
            val menuMedia: Box get() = FloraTrellis.box("mobile", "messages_thread", "menu_media")!!
            val menuPinned: Box get() = FloraTrellis.box("mobile", "messages_thread", "menu_pinned")!!
            val menuMute: Box get() = FloraTrellis.box("mobile", "messages_thread", "menu_mute")!!
            val menuArchive: Box get() = FloraTrellis.box("mobile", "messages_thread", "menu_archive")!!
            val menuDelete: Box get() = FloraTrellis.box("mobile", "messages_thread", "menu_delete")!!
            val bubbleMenu: Box get() = FloraTrellis.box("mobile", "messages_thread", "bubble_menu")!!
            val menuReply: Box get() = FloraTrellis.box("mobile", "messages_thread", "menu_reply")!!
            val menuCopy: Box get() = FloraTrellis.box("mobile", "messages_thread", "menu_copy")!!
            val menuReport: Box get() = FloraTrellis.box("mobile", "messages_thread", "menu_report")!!
            val menuDeleteMessage: Box get() = FloraTrellis.box("mobile", "messages_thread", "menu_delete_message")!!
            val groupMembersSheet: Box get() = FloraTrellis.box("mobile", "messages_thread", "group_members_sheet")!!
            val membersHeader: Box get() = FloraTrellis.box("mobile", "messages_thread", "members_header")!!
            val membersClose: Box get() = FloraTrellis.box("mobile", "messages_thread", "members_close")!!
            val membersTitle: Box get() = FloraTrellis.box("mobile", "messages_thread", "members_title")!!
            val membersSave: Box get() = FloraTrellis.box("mobile", "messages_thread", "members_save")!!
            val membersTitleField: Box get() = FloraTrellis.box("mobile", "messages_thread", "members_title_field")!!
            val membersList: Box get() = FloraTrellis.box("mobile", "messages_thread", "members_list")!!
            val memberRow: Box get() = FloraTrellis.box("mobile", "messages_thread", "member_row")!!
            val rowAvatar: Box get() = FloraTrellis.box("mobile", "messages_thread", "row_avatar")!!
            val rowName: Box get() = FloraTrellis.box("mobile", "messages_thread", "row_name")!!
            val rowHandle: Box get() = FloraTrellis.box("mobile", "messages_thread", "row_handle")!!
            val rowKick: Box get() = FloraTrellis.box("mobile", "messages_thread", "row_kick")!!
            val fscpUnlockSheet: Box get() = FloraTrellis.box("mobile", "messages_thread", "fscp_unlock_sheet")!!
            val unlockSheet: Box get() = FloraTrellis.box("mobile", "messages_thread", "unlock_sheet")!!
            val unlockTitle: Box get() = FloraTrellis.box("mobile", "messages_thread", "unlock_title")!!
            val unlockText: Box get() = FloraTrellis.box("mobile", "messages_thread", "unlock_text")!!
            val unlockPasswordField: Box get() = FloraTrellis.box("mobile", "messages_thread", "unlock_password_field")!!
            val unlockActions: Box get() = FloraTrellis.box("mobile", "messages_thread", "unlock_actions")!!
            val unlockLaterButton: Box get() = FloraTrellis.box("mobile", "messages_thread", "unlock_later_button")!!
            val unlockRestoreButton: Box get() = FloraTrellis.box("mobile", "messages_thread", "unlock_restore_button")!!
            val safetyNumberModal: Box get() = FloraTrellis.box("mobile", "messages_thread", "safety_number_modal")!!
            val safetyDialog: Box get() = FloraTrellis.box("mobile", "messages_thread", "safety_dialog")!!
            val safetyTitle: Box get() = FloraTrellis.box("mobile", "messages_thread", "safety_title")!!
            val safetyBody: Box get() = FloraTrellis.box("mobile", "messages_thread", "safety_body")!!
            val safetyVerifyButton: Box get() = FloraTrellis.box("mobile", "messages_thread", "safety_verify_button")!!
            val safetyCloseButton: Box get() = FloraTrellis.box("mobile", "messages_thread", "safety_close_button")!!
            val reportMessageModal: Box get() = FloraTrellis.box("mobile", "messages_thread", "report_message_modal")!!
            val reportDialog: Box get() = FloraTrellis.box("mobile", "messages_thread", "report_dialog")!!
            val reportTitle: Box get() = FloraTrellis.box("mobile", "messages_thread", "report_title")!!
            val reportBody: Box get() = FloraTrellis.box("mobile", "messages_thread", "report_body")!!
            val reportCategoryField: Box get() = FloraTrellis.box("mobile", "messages_thread", "report_category_field")!!
            val reportCancelButton: Box get() = FloraTrellis.box("mobile", "messages_thread", "report_cancel_button")!!
            val reportConfirmButton: Box get() = FloraTrellis.box("mobile", "messages_thread", "report_confirm_button")!!
        }
        object Music {
            val topBar: Box get() = FloraTrellis.box("mobile", "music", "top_bar")!!
            val menuButton: Box get() = FloraTrellis.box("mobile", "music", "menu_button")!!
            val title: Box get() = FloraTrellis.box("mobile", "music", "title")!!
            val searchButton: Box get() = FloraTrellis.box("mobile", "music", "search_button")!!
            val createButton: Box get() = FloraTrellis.box("mobile", "music", "create_button")!!
            val tabs: Box get() = FloraTrellis.box("mobile", "music", "tabs")!!
            val tabRecommendations: Box get() = FloraTrellis.box("mobile", "music", "tab_recommendations")!!
            val tabMyMusic: Box get() = FloraTrellis.box("mobile", "music", "tab_my_music")!!
            val tabIndicator: Box get() = FloraTrellis.box("mobile", "music", "tab_indicator")!!
            val body: Box get() = FloraTrellis.box("mobile", "music", "body")!!
            val flowCard: Box get() = FloraTrellis.box("mobile", "music", "flow_card")!!
            val flowArt: Box get() = FloraTrellis.box("mobile", "music", "flow_art")!!
            val flowMeta: Box get() = FloraTrellis.box("mobile", "music", "flow_meta")!!
            val flowPlay: Box get() = FloraTrellis.box("mobile", "music", "flow_play")!!
            val genresSection: Box get() = FloraTrellis.box("mobile", "music", "genres_section")!!
            val genresTitle: Box get() = FloraTrellis.box("mobile", "music", "genres_title")!!
            val genresList: Box get() = FloraTrellis.box("mobile", "music", "genres_list")!!
            val genreCard: Box get() = FloraTrellis.box("mobile", "music", "genre_card")!!
            val genreIcon: Box get() = FloraTrellis.box("mobile", "music", "genre_icon")!!
            val genreTitle: Box get() = FloraTrellis.box("mobile", "music", "genre_title")!!
            val searchOverlay: Box get() = FloraTrellis.box("mobile", "music", "search_overlay")!!
            val searchList: Box get() = FloraTrellis.box("mobile", "music", "search_list")!!
            val trackRow: Box get() = FloraTrellis.box("mobile", "music", "track_row")!!
            val trackCover: Box get() = FloraTrellis.box("mobile", "music", "track_cover")!!
            val trackMeta: Box get() = FloraTrellis.box("mobile", "music", "track_meta")!!
            val trackDuration: Box get() = FloraTrellis.box("mobile", "music", "track_duration")!!
            val addTrackModal: Box get() = FloraTrellis.box("mobile", "music", "add_track_modal")!!
            val modalHeader: Box get() = FloraTrellis.box("mobile", "music", "modal_header")!!
            val modalClose: Box get() = FloraTrellis.box("mobile", "music", "modal_close")!!
            val modalTitle: Box get() = FloraTrellis.box("mobile", "music", "modal_title")!!
            val uploadTabs: Box get() = FloraTrellis.box("mobile", "music", "upload_tabs")!!
            val uploadTabSelf: Box get() = FloraTrellis.box("mobile", "music", "upload_tab_self")!!
            val uploadTabPlatform: Box get() = FloraTrellis.box("mobile", "music", "upload_tab_platform")!!
            val uploadForm: Box get() = FloraTrellis.box("mobile", "music", "upload_form")!!
            val formTitle: Box get() = FloraTrellis.box("mobile", "music", "form_title")!!
            val filePicker: Box get() = FloraTrellis.box("mobile", "music", "file_picker")!!
            val titleField: Box get() = FloraTrellis.box("mobile", "music", "title_field")!!
            val artistField: Box get() = FloraTrellis.box("mobile", "music", "artist_field")!!
            val tagsField: Box get() = FloraTrellis.box("mobile", "music", "tags_field")!!
            val paletteLabel: Box get() = FloraTrellis.box("mobile", "music", "palette_label")!!
            val paletteRow: Box get() = FloraTrellis.box("mobile", "music", "palette_row")!!
            val paletteDot: Box get() = FloraTrellis.box("mobile", "music", "palette_dot")!!
            val kindChips: Box get() = FloraTrellis.box("mobile", "music", "kind_chips")!!
            val kindChip: Box get() = FloraTrellis.box("mobile", "music", "kind_chip")!!
            val submitButton: Box get() = FloraTrellis.box("mobile", "music", "submit_button")!!
            val miniPlayer: Box get() = FloraTrellis.box("mobile", "music", "mini_player")!!
            val miniCover: Box get() = FloraTrellis.box("mobile", "music", "mini_cover")!!
            val miniMeta: Box get() = FloraTrellis.box("mobile", "music", "mini_meta")!!
            val miniTitle: Box get() = FloraTrellis.box("mobile", "music", "mini_title")!!
            val miniArtist: Box get() = FloraTrellis.box("mobile", "music", "mini_artist")!!
            val miniProgress: Box get() = FloraTrellis.box("mobile", "music", "mini_progress")!!
            val miniTime: Box get() = FloraTrellis.box("mobile", "music", "mini_time")!!
            val miniPrev: Box get() = FloraTrellis.box("mobile", "music", "mini_prev")!!
            val miniPlay: Box get() = FloraTrellis.box("mobile", "music", "mini_play")!!
            val miniNext: Box get() = FloraTrellis.box("mobile", "music", "mini_next")!!
            val miniClose: Box get() = FloraTrellis.box("mobile", "music", "mini_close")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "music", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "music", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "music", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "music", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "music", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "music", "tab_profile")!!
        }
        object MusicArtist {
            val topBar: Box get() = FloraTrellis.box("mobile", "music_artist", "top_bar")!!
            val backButton: Box get() = FloraTrellis.box("mobile", "music_artist", "back_button")!!
            val titleBlock: Box get() = FloraTrellis.box("mobile", "music_artist", "title_block")!!
            val titleText: Box get() = FloraTrellis.box("mobile", "music_artist", "title_text")!!
            val subtitleText: Box get() = FloraTrellis.box("mobile", "music_artist", "subtitle_text")!!
            val content: Box get() = FloraTrellis.box("mobile", "music_artist", "content")!!
            val hero: Box get() = FloraTrellis.box("mobile", "music_artist", "hero")!!
            val heroCover: Box get() = FloraTrellis.box("mobile", "music_artist", "hero_cover")!!
            val heroMeta: Box get() = FloraTrellis.box("mobile", "music_artist", "hero_meta")!!
            val heroTitle: Box get() = FloraTrellis.box("mobile", "music_artist", "hero_title")!!
            val heroSubtitle: Box get() = FloraTrellis.box("mobile", "music_artist", "hero_subtitle")!!
            val playAllButton: Box get() = FloraTrellis.box("mobile", "music_artist", "play_all_button")!!
            val tracksTitle: Box get() = FloraTrellis.box("mobile", "music_artist", "tracks_title")!!
            val tracksList: Box get() = FloraTrellis.box("mobile", "music_artist", "tracks_list")!!
            val trackRow: Box get() = FloraTrellis.box("mobile", "music_artist", "track_row")!!
            val trackCover: Box get() = FloraTrellis.box("mobile", "music_artist", "track_cover")!!
            val trackMeta: Box get() = FloraTrellis.box("mobile", "music_artist", "track_meta")!!
            val trackDuration: Box get() = FloraTrellis.box("mobile", "music_artist", "track_duration")!!
            val miniPlayer: Box get() = FloraTrellis.box("mobile", "music_artist", "mini_player")!!
            val miniCover: Box get() = FloraTrellis.box("mobile", "music_artist", "mini_cover")!!
            val miniMeta: Box get() = FloraTrellis.box("mobile", "music_artist", "mini_meta")!!
            val miniTitle: Box get() = FloraTrellis.box("mobile", "music_artist", "mini_title")!!
            val miniArtist: Box get() = FloraTrellis.box("mobile", "music_artist", "mini_artist")!!
            val miniProgress: Box get() = FloraTrellis.box("mobile", "music_artist", "mini_progress")!!
            val miniTime: Box get() = FloraTrellis.box("mobile", "music_artist", "mini_time")!!
            val miniPrev: Box get() = FloraTrellis.box("mobile", "music_artist", "mini_prev")!!
            val miniPlay: Box get() = FloraTrellis.box("mobile", "music_artist", "mini_play")!!
            val miniNext: Box get() = FloraTrellis.box("mobile", "music_artist", "mini_next")!!
            val miniClose: Box get() = FloraTrellis.box("mobile", "music_artist", "mini_close")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "music_artist", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "music_artist", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "music_artist", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "music_artist", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "music_artist", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "music_artist", "tab_profile")!!
        }
        object MusicGenre {
            val topBar: Box get() = FloraTrellis.box("mobile", "music_genre", "top_bar")!!
            val backButton: Box get() = FloraTrellis.box("mobile", "music_genre", "back_button")!!
            val titleBlock: Box get() = FloraTrellis.box("mobile", "music_genre", "title_block")!!
            val titleText: Box get() = FloraTrellis.box("mobile", "music_genre", "title_text")!!
            val subtitleText: Box get() = FloraTrellis.box("mobile", "music_genre", "subtitle_text")!!
            val content: Box get() = FloraTrellis.box("mobile", "music_genre", "content")!!
            val flowCard: Box get() = FloraTrellis.box("mobile", "music_genre", "flow_card")!!
            val flowArt: Box get() = FloraTrellis.box("mobile", "music_genre", "flow_art")!!
            val flowMeta: Box get() = FloraTrellis.box("mobile", "music_genre", "flow_meta")!!
            val flowPlay: Box get() = FloraTrellis.box("mobile", "music_genre", "flow_play")!!
            val subgenresSection: Box get() = FloraTrellis.box("mobile", "music_genre", "subgenres_section")!!
            val subgenresTitle: Box get() = FloraTrellis.box("mobile", "music_genre", "subgenres_title")!!
            val subgenresChips: Box get() = FloraTrellis.box("mobile", "music_genre", "subgenres_chips")!!
            val subgenreChip: Box get() = FloraTrellis.box("mobile", "music_genre", "subgenre_chip")!!
            val collectionTitle: Box get() = FloraTrellis.box("mobile", "music_genre", "collection_title")!!
            val tracksList: Box get() = FloraTrellis.box("mobile", "music_genre", "tracks_list")!!
            val trackRow: Box get() = FloraTrellis.box("mobile", "music_genre", "track_row")!!
            val trackCover: Box get() = FloraTrellis.box("mobile", "music_genre", "track_cover")!!
            val trackMeta: Box get() = FloraTrellis.box("mobile", "music_genre", "track_meta")!!
            val trackDuration: Box get() = FloraTrellis.box("mobile", "music_genre", "track_duration")!!
            val miniPlayer: Box get() = FloraTrellis.box("mobile", "music_genre", "mini_player")!!
            val miniCover: Box get() = FloraTrellis.box("mobile", "music_genre", "mini_cover")!!
            val miniMeta: Box get() = FloraTrellis.box("mobile", "music_genre", "mini_meta")!!
            val miniTitle: Box get() = FloraTrellis.box("mobile", "music_genre", "mini_title")!!
            val miniArtist: Box get() = FloraTrellis.box("mobile", "music_genre", "mini_artist")!!
            val miniProgress: Box get() = FloraTrellis.box("mobile", "music_genre", "mini_progress")!!
            val miniTime: Box get() = FloraTrellis.box("mobile", "music_genre", "mini_time")!!
            val miniPrev: Box get() = FloraTrellis.box("mobile", "music_genre", "mini_prev")!!
            val miniPlay: Box get() = FloraTrellis.box("mobile", "music_genre", "mini_play")!!
            val miniNext: Box get() = FloraTrellis.box("mobile", "music_genre", "mini_next")!!
            val miniClose: Box get() = FloraTrellis.box("mobile", "music_genre", "mini_close")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "music_genre", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "music_genre", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "music_genre", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "music_genre", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "music_genre", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "music_genre", "tab_profile")!!
        }
        object MusicPlaylist {
            val topBar: Box get() = FloraTrellis.box("mobile", "music_playlist", "top_bar")!!
            val backButton: Box get() = FloraTrellis.box("mobile", "music_playlist", "back_button")!!
            val titleBlock: Box get() = FloraTrellis.box("mobile", "music_playlist", "title_block")!!
            val titleText: Box get() = FloraTrellis.box("mobile", "music_playlist", "title_text")!!
            val subtitleText: Box get() = FloraTrellis.box("mobile", "music_playlist", "subtitle_text")!!
            val deleteButton: Box get() = FloraTrellis.box("mobile", "music_playlist", "delete_button")!!
            val content: Box get() = FloraTrellis.box("mobile", "music_playlist", "content")!!
            val hero: Box get() = FloraTrellis.box("mobile", "music_playlist", "hero")!!
            val heroCover: Box get() = FloraTrellis.box("mobile", "music_playlist", "hero_cover")!!
            val heroMeta: Box get() = FloraTrellis.box("mobile", "music_playlist", "hero_meta")!!
            val heroTitle: Box get() = FloraTrellis.box("mobile", "music_playlist", "hero_title")!!
            val heroSubtitle: Box get() = FloraTrellis.box("mobile", "music_playlist", "hero_subtitle")!!
            val playAllButton: Box get() = FloraTrellis.box("mobile", "music_playlist", "play_all_button")!!
            val tracksTitle: Box get() = FloraTrellis.box("mobile", "music_playlist", "tracks_title")!!
            val tracksList: Box get() = FloraTrellis.box("mobile", "music_playlist", "tracks_list")!!
            val trackRow: Box get() = FloraTrellis.box("mobile", "music_playlist", "track_row")!!
            val trackCover: Box get() = FloraTrellis.box("mobile", "music_playlist", "track_cover")!!
            val trackMeta: Box get() = FloraTrellis.box("mobile", "music_playlist", "track_meta")!!
            val trackDuration: Box get() = FloraTrellis.box("mobile", "music_playlist", "track_duration")!!
            val miniPlayer: Box get() = FloraTrellis.box("mobile", "music_playlist", "mini_player")!!
            val miniCover: Box get() = FloraTrellis.box("mobile", "music_playlist", "mini_cover")!!
            val miniMeta: Box get() = FloraTrellis.box("mobile", "music_playlist", "mini_meta")!!
            val miniTitle: Box get() = FloraTrellis.box("mobile", "music_playlist", "mini_title")!!
            val miniArtist: Box get() = FloraTrellis.box("mobile", "music_playlist", "mini_artist")!!
            val miniProgress: Box get() = FloraTrellis.box("mobile", "music_playlist", "mini_progress")!!
            val miniTime: Box get() = FloraTrellis.box("mobile", "music_playlist", "mini_time")!!
            val miniPrev: Box get() = FloraTrellis.box("mobile", "music_playlist", "mini_prev")!!
            val miniPlay: Box get() = FloraTrellis.box("mobile", "music_playlist", "mini_play")!!
            val miniNext: Box get() = FloraTrellis.box("mobile", "music_playlist", "mini_next")!!
            val miniClose: Box get() = FloraTrellis.box("mobile", "music_playlist", "mini_close")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "music_playlist", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "music_playlist", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "music_playlist", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "music_playlist", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "music_playlist", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "music_playlist", "tab_profile")!!
        }
        object MusicSubgenre {
            val topBar: Box get() = FloraTrellis.box("mobile", "music_subgenre", "top_bar")!!
            val backButton: Box get() = FloraTrellis.box("mobile", "music_subgenre", "back_button")!!
            val titleBlock: Box get() = FloraTrellis.box("mobile", "music_subgenre", "title_block")!!
            val titleText: Box get() = FloraTrellis.box("mobile", "music_subgenre", "title_text")!!
            val subtitleText: Box get() = FloraTrellis.box("mobile", "music_subgenre", "subtitle_text")!!
            val content: Box get() = FloraTrellis.box("mobile", "music_subgenre", "content")!!
            val flowCard: Box get() = FloraTrellis.box("mobile", "music_subgenre", "flow_card")!!
            val flowArt: Box get() = FloraTrellis.box("mobile", "music_subgenre", "flow_art")!!
            val flowMeta: Box get() = FloraTrellis.box("mobile", "music_subgenre", "flow_meta")!!
            val flowPlay: Box get() = FloraTrellis.box("mobile", "music_subgenre", "flow_play")!!
            val collectionTitle: Box get() = FloraTrellis.box("mobile", "music_subgenre", "collection_title")!!
            val tracksList: Box get() = FloraTrellis.box("mobile", "music_subgenre", "tracks_list")!!
            val trackRow: Box get() = FloraTrellis.box("mobile", "music_subgenre", "track_row")!!
            val trackCover: Box get() = FloraTrellis.box("mobile", "music_subgenre", "track_cover")!!
            val trackMeta: Box get() = FloraTrellis.box("mobile", "music_subgenre", "track_meta")!!
            val trackDuration: Box get() = FloraTrellis.box("mobile", "music_subgenre", "track_duration")!!
            val miniPlayer: Box get() = FloraTrellis.box("mobile", "music_subgenre", "mini_player")!!
            val miniCover: Box get() = FloraTrellis.box("mobile", "music_subgenre", "mini_cover")!!
            val miniMeta: Box get() = FloraTrellis.box("mobile", "music_subgenre", "mini_meta")!!
            val miniTitle: Box get() = FloraTrellis.box("mobile", "music_subgenre", "mini_title")!!
            val miniArtist: Box get() = FloraTrellis.box("mobile", "music_subgenre", "mini_artist")!!
            val miniProgress: Box get() = FloraTrellis.box("mobile", "music_subgenre", "mini_progress")!!
            val miniTime: Box get() = FloraTrellis.box("mobile", "music_subgenre", "mini_time")!!
            val miniPrev: Box get() = FloraTrellis.box("mobile", "music_subgenre", "mini_prev")!!
            val miniPlay: Box get() = FloraTrellis.box("mobile", "music_subgenre", "mini_play")!!
            val miniNext: Box get() = FloraTrellis.box("mobile", "music_subgenre", "mini_next")!!
            val miniClose: Box get() = FloraTrellis.box("mobile", "music_subgenre", "mini_close")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "music_subgenre", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "music_subgenre", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "music_subgenre", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "music_subgenre", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "music_subgenre", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "music_subgenre", "tab_profile")!!
        }
        object NotFound {
            val topBar: Box get() = FloraTrellis.box("mobile", "not_found", "top_bar")!!
            val title: Box get() = FloraTrellis.box("mobile", "not_found", "title")!!
            val link: Box get() = FloraTrellis.box("mobile", "not_found", "link")!!
        }
        object Notifications {
            val topBar: Box get() = FloraTrellis.box("mobile", "notifications", "top_bar")!!
            val menuButton: Box get() = FloraTrellis.box("mobile", "notifications", "menu_button")!!
            val title: Box get() = FloraTrellis.box("mobile", "notifications", "title")!!
            val searchButton: Box get() = FloraTrellis.box("mobile", "notifications", "search_button")!!
            val navRow: Box get() = FloraTrellis.box("mobile", "notifications", "nav_row")!!
            val categoryPicker: Box get() = FloraTrellis.box("mobile", "notifications", "category_picker")!!
            val clearButton: Box get() = FloraTrellis.box("mobile", "notifications", "clear_button")!!
            val list: Box get() = FloraTrellis.box("mobile", "notifications", "list")!!
            val notificationRow: Box get() = FloraTrellis.box("mobile", "notifications", "notification_row")!!
            val notifIcon: Box get() = FloraTrellis.box("mobile", "notifications", "notif_icon")!!
            val notifBody: Box get() = FloraTrellis.box("mobile", "notifications", "notif_body")!!
            val notifText: Box get() = FloraTrellis.box("mobile", "notifications", "notif_text")!!
            val notifTime: Box get() = FloraTrellis.box("mobile", "notifications", "notif_time")!!
            val notifAction: Box get() = FloraTrellis.box("mobile", "notifications", "notif_action")!!
            val clearModal: Box get() = FloraTrellis.box("mobile", "notifications", "clear_modal")!!
            val clearDialog: Box get() = FloraTrellis.box("mobile", "notifications", "clear_dialog")!!
            val clearIcon: Box get() = FloraTrellis.box("mobile", "notifications", "clear_icon")!!
            val clearTitle: Box get() = FloraTrellis.box("mobile", "notifications", "clear_title")!!
            val clearBody: Box get() = FloraTrellis.box("mobile", "notifications", "clear_body")!!
            val clearConfirm: Box get() = FloraTrellis.box("mobile", "notifications", "clear_confirm")!!
            val clearCancel: Box get() = FloraTrellis.box("mobile", "notifications", "clear_cancel")!!
            val appUpdateModal: Box get() = FloraTrellis.box("mobile", "notifications", "app_update_modal")!!
            val updateDialog: Box get() = FloraTrellis.box("mobile", "notifications", "update_dialog")!!
            val updateIcon: Box get() = FloraTrellis.box("mobile", "notifications", "update_icon")!!
            val updateTitle: Box get() = FloraTrellis.box("mobile", "notifications", "update_title")!!
            val updateBar: Box get() = FloraTrellis.box("mobile", "notifications", "update_bar")!!
            val updatePct: Box get() = FloraTrellis.box("mobile", "notifications", "update_pct")!!
            val updateClose: Box get() = FloraTrellis.box("mobile", "notifications", "update_close")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "notifications", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "notifications", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "notifications", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "notifications", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "notifications", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "notifications", "tab_profile")!!
        }
        object People {
            val topBar: Box get() = FloraTrellis.box("mobile", "people", "top_bar")!!
            val menuButton: Box get() = FloraTrellis.box("mobile", "people", "menu_button")!!
            val title: Box get() = FloraTrellis.box("mobile", "people", "title")!!
            val searchButton: Box get() = FloraTrellis.box("mobile", "people", "search_button")!!
            val tabs: Box get() = FloraTrellis.box("mobile", "people", "tabs")!!
            val tabRecommended: Box get() = FloraTrellis.box("mobile", "people", "tab_recommended")!!
            val tabFriends: Box get() = FloraTrellis.box("mobile", "people", "tab_friends")!!
            val content: Box get() = FloraTrellis.box("mobile", "people", "content")!!
            val personRow: Box get() = FloraTrellis.box("mobile", "people", "person_row")!!
            val personAvatar: Box get() = FloraTrellis.box("mobile", "people", "person_avatar")!!
            val personBody: Box get() = FloraTrellis.box("mobile", "people", "person_body")!!
            val personDisplayName: Box get() = FloraTrellis.box("mobile", "people", "person_display_name")!!
            val personUsername: Box get() = FloraTrellis.box("mobile", "people", "person_username")!!
            val personFollowers: Box get() = FloraTrellis.box("mobile", "people", "person_followers")!!
            val personFollowButton: Box get() = FloraTrellis.box("mobile", "people", "person_follow_button")!!
            val searchOverlay: Box get() = FloraTrellis.box("mobile", "people", "search_overlay")!!
            val searchList: Box get() = FloraTrellis.box("mobile", "people", "search_list")!!
            val searchPersonRow: Box get() = FloraTrellis.box("mobile", "people", "search_person_row")!!
            val sAvatar: Box get() = FloraTrellis.box("mobile", "people", "s_avatar")!!
            val sName: Box get() = FloraTrellis.box("mobile", "people", "s_name")!!
            val sFollowers: Box get() = FloraTrellis.box("mobile", "people", "s_followers")!!
            val sFollowButton: Box get() = FloraTrellis.box("mobile", "people", "s_follow_button")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "people", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "people", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "people", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "people", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "people", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "people", "tab_profile")!!
        }
        object Profile {
            val topBar: Box get() = FloraTrellis.box("mobile", "profile", "top_bar")!!
            val header: Box get() = FloraTrellis.box("mobile", "profile", "header")!!
            val profileCover: Box get() = FloraTrellis.box("mobile", "profile", "profile_cover")!!
            val profileInfo: Box get() = FloraTrellis.box("mobile", "profile", "profile_info")!!
            val profileAvatar: Box get() = FloraTrellis.box("mobile", "profile", "profile_avatar")!!
            val profileDisplayName: Box get() = FloraTrellis.box("mobile", "profile", "profile_display_name")!!
            val profileUsername: Box get() = FloraTrellis.box("mobile", "profile", "profile_username")!!
            val profileStats: Box get() = FloraTrellis.box("mobile", "profile", "profile_stats")!!
            val profileActions: Box get() = FloraTrellis.box("mobile", "profile", "profile_actions")!!
            val editProfileButton: Box get() = FloraTrellis.box("mobile", "profile", "edit_profile_button")!!
            val profileDetailsButton: Box get() = FloraTrellis.box("mobile", "profile", "profile_details_button")!!
            val postsList: Box get() = FloraTrellis.box("mobile", "profile", "posts_list")!!
            val profilePost: Box get() = FloraTrellis.box("mobile", "profile", "profile_post")!!
            val postAvatar: Box get() = FloraTrellis.box("mobile", "profile", "post_avatar")!!
            val postContent: Box get() = FloraTrellis.box("mobile", "profile", "post_content")!!
            val postAuthor: Box get() = FloraTrellis.box("mobile", "profile", "post_author")!!
            val postMore: Box get() = FloraTrellis.box("mobile", "profile", "post_more")!!
            val postText: Box get() = FloraTrellis.box("mobile", "profile", "post_text")!!
            val postActions: Box get() = FloraTrellis.box("mobile", "profile", "post_actions")!!
            val profileDetailsModal: Box get() = FloraTrellis.box("mobile", "profile", "profile_details_modal")!!
            val detailsDialog: Box get() = FloraTrellis.box("mobile", "profile", "details_dialog")!!
            val detailsTitle: Box get() = FloraTrellis.box("mobile", "profile", "details_title")!!
            val detailsClose: Box get() = FloraTrellis.box("mobile", "profile", "details_close")!!
            val detailsBody: Box get() = FloraTrellis.box("mobile", "profile", "details_body")!!
            val detailNameLabel: Box get() = FloraTrellis.box("mobile", "profile", "detail_name_label")!!
            val detailNameValue: Box get() = FloraTrellis.box("mobile", "profile", "detail_name_value")!!
            val detailUsernameLabel: Box get() = FloraTrellis.box("mobile", "profile", "detail_username_label")!!
            val detailUsernameValue: Box get() = FloraTrellis.box("mobile", "profile", "detail_username_value")!!
            val detailStatusLabel: Box get() = FloraTrellis.box("mobile", "profile", "detail_status_label")!!
            val detailStatusValue: Box get() = FloraTrellis.box("mobile", "profile", "detail_status_value")!!
            val detailsEditButton: Box get() = FloraTrellis.box("mobile", "profile", "details_edit_button")!!
            val avatarEditorModal: Box get() = FloraTrellis.box("mobile", "profile", "avatar_editor_modal")!!
            val avatarDialog: Box get() = FloraTrellis.box("mobile", "profile", "avatar_dialog")!!
            val avatarDialogTitle: Box get() = FloraTrellis.box("mobile", "profile", "avatar_dialog_title")!!
            val avatarDialogClose: Box get() = FloraTrellis.box("mobile", "profile", "avatar_dialog_close")!!
            val avatarPreview: Box get() = FloraTrellis.box("mobile", "profile", "avatar_preview")!!
            val avatarPickButton: Box get() = FloraTrellis.box("mobile", "profile", "avatar_pick_button")!!
            val avatarDeleteButton: Box get() = FloraTrellis.box("mobile", "profile", "avatar_delete_button")!!
            val editPostSheet: Box get() = FloraTrellis.box("mobile", "profile", "edit_post_sheet")!!
            val editSheetBar: Box get() = FloraTrellis.box("mobile", "profile", "edit_sheet_bar")!!
            val editSheetClose: Box get() = FloraTrellis.box("mobile", "profile", "edit_sheet_close")!!
            val editSheetTitle: Box get() = FloraTrellis.box("mobile", "profile", "edit_sheet_title")!!
            val editSheetSave: Box get() = FloraTrellis.box("mobile", "profile", "edit_sheet_save")!!
            val editSheetBody: Box get() = FloraTrellis.box("mobile", "profile", "edit_sheet_body")!!
            val editSheetToolbar: Box get() = FloraTrellis.box("mobile", "profile", "edit_sheet_toolbar")!!
            val editToolbarMedia: Box get() = FloraTrellis.box("mobile", "profile", "edit_toolbar_media")!!
            val editToolbarEmoji: Box get() = FloraTrellis.box("mobile", "profile", "edit_toolbar_emoji")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "profile", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "profile", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "profile", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "profile", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "profile", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "profile", "tab_profile")!!
        }
        object ProfileUsername {
            val topBar: Box get() = FloraTrellis.box("mobile", "profile_username", "top_bar")!!
            val header: Box get() = FloraTrellis.box("mobile", "profile_username", "header")!!
            val profileCover: Box get() = FloraTrellis.box("mobile", "profile_username", "profile_cover")!!
            val profileInfo: Box get() = FloraTrellis.box("mobile", "profile_username", "profile_info")!!
            val profileAvatar: Box get() = FloraTrellis.box("mobile", "profile_username", "profile_avatar")!!
            val profileDisplayName: Box get() = FloraTrellis.box("mobile", "profile_username", "profile_display_name")!!
            val profileUsername: Box get() = FloraTrellis.box("mobile", "profile_username", "profile_username")!!
            val profileStats: Box get() = FloraTrellis.box("mobile", "profile_username", "profile_stats")!!
            val profileActions: Box get() = FloraTrellis.box("mobile", "profile_username", "profile_actions")!!
            val writeButton: Box get() = FloraTrellis.box("mobile", "profile_username", "write_button")!!
            val followButton: Box get() = FloraTrellis.box("mobile", "profile_username", "follow_button")!!
            val profileDetailsButton: Box get() = FloraTrellis.box("mobile", "profile_username", "profile_details_button")!!
            val postsList: Box get() = FloraTrellis.box("mobile", "profile_username", "posts_list")!!
            val profilePost: Box get() = FloraTrellis.box("mobile", "profile_username", "profile_post")!!
            val postAvatar: Box get() = FloraTrellis.box("mobile", "profile_username", "post_avatar")!!
            val postContent: Box get() = FloraTrellis.box("mobile", "profile_username", "post_content")!!
            val postAuthor: Box get() = FloraTrellis.box("mobile", "profile_username", "post_author")!!
            val postMore: Box get() = FloraTrellis.box("mobile", "profile_username", "post_more")!!
            val postText: Box get() = FloraTrellis.box("mobile", "profile_username", "post_text")!!
            val postActions: Box get() = FloraTrellis.box("mobile", "profile_username", "post_actions")!!
            val profileDetailsModal: Box get() = FloraTrellis.box("mobile", "profile_username", "profile_details_modal")!!
            val detailsDialog: Box get() = FloraTrellis.box("mobile", "profile_username", "details_dialog")!!
            val detailsTitle: Box get() = FloraTrellis.box("mobile", "profile_username", "details_title")!!
            val detailsClose: Box get() = FloraTrellis.box("mobile", "profile_username", "details_close")!!
            val detailsBody: Box get() = FloraTrellis.box("mobile", "profile_username", "details_body")!!
            val detailNameLabel: Box get() = FloraTrellis.box("mobile", "profile_username", "detail_name_label")!!
            val detailNameValue: Box get() = FloraTrellis.box("mobile", "profile_username", "detail_name_value")!!
            val detailUsernameLabel: Box get() = FloraTrellis.box("mobile", "profile_username", "detail_username_label")!!
            val detailUsernameValue: Box get() = FloraTrellis.box("mobile", "profile_username", "detail_username_value")!!
            val detailStatusLabel: Box get() = FloraTrellis.box("mobile", "profile_username", "detail_status_label")!!
            val detailStatusValue: Box get() = FloraTrellis.box("mobile", "profile_username", "detail_status_value")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "profile_username", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "profile_username", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "profile_username", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "profile_username", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "profile_username", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "profile_username", "tab_profile")!!
        }
        object Register {
            val topBar: Box get() = FloraTrellis.box("mobile", "register", "top_bar")!!
            val authContent: Box get() = FloraTrellis.box("mobile", "register", "auth_content")!!
            val logo: Box get() = FloraTrellis.box("mobile", "register", "logo")!!
            val authForm: Box get() = FloraTrellis.box("mobile", "register", "auth_form")!!
            val emailField: Box get() = FloraTrellis.box("mobile", "register", "email_field")!!
            val passwordField: Box get() = FloraTrellis.box("mobile", "register", "password_field")!!
            val confirmPasswordField: Box get() = FloraTrellis.box("mobile", "register", "confirm_password_field")!!
            val submit: Box get() = FloraTrellis.box("mobile", "register", "submit")!!
            val footer: Box get() = FloraTrellis.box("mobile", "register", "footer")!!
            val footerPrompt: Box get() = FloraTrellis.box("mobile", "register", "footer_prompt")!!
            val footerArrow: Box get() = FloraTrellis.box("mobile", "register", "footer_arrow")!!
            val footerAction: Box get() = FloraTrellis.box("mobile", "register", "footer_action")!!
            val busyOverlay: Box get() = FloraTrellis.box("mobile", "register", "busy_overlay")!!
            val busyIndicator: Box get() = FloraTrellis.box("mobile", "register", "busy_indicator")!!
            val error: Box get() = FloraTrellis.box("mobile", "register", "error")!!
            val errorText: Box get() = FloraTrellis.box("mobile", "register", "error_text")!!
        }
        object Settings {
            val topBar: Box get() = FloraTrellis.box("mobile", "settings", "top_bar")!!
            val statusBarFill: Box get() = FloraTrellis.box("mobile", "settings", "status_bar_fill")!!
            val menuButton: Box get() = FloraTrellis.box("mobile", "settings", "menu_button")!!
            val title: Box get() = FloraTrellis.box("mobile", "settings", "title")!!
            val discardButton: Box get() = FloraTrellis.box("mobile", "settings", "discard_button")!!
            val saveButton: Box get() = FloraTrellis.box("mobile", "settings", "save_button")!!
            val sectionsStrip: Box get() = FloraTrellis.box("mobile", "settings", "sections_strip")!!
            val sectionsChips: Box get() = FloraTrellis.box("mobile", "settings", "sections_chips")!!
            val sectionChip: Box get() = FloraTrellis.box("mobile", "settings", "section_chip")!!
            val sectionChipLabel: Box get() = FloraTrellis.box("mobile", "settings", "section_chip_label")!!
            val sectionIndicator: Box get() = FloraTrellis.box("mobile", "settings", "section_indicator")!!
            val sectionsDivider: Box get() = FloraTrellis.box("mobile", "settings", "sections_divider")!!
            val content: Box get() = FloraTrellis.box("mobile", "settings", "content")!!
            val avatarSection: Box get() = FloraTrellis.box("mobile", "settings", "avatar_section")!!
            val avatarSectionTitle: Box get() = FloraTrellis.box("mobile", "settings", "avatar_section_title")!!
            val avatarRow: Box get() = FloraTrellis.box("mobile", "settings", "avatar_row")!!
            val avatarImage: Box get() = FloraTrellis.box("mobile", "settings", "avatar_image")!!
            val avatarActions: Box get() = FloraTrellis.box("mobile", "settings", "avatar_actions")!!
            val changeAvatarButton: Box get() = FloraTrellis.box("mobile", "settings", "change_avatar_button")!!
            val deleteAvatarButton: Box get() = FloraTrellis.box("mobile", "settings", "delete_avatar_button")!!
            val profileSection: Box get() = FloraTrellis.box("mobile", "settings", "profile_section")!!
            val profileSectionTitle: Box get() = FloraTrellis.box("mobile", "settings", "profile_section_title")!!
            val displayNameField: Box get() = FloraTrellis.box("mobile", "settings", "display_name_field")!!
            val displayNameLabel: Box get() = FloraTrellis.box("mobile", "settings", "display_name_label")!!
            val displayNameInput: Box get() = FloraTrellis.box("mobile", "settings", "display_name_input")!!
            val usernameField: Box get() = FloraTrellis.box("mobile", "settings", "username_field")!!
            val usernameLabel: Box get() = FloraTrellis.box("mobile", "settings", "username_label")!!
            val usernameInput: Box get() = FloraTrellis.box("mobile", "settings", "username_input")!!
            val birthDateField: Box get() = FloraTrellis.box("mobile", "settings", "birth_date_field")!!
            val birthDateLabel: Box get() = FloraTrellis.box("mobile", "settings", "birth_date_label")!!
            val birthDateInput: Box get() = FloraTrellis.box("mobile", "settings", "birth_date_input")!!
            val statusField: Box get() = FloraTrellis.box("mobile", "settings", "status_field")!!
            val statusLabel: Box get() = FloraTrellis.box("mobile", "settings", "status_label")!!
            val statusInput: Box get() = FloraTrellis.box("mobile", "settings", "status_input")!!
            val settingsConfirmModal: Box get() = FloraTrellis.box("mobile", "settings", "settings_confirm_modal")!!
            val confirmCard: Box get() = FloraTrellis.box("mobile", "settings", "confirm_card")!!
            val confirmIcon: Box get() = FloraTrellis.box("mobile", "settings", "confirm_icon")!!
            val confirmTitle: Box get() = FloraTrellis.box("mobile", "settings", "confirm_title")!!
            val confirmBody: Box get() = FloraTrellis.box("mobile", "settings", "confirm_body")!!
            val confirmError: Box get() = FloraTrellis.box("mobile", "settings", "confirm_error")!!
            val confirmButton: Box get() = FloraTrellis.box("mobile", "settings", "confirm_button")!!
            val confirmCancelButton: Box get() = FloraTrellis.box("mobile", "settings", "confirm_cancel_button")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "settings", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "settings", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "settings", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "settings", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "settings", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "settings", "tab_profile")!!
        }
        object SettingsAccount {
            val topBar: Box get() = FloraTrellis.box("mobile", "settings_account", "top_bar")!!
            val statusBarFill: Box get() = FloraTrellis.box("mobile", "settings_account", "status_bar_fill")!!
            val menuButton: Box get() = FloraTrellis.box("mobile", "settings_account", "menu_button")!!
            val title: Box get() = FloraTrellis.box("mobile", "settings_account", "title")!!
            val discardButton: Box get() = FloraTrellis.box("mobile", "settings_account", "discard_button")!!
            val saveButton: Box get() = FloraTrellis.box("mobile", "settings_account", "save_button")!!
            val sectionsStrip: Box get() = FloraTrellis.box("mobile", "settings_account", "sections_strip")!!
            val sectionsChips: Box get() = FloraTrellis.box("mobile", "settings_account", "sections_chips")!!
            val sectionChip: Box get() = FloraTrellis.box("mobile", "settings_account", "section_chip")!!
            val sectionChipLabel: Box get() = FloraTrellis.box("mobile", "settings_account", "section_chip_label")!!
            val sectionIndicator: Box get() = FloraTrellis.box("mobile", "settings_account", "section_indicator")!!
            val sectionsDivider: Box get() = FloraTrellis.box("mobile", "settings_account", "sections_divider")!!
            val content: Box get() = FloraTrellis.box("mobile", "settings_account", "content")!!
            val avatarSection: Box get() = FloraTrellis.box("mobile", "settings_account", "avatar_section")!!
            val avatarSectionTitle: Box get() = FloraTrellis.box("mobile", "settings_account", "avatar_section_title")!!
            val avatarRow: Box get() = FloraTrellis.box("mobile", "settings_account", "avatar_row")!!
            val avatarImage: Box get() = FloraTrellis.box("mobile", "settings_account", "avatar_image")!!
            val avatarActions: Box get() = FloraTrellis.box("mobile", "settings_account", "avatar_actions")!!
            val changeAvatarButton: Box get() = FloraTrellis.box("mobile", "settings_account", "change_avatar_button")!!
            val deleteAvatarButton: Box get() = FloraTrellis.box("mobile", "settings_account", "delete_avatar_button")!!
            val profileSection: Box get() = FloraTrellis.box("mobile", "settings_account", "profile_section")!!
            val profileSectionTitle: Box get() = FloraTrellis.box("mobile", "settings_account", "profile_section_title")!!
            val displayNameField: Box get() = FloraTrellis.box("mobile", "settings_account", "display_name_field")!!
            val displayNameLabel: Box get() = FloraTrellis.box("mobile", "settings_account", "display_name_label")!!
            val displayNameInput: Box get() = FloraTrellis.box("mobile", "settings_account", "display_name_input")!!
            val usernameField: Box get() = FloraTrellis.box("mobile", "settings_account", "username_field")!!
            val usernameLabel: Box get() = FloraTrellis.box("mobile", "settings_account", "username_label")!!
            val usernameInput: Box get() = FloraTrellis.box("mobile", "settings_account", "username_input")!!
            val birthDateField: Box get() = FloraTrellis.box("mobile", "settings_account", "birth_date_field")!!
            val birthDateLabel: Box get() = FloraTrellis.box("mobile", "settings_account", "birth_date_label")!!
            val birthDateInput: Box get() = FloraTrellis.box("mobile", "settings_account", "birth_date_input")!!
            val statusField: Box get() = FloraTrellis.box("mobile", "settings_account", "status_field")!!
            val statusLabel: Box get() = FloraTrellis.box("mobile", "settings_account", "status_label")!!
            val statusInput: Box get() = FloraTrellis.box("mobile", "settings_account", "status_input")!!
            val settingsConfirmModal: Box get() = FloraTrellis.box("mobile", "settings_account", "settings_confirm_modal")!!
            val confirmCard: Box get() = FloraTrellis.box("mobile", "settings_account", "confirm_card")!!
            val confirmIcon: Box get() = FloraTrellis.box("mobile", "settings_account", "confirm_icon")!!
            val confirmTitle: Box get() = FloraTrellis.box("mobile", "settings_account", "confirm_title")!!
            val confirmBody: Box get() = FloraTrellis.box("mobile", "settings_account", "confirm_body")!!
            val confirmError: Box get() = FloraTrellis.box("mobile", "settings_account", "confirm_error")!!
            val confirmButton: Box get() = FloraTrellis.box("mobile", "settings_account", "confirm_button")!!
            val confirmCancelButton: Box get() = FloraTrellis.box("mobile", "settings_account", "confirm_cancel_button")!!
            val avatarDeleteAlert: Box get() = FloraTrellis.box("mobile", "settings_account", "avatar_delete_alert")!!
            val avatarDeleteDialog: Box get() = FloraTrellis.box("mobile", "settings_account", "avatar_delete_dialog")!!
            val avatarDeleteTitle: Box get() = FloraTrellis.box("mobile", "settings_account", "avatar_delete_title")!!
            val avatarDeleteMessage: Box get() = FloraTrellis.box("mobile", "settings_account", "avatar_delete_message")!!
            val avatarDeleteCancel: Box get() = FloraTrellis.box("mobile", "settings_account", "avatar_delete_cancel")!!
            val avatarDeleteConfirm: Box get() = FloraTrellis.box("mobile", "settings_account", "avatar_delete_confirm")!!
            val logoutConfirmAlert: Box get() = FloraTrellis.box("mobile", "settings_account", "logout_confirm_alert")!!
            val logoutAlertDialog: Box get() = FloraTrellis.box("mobile", "settings_account", "logout_alert_dialog")!!
            val logoutAlertTitle: Box get() = FloraTrellis.box("mobile", "settings_account", "logout_alert_title")!!
            val logoutAlertMessage: Box get() = FloraTrellis.box("mobile", "settings_account", "logout_alert_message")!!
            val logoutAlertCancel: Box get() = FloraTrellis.box("mobile", "settings_account", "logout_alert_cancel")!!
            val logoutAlertConfirm: Box get() = FloraTrellis.box("mobile", "settings_account", "logout_alert_confirm")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "settings_account", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "settings_account", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "settings_account", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "settings_account", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "settings_account", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "settings_account", "tab_profile")!!
        }
        object SettingsCustomization {
            val topBar: Box get() = FloraTrellis.box("mobile", "settings_customization", "top_bar")!!
            val statusBarFill: Box get() = FloraTrellis.box("mobile", "settings_customization", "status_bar_fill")!!
            val menuButton: Box get() = FloraTrellis.box("mobile", "settings_customization", "menu_button")!!
            val title: Box get() = FloraTrellis.box("mobile", "settings_customization", "title")!!
            val discardButton: Box get() = FloraTrellis.box("mobile", "settings_customization", "discard_button")!!
            val saveButton: Box get() = FloraTrellis.box("mobile", "settings_customization", "save_button")!!
            val sectionsStrip: Box get() = FloraTrellis.box("mobile", "settings_customization", "sections_strip")!!
            val sectionsChips: Box get() = FloraTrellis.box("mobile", "settings_customization", "sections_chips")!!
            val sectionChip: Box get() = FloraTrellis.box("mobile", "settings_customization", "section_chip")!!
            val sectionChipLabel: Box get() = FloraTrellis.box("mobile", "settings_customization", "section_chip_label")!!
            val sectionIndicator: Box get() = FloraTrellis.box("mobile", "settings_customization", "section_indicator")!!
            val sectionsDivider: Box get() = FloraTrellis.box("mobile", "settings_customization", "sections_divider")!!
            val content: Box get() = FloraTrellis.box("mobile", "settings_customization", "content")!!
            val themeSection: Box get() = FloraTrellis.box("mobile", "settings_customization", "theme_section")!!
            val themeSectionTitle: Box get() = FloraTrellis.box("mobile", "settings_customization", "theme_section_title")!!
            val themeOptions: Box get() = FloraTrellis.box("mobile", "settings_customization", "theme_options")!!
            val themeOptionCard: Box get() = FloraTrellis.box("mobile", "settings_customization", "theme_option_card")!!
            val themePreview: Box get() = FloraTrellis.box("mobile", "settings_customization", "theme_preview")!!
            val themePreviewSidebar: Box get() = FloraTrellis.box("mobile", "settings_customization", "theme_preview_sidebar")!!
            val themeCardInfo: Box get() = FloraTrellis.box("mobile", "settings_customization", "theme_card_info")!!
            val themeCardTitle: Box get() = FloraTrellis.box("mobile", "settings_customization", "theme_card_title")!!
            val themeCardDescription: Box get() = FloraTrellis.box("mobile", "settings_customization", "theme_card_description")!!
            val themeCheck: Box get() = FloraTrellis.box("mobile", "settings_customization", "theme_check")!!
            val settingsConfirmModal: Box get() = FloraTrellis.box("mobile", "settings_customization", "settings_confirm_modal")!!
            val confirmCard: Box get() = FloraTrellis.box("mobile", "settings_customization", "confirm_card")!!
            val confirmIcon: Box get() = FloraTrellis.box("mobile", "settings_customization", "confirm_icon")!!
            val confirmTitle: Box get() = FloraTrellis.box("mobile", "settings_customization", "confirm_title")!!
            val confirmBody: Box get() = FloraTrellis.box("mobile", "settings_customization", "confirm_body")!!
            val confirmError: Box get() = FloraTrellis.box("mobile", "settings_customization", "confirm_error")!!
            val confirmButton: Box get() = FloraTrellis.box("mobile", "settings_customization", "confirm_button")!!
            val confirmCancelButton: Box get() = FloraTrellis.box("mobile", "settings_customization", "confirm_cancel_button")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "settings_customization", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "settings_customization", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "settings_customization", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "settings_customization", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "settings_customization", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "settings_customization", "tab_profile")!!
        }
        object SettingsFeed {
            val topBar: Box get() = FloraTrellis.box("mobile", "settings_feed", "top_bar")!!
            val statusBarFill: Box get() = FloraTrellis.box("mobile", "settings_feed", "status_bar_fill")!!
            val menuButton: Box get() = FloraTrellis.box("mobile", "settings_feed", "menu_button")!!
            val title: Box get() = FloraTrellis.box("mobile", "settings_feed", "title")!!
            val discardButton: Box get() = FloraTrellis.box("mobile", "settings_feed", "discard_button")!!
            val saveButton: Box get() = FloraTrellis.box("mobile", "settings_feed", "save_button")!!
            val sectionsStrip: Box get() = FloraTrellis.box("mobile", "settings_feed", "sections_strip")!!
            val sectionsChips: Box get() = FloraTrellis.box("mobile", "settings_feed", "sections_chips")!!
            val sectionChip: Box get() = FloraTrellis.box("mobile", "settings_feed", "section_chip")!!
            val sectionChipLabel: Box get() = FloraTrellis.box("mobile", "settings_feed", "section_chip_label")!!
            val sectionIndicator: Box get() = FloraTrellis.box("mobile", "settings_feed", "section_indicator")!!
            val sectionsDivider: Box get() = FloraTrellis.box("mobile", "settings_feed", "sections_divider")!!
            val content: Box get() = FloraTrellis.box("mobile", "settings_feed", "content")!!
            val recommendationsSection: Box get() = FloraTrellis.box("mobile", "settings_feed", "recommendations_section")!!
            val recommendationsTitle: Box get() = FloraTrellis.box("mobile", "settings_feed", "recommendations_title")!!
            val freshnessField: Box get() = FloraTrellis.box("mobile", "settings_feed", "freshness_field")!!
            val freshnessLabel: Box get() = FloraTrellis.box("mobile", "settings_feed", "freshness_label")!!
            val freshnessSelect: Box get() = FloraTrellis.box("mobile", "settings_feed", "freshness_select")!!
            val explorationField: Box get() = FloraTrellis.box("mobile", "settings_feed", "exploration_field")!!
            val explorationLabel: Box get() = FloraTrellis.box("mobile", "settings_feed", "exploration_label")!!
            val explorationSelect: Box get() = FloraTrellis.box("mobile", "settings_feed", "exploration_select")!!
            val authorDiversityField: Box get() = FloraTrellis.box("mobile", "settings_feed", "author_diversity_field")!!
            val authorDiversityLabel: Box get() = FloraTrellis.box("mobile", "settings_feed", "author_diversity_label")!!
            val authorDiversitySelect: Box get() = FloraTrellis.box("mobile", "settings_feed", "author_diversity_select")!!
            val seenPostsField: Box get() = FloraTrellis.box("mobile", "settings_feed", "seen_posts_field")!!
            val seenPostsLabel: Box get() = FloraTrellis.box("mobile", "settings_feed", "seen_posts_label")!!
            val seenPostsSelect: Box get() = FloraTrellis.box("mobile", "settings_feed", "seen_posts_select")!!
            val contentSection: Box get() = FloraTrellis.box("mobile", "settings_feed", "content_section")!!
            val contentSectionTitle: Box get() = FloraTrellis.box("mobile", "settings_feed", "content_section_title")!!
            val repostsCard: Box get() = FloraTrellis.box("mobile", "settings_feed", "reposts_card")!!
            val repostsInfo: Box get() = FloraTrellis.box("mobile", "settings_feed", "reposts_info")!!
            val repostsTitle: Box get() = FloraTrellis.box("mobile", "settings_feed", "reposts_title")!!
            val repostsDescription: Box get() = FloraTrellis.box("mobile", "settings_feed", "reposts_description")!!
            val repostsSwitch: Box get() = FloraTrellis.box("mobile", "settings_feed", "reposts_switch")!!
            val communityPostsCard: Box get() = FloraTrellis.box("mobile", "settings_feed", "community_posts_card")!!
            val communityPostsInfo: Box get() = FloraTrellis.box("mobile", "settings_feed", "community_posts_info")!!
            val communityPostsTitle: Box get() = FloraTrellis.box("mobile", "settings_feed", "community_posts_title")!!
            val communityPostsDescription: Box get() = FloraTrellis.box("mobile", "settings_feed", "community_posts_description")!!
            val communityPostsSwitch: Box get() = FloraTrellis.box("mobile", "settings_feed", "community_posts_switch")!!
            val selectSheetOverlay: Box get() = FloraTrellis.box("mobile", "settings_feed", "select_sheet_overlay")!!
            val selectSheetCard: Box get() = FloraTrellis.box("mobile", "settings_feed", "select_sheet_card")!!
            val selectSheetTitle: Box get() = FloraTrellis.box("mobile", "settings_feed", "select_sheet_title")!!
            val selectSheetOptions: Box get() = FloraTrellis.box("mobile", "settings_feed", "select_sheet_options")!!
            val selectOptionRow: Box get() = FloraTrellis.box("mobile", "settings_feed", "select_option_row")!!
            val selectOptionLabel: Box get() = FloraTrellis.box("mobile", "settings_feed", "select_option_label")!!
            val selectOptionCheck: Box get() = FloraTrellis.box("mobile", "settings_feed", "select_option_check")!!
            val feedHiddenModal: Box get() = FloraTrellis.box("mobile", "settings_feed", "feed_hidden_modal")!!
            val feedHiddenCard: Box get() = FloraTrellis.box("mobile", "settings_feed", "feed_hidden_card")!!
            val feedHiddenHeader: Box get() = FloraTrellis.box("mobile", "settings_feed", "feed_hidden_header")!!
            val feedHiddenTitle: Box get() = FloraTrellis.box("mobile", "settings_feed", "feed_hidden_title")!!
            val feedHiddenClose: Box get() = FloraTrellis.box("mobile", "settings_feed", "feed_hidden_close")!!
            val feedHiddenBody: Box get() = FloraTrellis.box("mobile", "settings_feed", "feed_hidden_body")!!
            val feedHiddenError: Box get() = FloraTrellis.box("mobile", "settings_feed", "feed_hidden_error")!!
            val feedHiddenList: Box get() = FloraTrellis.box("mobile", "settings_feed", "feed_hidden_list")!!
            val hiddenAuthorsLabel: Box get() = FloraTrellis.box("mobile", "settings_feed", "hidden_authors_label")!!
            val hiddenAuthorsList: Box get() = FloraTrellis.box("mobile", "settings_feed", "hidden_authors_list")!!
            val hiddenAuthorRow: Box get() = FloraTrellis.box("mobile", "settings_feed", "hidden_author_row")!!
            val hiddenAuthorCopy: Box get() = FloraTrellis.box("mobile", "settings_feed", "hidden_author_copy")!!
            val hiddenAuthorName: Box get() = FloraTrellis.box("mobile", "settings_feed", "hidden_author_name")!!
            val hiddenAuthorHandle: Box get() = FloraTrellis.box("mobile", "settings_feed", "hidden_author_handle")!!
            val hiddenAuthorAction: Box get() = FloraTrellis.box("mobile", "settings_feed", "hidden_author_action")!!
            val hiddenCommunitiesLabel: Box get() = FloraTrellis.box("mobile", "settings_feed", "hidden_communities_label")!!
            val hiddenCommunitiesList: Box get() = FloraTrellis.box("mobile", "settings_feed", "hidden_communities_list")!!
            val hiddenCommunityRow: Box get() = FloraTrellis.box("mobile", "settings_feed", "hidden_community_row")!!
            val hiddenCommunityCopy: Box get() = FloraTrellis.box("mobile", "settings_feed", "hidden_community_copy")!!
            val hiddenCommunityName: Box get() = FloraTrellis.box("mobile", "settings_feed", "hidden_community_name")!!
            val hiddenCommunitySlug: Box get() = FloraTrellis.box("mobile", "settings_feed", "hidden_community_slug")!!
            val hiddenCommunityAction: Box get() = FloraTrellis.box("mobile", "settings_feed", "hidden_community_action")!!
            val settingsConfirmModal: Box get() = FloraTrellis.box("mobile", "settings_feed", "settings_confirm_modal")!!
            val confirmCard: Box get() = FloraTrellis.box("mobile", "settings_feed", "confirm_card")!!
            val confirmIcon: Box get() = FloraTrellis.box("mobile", "settings_feed", "confirm_icon")!!
            val confirmTitle: Box get() = FloraTrellis.box("mobile", "settings_feed", "confirm_title")!!
            val confirmBody: Box get() = FloraTrellis.box("mobile", "settings_feed", "confirm_body")!!
            val confirmError: Box get() = FloraTrellis.box("mobile", "settings_feed", "confirm_error")!!
            val confirmButton: Box get() = FloraTrellis.box("mobile", "settings_feed", "confirm_button")!!
            val confirmCancelButton: Box get() = FloraTrellis.box("mobile", "settings_feed", "confirm_cancel_button")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "settings_feed", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "settings_feed", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "settings_feed", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "settings_feed", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "settings_feed", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "settings_feed", "tab_profile")!!
        }
        object SettingsNotifications {
            val topBar: Box get() = FloraTrellis.box("mobile", "settings_notifications", "top_bar")!!
            val statusBarFill: Box get() = FloraTrellis.box("mobile", "settings_notifications", "status_bar_fill")!!
            val menuButton: Box get() = FloraTrellis.box("mobile", "settings_notifications", "menu_button")!!
            val title: Box get() = FloraTrellis.box("mobile", "settings_notifications", "title")!!
            val discardButton: Box get() = FloraTrellis.box("mobile", "settings_notifications", "discard_button")!!
            val saveButton: Box get() = FloraTrellis.box("mobile", "settings_notifications", "save_button")!!
            val sectionsStrip: Box get() = FloraTrellis.box("mobile", "settings_notifications", "sections_strip")!!
            val sectionsChips: Box get() = FloraTrellis.box("mobile", "settings_notifications", "sections_chips")!!
            val sectionChip: Box get() = FloraTrellis.box("mobile", "settings_notifications", "section_chip")!!
            val sectionChipLabel: Box get() = FloraTrellis.box("mobile", "settings_notifications", "section_chip_label")!!
            val sectionIndicator: Box get() = FloraTrellis.box("mobile", "settings_notifications", "section_indicator")!!
            val sectionsDivider: Box get() = FloraTrellis.box("mobile", "settings_notifications", "sections_divider")!!
            val content: Box get() = FloraTrellis.box("mobile", "settings_notifications", "content")!!
            val channelsSection: Box get() = FloraTrellis.box("mobile", "settings_notifications", "channels_section")!!
            val channelsTitle: Box get() = FloraTrellis.box("mobile", "settings_notifications", "channels_title")!!
            val pushNotificationsCard: Box get() = FloraTrellis.box("mobile", "settings_notifications", "push_notifications_card")!!
            val pushNotificationsInfo: Box get() = FloraTrellis.box("mobile", "settings_notifications", "push_notifications_info")!!
            val pushNotificationsTitle: Box get() = FloraTrellis.box("mobile", "settings_notifications", "push_notifications_title")!!
            val pushNotificationsDescription: Box get() = FloraTrellis.box("mobile", "settings_notifications", "push_notifications_description")!!
            val pushNotificationsSwitch: Box get() = FloraTrellis.box("mobile", "settings_notifications", "push_notifications_switch")!!
            val emailNotificationsCard: Box get() = FloraTrellis.box("mobile", "settings_notifications", "email_notifications_card")!!
            val emailNotificationsInfo: Box get() = FloraTrellis.box("mobile", "settings_notifications", "email_notifications_info")!!
            val emailNotificationsTitle: Box get() = FloraTrellis.box("mobile", "settings_notifications", "email_notifications_title")!!
            val emailNotificationsDescription: Box get() = FloraTrellis.box("mobile", "settings_notifications", "email_notifications_description")!!
            val emailNotificationsSwitch: Box get() = FloraTrellis.box("mobile", "settings_notifications", "email_notifications_switch")!!
            val messageTextCard: Box get() = FloraTrellis.box("mobile", "settings_notifications", "message_text_card")!!
            val messageTextInfo: Box get() = FloraTrellis.box("mobile", "settings_notifications", "message_text_info")!!
            val messageTextTitle: Box get() = FloraTrellis.box("mobile", "settings_notifications", "message_text_title")!!
            val messageTextDescription: Box get() = FloraTrellis.box("mobile", "settings_notifications", "message_text_description")!!
            val messageTextSwitch: Box get() = FloraTrellis.box("mobile", "settings_notifications", "message_text_switch")!!
            val quietSection: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_section")!!
            val quietSectionTitle: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_section_title")!!
            val quietCard: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_card")!!
            val quietToggleRow: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_toggle_row")!!
            val quietToggleInfo: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_toggle_info")!!
            val quietToggleTitle: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_toggle_title")!!
            val quietToggleDescription: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_toggle_description")!!
            val quietToggleSwitch: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_toggle_switch")!!
            val quietExpand: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_expand")!!
            val quietTimeRow: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_time_row")!!
            val quietFromField: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_from_field")!!
            val quietFromLabel: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_from_label")!!
            val quietFromInput: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_from_input")!!
            val quietToField: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_to_field")!!
            val quietToLabel: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_to_label")!!
            val quietToInput: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_to_input")!!
            val quietImportantRow: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_important_row")!!
            val quietImportantCheckbox: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_important_checkbox")!!
            val quietImportantLabel: Box get() = FloraTrellis.box("mobile", "settings_notifications", "quiet_important_label")!!
            val settingsConfirmModal: Box get() = FloraTrellis.box("mobile", "settings_notifications", "settings_confirm_modal")!!
            val confirmCard: Box get() = FloraTrellis.box("mobile", "settings_notifications", "confirm_card")!!
            val confirmIcon: Box get() = FloraTrellis.box("mobile", "settings_notifications", "confirm_icon")!!
            val confirmTitle: Box get() = FloraTrellis.box("mobile", "settings_notifications", "confirm_title")!!
            val confirmBody: Box get() = FloraTrellis.box("mobile", "settings_notifications", "confirm_body")!!
            val confirmError: Box get() = FloraTrellis.box("mobile", "settings_notifications", "confirm_error")!!
            val confirmButton: Box get() = FloraTrellis.box("mobile", "settings_notifications", "confirm_button")!!
            val confirmCancelButton: Box get() = FloraTrellis.box("mobile", "settings_notifications", "confirm_cancel_button")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "settings_notifications", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "settings_notifications", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "settings_notifications", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "settings_notifications", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "settings_notifications", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "settings_notifications", "tab_profile")!!
        }
        object SettingsPrivacy {
            val topBar: Box get() = FloraTrellis.box("mobile", "settings_privacy", "top_bar")!!
            val statusBarFill: Box get() = FloraTrellis.box("mobile", "settings_privacy", "status_bar_fill")!!
            val menuButton: Box get() = FloraTrellis.box("mobile", "settings_privacy", "menu_button")!!
            val title: Box get() = FloraTrellis.box("mobile", "settings_privacy", "title")!!
            val discardButton: Box get() = FloraTrellis.box("mobile", "settings_privacy", "discard_button")!!
            val saveButton: Box get() = FloraTrellis.box("mobile", "settings_privacy", "save_button")!!
            val sectionsStrip: Box get() = FloraTrellis.box("mobile", "settings_privacy", "sections_strip")!!
            val sectionsChips: Box get() = FloraTrellis.box("mobile", "settings_privacy", "sections_chips")!!
            val sectionChip: Box get() = FloraTrellis.box("mobile", "settings_privacy", "section_chip")!!
            val sectionChipLabel: Box get() = FloraTrellis.box("mobile", "settings_privacy", "section_chip_label")!!
            val sectionIndicator: Box get() = FloraTrellis.box("mobile", "settings_privacy", "section_indicator")!!
            val sectionsDivider: Box get() = FloraTrellis.box("mobile", "settings_privacy", "sections_divider")!!
            val content: Box get() = FloraTrellis.box("mobile", "settings_privacy", "content")!!
            val profileVisibilitySection: Box get() = FloraTrellis.box("mobile", "settings_privacy", "profile_visibility_section")!!
            val profileVisibilityTitle: Box get() = FloraTrellis.box("mobile", "settings_privacy", "profile_visibility_title")!!
            val friendsVisibilityField: Box get() = FloraTrellis.box("mobile", "settings_privacy", "friends_visibility_field")!!
            val friendsVisibilityLabel: Box get() = FloraTrellis.box("mobile", "settings_privacy", "friends_visibility_label")!!
            val friendsVisibilitySelect: Box get() = FloraTrellis.box("mobile", "settings_privacy", "friends_visibility_select")!!
            val subscriptionsVisibilityField: Box get() = FloraTrellis.box("mobile", "settings_privacy", "subscriptions_visibility_field")!!
            val subscriptionsVisibilityLabel: Box get() = FloraTrellis.box("mobile", "settings_privacy", "subscriptions_visibility_label")!!
            val subscriptionsVisibilitySelect: Box get() = FloraTrellis.box("mobile", "settings_privacy", "subscriptions_visibility_select")!!
            val postsVisibilityField: Box get() = FloraTrellis.box("mobile", "settings_privacy", "posts_visibility_field")!!
            val postsVisibilityLabel: Box get() = FloraTrellis.box("mobile", "settings_privacy", "posts_visibility_label")!!
            val postsVisibilitySelect: Box get() = FloraTrellis.box("mobile", "settings_privacy", "posts_visibility_select")!!
            val likesVisibilityField: Box get() = FloraTrellis.box("mobile", "settings_privacy", "likes_visibility_field")!!
            val likesVisibilityLabel: Box get() = FloraTrellis.box("mobile", "settings_privacy", "likes_visibility_label")!!
            val likesVisibilitySelect: Box get() = FloraTrellis.box("mobile", "settings_privacy", "likes_visibility_select")!!
            val repostsVisibilityField: Box get() = FloraTrellis.box("mobile", "settings_privacy", "reposts_visibility_field")!!
            val repostsVisibilityLabel: Box get() = FloraTrellis.box("mobile", "settings_privacy", "reposts_visibility_label")!!
            val repostsVisibilitySelect: Box get() = FloraTrellis.box("mobile", "settings_privacy", "reposts_visibility_select")!!
            val interactionSection: Box get() = FloraTrellis.box("mobile", "settings_privacy", "interaction_section")!!
            val interactionTitle: Box get() = FloraTrellis.box("mobile", "settings_privacy", "interaction_title")!!
            val messagesFromField: Box get() = FloraTrellis.box("mobile", "settings_privacy", "messages_from_field")!!
            val messagesFromLabel: Box get() = FloraTrellis.box("mobile", "settings_privacy", "messages_from_label")!!
            val messagesFromSelect: Box get() = FloraTrellis.box("mobile", "settings_privacy", "messages_from_select")!!
            val commentsFromField: Box get() = FloraTrellis.box("mobile", "settings_privacy", "comments_from_field")!!
            val commentsFromLabel: Box get() = FloraTrellis.box("mobile", "settings_privacy", "comments_from_label")!!
            val commentsFromSelect: Box get() = FloraTrellis.box("mobile", "settings_privacy", "comments_from_select")!!
            val selectSheetOverlay: Box get() = FloraTrellis.box("mobile", "settings_privacy", "select_sheet_overlay")!!
            val selectSheetCard: Box get() = FloraTrellis.box("mobile", "settings_privacy", "select_sheet_card")!!
            val selectSheetTitle: Box get() = FloraTrellis.box("mobile", "settings_privacy", "select_sheet_title")!!
            val selectSheetOptions: Box get() = FloraTrellis.box("mobile", "settings_privacy", "select_sheet_options")!!
            val selectOptionRow: Box get() = FloraTrellis.box("mobile", "settings_privacy", "select_option_row")!!
            val selectOptionLabel: Box get() = FloraTrellis.box("mobile", "settings_privacy", "select_option_label")!!
            val selectOptionCheck: Box get() = FloraTrellis.box("mobile", "settings_privacy", "select_option_check")!!
            val blocklistModal: Box get() = FloraTrellis.box("mobile", "settings_privacy", "blocklist_modal")!!
            val blocklistCard: Box get() = FloraTrellis.box("mobile", "settings_privacy", "blocklist_card")!!
            val blocklistHeader: Box get() = FloraTrellis.box("mobile", "settings_privacy", "blocklist_header")!!
            val blocklistTitle: Box get() = FloraTrellis.box("mobile", "settings_privacy", "blocklist_title")!!
            val blocklistClose: Box get() = FloraTrellis.box("mobile", "settings_privacy", "blocklist_close")!!
            val blocklistBody: Box get() = FloraTrellis.box("mobile", "settings_privacy", "blocklist_body")!!
            val blocklistAddRow: Box get() = FloraTrellis.box("mobile", "settings_privacy", "blocklist_add_row")!!
            val blocklistInput: Box get() = FloraTrellis.box("mobile", "settings_privacy", "blocklist_input")!!
            val blocklistAddButton: Box get() = FloraTrellis.box("mobile", "settings_privacy", "blocklist_add_button")!!
            val blocklistError: Box get() = FloraTrellis.box("mobile", "settings_privacy", "blocklist_error")!!
            val blocklistList: Box get() = FloraTrellis.box("mobile", "settings_privacy", "blocklist_list")!!
            val blocklistRow: Box get() = FloraTrellis.box("mobile", "settings_privacy", "blocklist_row")!!
            val blocklistRowCopy: Box get() = FloraTrellis.box("mobile", "settings_privacy", "blocklist_row_copy")!!
            val blocklistRowTitle: Box get() = FloraTrellis.box("mobile", "settings_privacy", "blocklist_row_title")!!
            val blocklistRowHandle: Box get() = FloraTrellis.box("mobile", "settings_privacy", "blocklist_row_handle")!!
            val blocklistUnblockButton: Box get() = FloraTrellis.box("mobile", "settings_privacy", "blocklist_unblock_button")!!
            val settingsConfirmModal: Box get() = FloraTrellis.box("mobile", "settings_privacy", "settings_confirm_modal")!!
            val confirmCard: Box get() = FloraTrellis.box("mobile", "settings_privacy", "confirm_card")!!
            val confirmIcon: Box get() = FloraTrellis.box("mobile", "settings_privacy", "confirm_icon")!!
            val confirmTitle: Box get() = FloraTrellis.box("mobile", "settings_privacy", "confirm_title")!!
            val confirmBody: Box get() = FloraTrellis.box("mobile", "settings_privacy", "confirm_body")!!
            val confirmError: Box get() = FloraTrellis.box("mobile", "settings_privacy", "confirm_error")!!
            val confirmButton: Box get() = FloraTrellis.box("mobile", "settings_privacy", "confirm_button")!!
            val confirmCancelButton: Box get() = FloraTrellis.box("mobile", "settings_privacy", "confirm_cancel_button")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "settings_privacy", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "settings_privacy", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "settings_privacy", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "settings_privacy", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "settings_privacy", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "settings_privacy", "tab_profile")!!
        }
        object SettingsSecurity {
            val topBar: Box get() = FloraTrellis.box("mobile", "settings_security", "top_bar")!!
            val statusBarFill: Box get() = FloraTrellis.box("mobile", "settings_security", "status_bar_fill")!!
            val menuButton: Box get() = FloraTrellis.box("mobile", "settings_security", "menu_button")!!
            val title: Box get() = FloraTrellis.box("mobile", "settings_security", "title")!!
            val discardButton: Box get() = FloraTrellis.box("mobile", "settings_security", "discard_button")!!
            val saveButton: Box get() = FloraTrellis.box("mobile", "settings_security", "save_button")!!
            val sectionsStrip: Box get() = FloraTrellis.box("mobile", "settings_security", "sections_strip")!!
            val sectionsChips: Box get() = FloraTrellis.box("mobile", "settings_security", "sections_chips")!!
            val sectionChip: Box get() = FloraTrellis.box("mobile", "settings_security", "section_chip")!!
            val sectionChipLabel: Box get() = FloraTrellis.box("mobile", "settings_security", "section_chip_label")!!
            val sectionIndicator: Box get() = FloraTrellis.box("mobile", "settings_security", "section_indicator")!!
            val sectionsDivider: Box get() = FloraTrellis.box("mobile", "settings_security", "sections_divider")!!
            val content: Box get() = FloraTrellis.box("mobile", "settings_security", "content")!!
            val loginSection: Box get() = FloraTrellis.box("mobile", "settings_security", "login_section")!!
            val loginSectionTitle: Box get() = FloraTrellis.box("mobile", "settings_security", "login_section_title")!!
            val emailField: Box get() = FloraTrellis.box("mobile", "settings_security", "email_field")!!
            val emailLabelRow: Box get() = FloraTrellis.box("mobile", "settings_security", "email_label_row")!!
            val emailLabel: Box get() = FloraTrellis.box("mobile", "settings_security", "email_label")!!
            val emailStatusIcon: Box get() = FloraTrellis.box("mobile", "settings_security", "email_status_icon")!!
            val emailInput: Box get() = FloraTrellis.box("mobile", "settings_security", "email_input")!!
            val phoneField: Box get() = FloraTrellis.box("mobile", "settings_security", "phone_field")!!
            val phoneLabelRow: Box get() = FloraTrellis.box("mobile", "settings_security", "phone_label_row")!!
            val phoneLabel: Box get() = FloraTrellis.box("mobile", "settings_security", "phone_label")!!
            val phoneStatusIcon: Box get() = FloraTrellis.box("mobile", "settings_security", "phone_status_icon")!!
            val phoneInput: Box get() = FloraTrellis.box("mobile", "settings_security", "phone_input")!!
            val phoneCountryFlag: Box get() = FloraTrellis.box("mobile", "settings_security", "phone_country_flag")!!
            val passwordField: Box get() = FloraTrellis.box("mobile", "settings_security", "password_field")!!
            val passwordLabel: Box get() = FloraTrellis.box("mobile", "settings_security", "password_label")!!
            val passwordInput: Box get() = FloraTrellis.box("mobile", "settings_security", "password_input")!!
            val deleteSection: Box get() = FloraTrellis.box("mobile", "settings_security", "delete_section")!!
            val deleteSectionTitle: Box get() = FloraTrellis.box("mobile", "settings_security", "delete_section_title")!!
            val deleteAccountCard: Box get() = FloraTrellis.box("mobile", "settings_security", "delete_account_card")!!
            val deleteAccountInfo: Box get() = FloraTrellis.box("mobile", "settings_security", "delete_account_info")!!
            val deleteAccountTitle: Box get() = FloraTrellis.box("mobile", "settings_security", "delete_account_title")!!
            val deleteAccountDescription: Box get() = FloraTrellis.box("mobile", "settings_security", "delete_account_description")!!
            val deleteAccountButton: Box get() = FloraTrellis.box("mobile", "settings_security", "delete_account_button")!!
            val securityHintModal: Box get() = FloraTrellis.box("mobile", "settings_security", "security_hint_modal")!!
            val securityHintPanel: Box get() = FloraTrellis.box("mobile", "settings_security", "security_hint_panel")!!
            val securityHintText: Box get() = FloraTrellis.box("mobile", "settings_security", "security_hint_text")!!
            val settingsConfirmModal: Box get() = FloraTrellis.box("mobile", "settings_security", "settings_confirm_modal")!!
            val confirmCard: Box get() = FloraTrellis.box("mobile", "settings_security", "confirm_card")!!
            val confirmIcon: Box get() = FloraTrellis.box("mobile", "settings_security", "confirm_icon")!!
            val confirmTitle: Box get() = FloraTrellis.box("mobile", "settings_security", "confirm_title")!!
            val confirmBody: Box get() = FloraTrellis.box("mobile", "settings_security", "confirm_body")!!
            val confirmError: Box get() = FloraTrellis.box("mobile", "settings_security", "confirm_error")!!
            val confirmButton: Box get() = FloraTrellis.box("mobile", "settings_security", "confirm_button")!!
            val confirmCancelButton: Box get() = FloraTrellis.box("mobile", "settings_security", "confirm_cancel_button")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "settings_security", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "settings_security", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "settings_security", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "settings_security", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "settings_security", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "settings_security", "tab_profile")!!
        }
        object SettingsUpdates {
            val topBar: Box get() = FloraTrellis.box("mobile", "settings_updates", "top_bar")!!
            val statusBarFill: Box get() = FloraTrellis.box("mobile", "settings_updates", "status_bar_fill")!!
            val menuButton: Box get() = FloraTrellis.box("mobile", "settings_updates", "menu_button")!!
            val title: Box get() = FloraTrellis.box("mobile", "settings_updates", "title")!!
            val discardButton: Box get() = FloraTrellis.box("mobile", "settings_updates", "discard_button")!!
            val saveButton: Box get() = FloraTrellis.box("mobile", "settings_updates", "save_button")!!
            val sectionsStrip: Box get() = FloraTrellis.box("mobile", "settings_updates", "sections_strip")!!
            val sectionsChips: Box get() = FloraTrellis.box("mobile", "settings_updates", "sections_chips")!!
            val sectionChip: Box get() = FloraTrellis.box("mobile", "settings_updates", "section_chip")!!
            val sectionChipLabel: Box get() = FloraTrellis.box("mobile", "settings_updates", "section_chip_label")!!
            val sectionIndicator: Box get() = FloraTrellis.box("mobile", "settings_updates", "section_indicator")!!
            val sectionsDivider: Box get() = FloraTrellis.box("mobile", "settings_updates", "sections_divider")!!
            val content: Box get() = FloraTrellis.box("mobile", "settings_updates", "content")!!
            val versionSection: Box get() = FloraTrellis.box("mobile", "settings_updates", "version_section")!!
            val versionSectionTitle: Box get() = FloraTrellis.box("mobile", "settings_updates", "version_section_title")!!
            val versionCard: Box get() = FloraTrellis.box("mobile", "settings_updates", "version_card")!!
            val versionCardInfo: Box get() = FloraTrellis.box("mobile", "settings_updates", "version_card_info")!!
            val installedVersion: Box get() = FloraTrellis.box("mobile", "settings_updates", "installed_version")!!
            val buildOfficiality: Box get() = FloraTrellis.box("mobile", "settings_updates", "build_officiality")!!
            val versionBadge: Box get() = FloraTrellis.box("mobile", "settings_updates", "version_badge")!!
            val actionsCard: Box get() = FloraTrellis.box("mobile", "settings_updates", "actions_card")!!
            val channelRow: Box get() = FloraTrellis.box("mobile", "settings_updates", "channel_row")!!
            val channelLabel: Box get() = FloraTrellis.box("mobile", "settings_updates", "channel_label")!!
            val channelValue: Box get() = FloraTrellis.box("mobile", "settings_updates", "channel_value")!!
            val channelChevron: Box get() = FloraTrellis.box("mobile", "settings_updates", "channel_chevron")!!
            val actionsDivider: Box get() = FloraTrellis.box("mobile", "settings_updates", "actions_divider")!!
            val actionsFooter: Box get() = FloraTrellis.box("mobile", "settings_updates", "actions_footer")!!
            val checkUpdateButton: Box get() = FloraTrellis.box("mobile", "settings_updates", "check_update_button")!!
            val downloadPageLink: Box get() = FloraTrellis.box("mobile", "settings_updates", "download_page_link")!!
            val versionHint: Box get() = FloraTrellis.box("mobile", "settings_updates", "version_hint")!!
            val installSection: Box get() = FloraTrellis.box("mobile", "settings_updates", "install_section")!!
            val installSectionTitle: Box get() = FloraTrellis.box("mobile", "settings_updates", "install_section_title")!!
            val installUpdatesCard: Box get() = FloraTrellis.box("mobile", "settings_updates", "install_updates_card")!!
            val installUpdatesInfo: Box get() = FloraTrellis.box("mobile", "settings_updates", "install_updates_info")!!
            val installUpdatesTitle: Box get() = FloraTrellis.box("mobile", "settings_updates", "install_updates_title")!!
            val installUpdatesDescription: Box get() = FloraTrellis.box("mobile", "settings_updates", "install_updates_description")!!
            val installUpdatesSwitch: Box get() = FloraTrellis.box("mobile", "settings_updates", "install_updates_switch")!!
            val backgroundUpdateCard: Box get() = FloraTrellis.box("mobile", "settings_updates", "background_update_card")!!
            val backgroundUpdateInfo: Box get() = FloraTrellis.box("mobile", "settings_updates", "background_update_info")!!
            val backgroundUpdateTitle: Box get() = FloraTrellis.box("mobile", "settings_updates", "background_update_title")!!
            val backgroundUpdateDescription: Box get() = FloraTrellis.box("mobile", "settings_updates", "background_update_description")!!
            val backgroundUpdateSwitch: Box get() = FloraTrellis.box("mobile", "settings_updates", "background_update_switch")!!
            val channelPickerModal: Box get() = FloraTrellis.box("mobile", "settings_updates", "channel_picker_modal")!!
            val channelSheet: Box get() = FloraTrellis.box("mobile", "settings_updates", "channel_sheet")!!
            val channelSheetTitle: Box get() = FloraTrellis.box("mobile", "settings_updates", "channel_sheet_title")!!
            val channelOptionRow: Box get() = FloraTrellis.box("mobile", "settings_updates", "channel_option_row")!!
            val channelOptionLabel: Box get() = FloraTrellis.box("mobile", "settings_updates", "channel_option_label")!!
            val channelOptionCheck: Box get() = FloraTrellis.box("mobile", "settings_updates", "channel_option_check")!!
            val updateProgressModal: Box get() = FloraTrellis.box("mobile", "settings_updates", "update_progress_modal")!!
            val updateProgressCard: Box get() = FloraTrellis.box("mobile", "settings_updates", "update_progress_card")!!
            val updateProgressCloseButton: Box get() = FloraTrellis.box("mobile", "settings_updates", "update_progress_close_button")!!
            val updateProgressIcon: Box get() = FloraTrellis.box("mobile", "settings_updates", "update_progress_icon")!!
            val updateProgressTitle: Box get() = FloraTrellis.box("mobile", "settings_updates", "update_progress_title")!!
            val updateProgressBar: Box get() = FloraTrellis.box("mobile", "settings_updates", "update_progress_bar")!!
            val updateProgressPct: Box get() = FloraTrellis.box("mobile", "settings_updates", "update_progress_pct")!!
            val updateProgressAction: Box get() = FloraTrellis.box("mobile", "settings_updates", "update_progress_action")!!
            val settingsConfirmModal: Box get() = FloraTrellis.box("mobile", "settings_updates", "settings_confirm_modal")!!
            val confirmCard: Box get() = FloraTrellis.box("mobile", "settings_updates", "confirm_card")!!
            val confirmIcon: Box get() = FloraTrellis.box("mobile", "settings_updates", "confirm_icon")!!
            val confirmTitle: Box get() = FloraTrellis.box("mobile", "settings_updates", "confirm_title")!!
            val confirmBody: Box get() = FloraTrellis.box("mobile", "settings_updates", "confirm_body")!!
            val confirmError: Box get() = FloraTrellis.box("mobile", "settings_updates", "confirm_error")!!
            val confirmButton: Box get() = FloraTrellis.box("mobile", "settings_updates", "confirm_button")!!
            val confirmCancelButton: Box get() = FloraTrellis.box("mobile", "settings_updates", "confirm_cancel_button")!!
            val tabBar: Box get() = FloraTrellis.box("mobile", "settings_updates", "tab_bar")!!
            val tabFeed: Box get() = FloraTrellis.box("mobile", "settings_updates", "tab_feed")!!
            val tabMusic: Box get() = FloraTrellis.box("mobile", "settings_updates", "tab_music")!!
            val tabMessages: Box get() = FloraTrellis.box("mobile", "settings_updates", "tab_messages")!!
            val tabNotifications: Box get() = FloraTrellis.box("mobile", "settings_updates", "tab_notifications")!!
            val tabProfile: Box get() = FloraTrellis.box("mobile", "settings_updates", "tab_profile")!!
        }
        object UpgradeRequired {
            val topBar: Box get() = FloraTrellis.box("mobile", "upgrade_required", "top_bar")!!
            val title: Box get() = FloraTrellis.box("mobile", "upgrade_required", "title")!!
            val text: Box get() = FloraTrellis.box("mobile", "upgrade_required", "text")!!
            val link: Box get() = FloraTrellis.box("mobile", "upgrade_required", "link")!!
        }
    }

    private fun boxesChunk0(): List<Box> = listOf(
        Box("web", "communities", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "communities", "empty", null, "content", 48, 15, 48, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 20),
        Box("web", "communities", "list", null, "container", 48, 23, 48, 18, null, null, 0, "y", "card", 14, 2, false, 0, 0, 0, 0, 48, 23, 335, 170),
        Box("web", "communities", "card", "list", "content", 0, null, 0, null, null, 14, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("web", "communities", "own", null, "content", 48, 171, 48, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 171, 335, 177),
        Box("web", "communities_own", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "communities_own", "empty", null, "content", 48, 15, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 19),
        Box("web", "community", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "community", "members", null, "content", 48, 15, 48, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 20),
        Box("web", "community", "privacy", null, "content", 48, 23, 48, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 23, 335, 28),
        Box("web", "community", "back", null, "content", 48, 177, 48, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 177, 335, 183),
        Box("web", "community_settings", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "community_settings", "tabs", null, "content", 48, 15, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 23),
        Box("web", "community_settings", "general_heading", null, "content", 48, 27, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 27, 335, 34),
        Box("web", "community_settings", "general_fields", null, "container", 48, 38, 48, null, null, 21, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 38, 335, 58),
        Box("web", "community_settings", "privacy_heading", null, "content", 48, 62, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 62, 335, 69),
        Box("web", "community_settings", "privacy_card", null, "container", 48, 73, 48, null, null, 24, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 73, 335, 96),
        Box("web", "community_settings", "danger_heading", null, "content", 48, 100, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 100, 335, 107),
        Box("web", "community_settings", "danger_hint", null, "content", 48, 111, 48, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 111, 335, 120),
        Box("web", "community_settings", "danger_action", null, "content", 48, 124, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 124, 335, 132),
        Box("web", "community_settings", "back", null, "content", 48, 153, 48, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 153, 335, 159),
        Box("web", "compose", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "compose", "intro", null, "content", 48, 15, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 19),
        Box("web", "compose", "form", null, "container", 48, 23, 48, null, null, 70, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 23, 335, 92),
        Box("web", "compose", "cancel", null, "content", 48, 96, 48, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 96, 335, 102),
        Box("web", "download", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "download", "intro", null, "content", 48, 15, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 19),
        Box("web", "download", "cta", null, "content", 48, 23, null, null, 52, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 23, 99, 32),
        Box("web", "download", "meta", null, "content", 48, 39, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 39, 335, 43),
        Box("web", "download", "versions_heading", null, "content", 48, 56, 48, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 56, 335, 61),
        Box("web", "download", "versions_list", null, "container", 48, 68, 48, null, null, 121, 0, "y", "version", 6, 0, false, 0, 0, 0, 0, 48, 68, 335, 188),
        Box("web", "download", "version", "versions_list", "content", 0, null, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("web", "feed", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "feed", "intro", null, "content", 48, 15, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 19),
        Box("web", "feed", "compose", null, "content", 48, 23, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 23, 335, 27),
        Box("web", "feed", "list", null, "container", 48, 31, 48, null, null, 148, 0, "y", "post", 28, 2, false, 0, 0, 0, 0, 48, 31, 335, 178),
        Box("web", "feed", "post", "list", "content", 0, null, 0, null, null, 28, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("web", "feed", "pagination", null, "content", 48, 181, 48, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 181, 335, 186),
        Box("web", "feed_compose", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "feed_compose", "intro", null, "content", 48, 15, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 19),
        Box("web", "feed_compose", "form", null, "container", 48, 23, 48, null, null, 70, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 23, 335, 92),
        Box("web", "feed_compose", "cancel", null, "content", 48, 96, 48, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 96, 335, 102),
        Box("web", "login", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "login", "intro", null, "content", 48, 15, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 19),
        Box("web", "login", "form", null, "container", 48, 23, 48, null, null, 75, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 23, 335, 97),
        Box("web", "messages", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "messages", "search", null, "container", 48, 15, 48, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 20),
        Box("web", "messages", "sort", null, "content", 48, 23, null, null, 75, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 23, 122, 31),
        Box("web", "messages", "filter", null, "content", 129, 23, null, null, 90, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 129, 23, 218, 31),
        Box("web", "messages", "folders", null, "content", 48, 35, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 35, 335, 43),
        Box("web", "messages", "empty", null, "content", 48, 47, 48, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 47, 335, 58),
        Box("web", "music", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "music", "search", null, "content", 48, 15, 48, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 20),
        Box("web", "music", "tabs", null, "content", 48, 23, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 23, 335, 30),
        Box("web", "music", "genres_heading", null, "content", 48, 34, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 34, 335, 41),
        Box("web", "music", "genres", null, "container", 48, 44, 48, null, null, 24, 0, "x", "genre", 24, 2, false, 0, 0, 0, 0, 48, 44, 335, 67),
        Box("web", "music", "genre", "genres", "content", null, 0, null, 0, 24, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("web", "music_artist", "kicker", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "music_artist", "title", null, "content", 48, 12, 48, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 12, 335, 23),
        Box("web", "music_artist", "meta", null, "content", 48, 27, 48, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 27, 335, 32),
        Box("web", "music_artist", "actions", null, "content", 48, 36, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 36, 335, 44),
        Box("web", "music_artist", "divider", null, "content", 48, 48, 48, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 48, 335, 50),
        Box("web", "music_artist", "tracks", null, "container", 48, 54, 48, null, null, 60, 0, "y", "track", 18, 3, false, 0, 0, 0, 0, 48, 54, 335, 113),
        Box("web", "music_artist", "track", "tracks", "content", 0, null, 0, null, null, 18, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
    )

    private fun boxesChunk1(): List<Box> = listOf(
        Box("web", "music_genre", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "music_genre", "chips", null, "container", 48, 15, 48, null, null, 8, 0, "x", "chip", 12, 2, false, 0, 0, 0, 0, 48, 15, 335, 22),
        Box("web", "music_genre", "chip", "chips", "content", null, 0, null, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("web", "music_genre", "popular", null, "content", 48, 27, 48, null, null, 58, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 27, 335, 84),
        Box("web", "music_genre", "fresh", null, "content", 48, 89, 48, null, null, 58, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 89, 335, 146),
        Box("web", "music_playlist", "cover", null, "content", 48, 13, null, null, 24, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 13, 71, 24),
        Box("web", "music_playlist", "kicker", null, "content", 78, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 78, 3, 335, 11),
        Box("web", "music_playlist", "title", null, "content", 78, 12, 48, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 78, 12, 335, 23),
        Box("web", "music_playlist", "meta", null, "content", 78, 27, 48, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 78, 27, 335, 32),
        Box("web", "music_playlist", "actions", null, "content", 78, 36, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 78, 36, 335, 44),
        Box("web", "music_playlist", "divider", null, "content", 48, 48, 48, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 48, 335, 50),
        Box("web", "music_playlist", "tracks", null, "container", 48, 54, 48, null, null, 60, 0, "y", "track", 18, 3, false, 0, 0, 0, 0, 48, 54, 335, 113),
        Box("web", "music_playlist", "track", "tracks", "content", 0, null, 0, null, null, 18, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("web", "music_subgenre", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "music_subgenre", "chips", null, "container", 48, 15, 48, null, null, 8, 0, "x", "chip", 12, 2, false, 0, 0, 0, 0, 48, 15, 335, 22),
        Box("web", "music_subgenre", "chip", "chips", "content", null, 0, null, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("web", "music_subgenre", "popular", null, "content", 48, 27, 48, null, null, 58, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 27, 335, 84),
        Box("web", "music_subgenre", "fresh", null, "content", 48, 89, 48, null, null, 58, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 89, 335, 146),
        Box("web", "notifications", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "notifications", "intro", null, "content", 48, 15, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 19),
        Box("web", "notifications", "unread", null, "content", 48, 20, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 20, 335, 24),
        Box("web", "notifications", "list", null, "container", 48, 25, 48, null, null, 162, 0, "y", "notification", 7, 3, false, 0, 0, 0, 0, 48, 25, 335, 186),
        Box("web", "notifications", "notification", "list", "content", 0, null, 0, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("web", "people", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "people", "intro", null, "content", 48, 15, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 19),
        Box("web", "people", "search", null, "container", 48, 23, 48, null, null, 29, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 23, 335, 51),
        Box("web", "people", "summary", null, "container", 48, 55, 48, null, null, 18, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 55, 335, 72),
        Box("web", "people", "list", null, "container", 48, 76, 48, 0, null, null, 0, "y", "person", 35, 3, false, 0, 0, 0, 0, 48, 76, 335, 188),
        Box("web", "people", "person", "list", "content", 0, null, 0, null, null, 35, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("web", "profile", "avatar", null, "content", 48, 13, null, null, 24, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 13, 71, 24),
        Box("web", "profile", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "profile", "handle", null, "content", 48, 28, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 28, 335, 32),
        Box("web", "profile", "bio", null, "content", 48, 36, 48, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 36, 335, 42),
        Box("web", "profile", "posts_heading", null, "content", 48, 46, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 46, 335, 53),
        Box("web", "profile", "list", null, "container", 48, 57, 48, null, null, 60, 0, "y", "profile_post", 18, 3, false, 0, 0, 0, 0, 48, 57, 335, 116),
        Box("web", "profile", "profile_post", "list", "content", 0, null, 0, null, null, 18, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("web", "profile", "links", null, "content", 48, 150, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 150, 335, 154),
        Box("web", "profile", "back", null, "content", 48, 159, 48, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 159, 335, 165),
        Box("web", "profile_username", "avatar", null, "content", 48, 3, null, null, 24, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 71, 14),
        Box("web", "profile_username", "title", null, "content", 48, 18, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 18, 335, 26),
        Box("web", "profile_username", "handle", null, "content", 48, 30, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 30, 335, 34),
        Box("web", "profile_username", "bio", null, "content", 48, 38, 48, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 38, 335, 44),
        Box("web", "profile_username", "posts_heading", null, "content", 48, 48, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 48, 335, 55),
        Box("web", "profile_username", "list", null, "container", 48, 59, 48, null, null, 88, 0, "y", "profile_post", 16, 2, false, 0, 0, 0, 0, 48, 59, 335, 146),
        Box("web", "profile_username", "profile_post", "list", "content", 0, null, 0, null, null, 16, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("web", "profile_username", "back", null, "content", 48, 159, 48, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 159, 335, 164),
        Box("web", "rules", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "rules", "intro", null, "content", 48, 15, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 19),
        Box("web", "rules", "list", null, "container", 48, 23, 48, null, null, 156, 0, "y", "rule", 6, 1, false, 0, 0, 0, 0, 48, 23, 335, 178),
        Box("web", "rules", "rule", "list", "content", 0, null, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("web", "settings", "title", null, "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "settings", "intro", null, "content", 48, 15, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 19),
        Box("web", "settings", "alerts", null, "container", 48, 23, 48, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 23, 335, 34),
        Box("web", "settings", "security_heading", null, "content", 48, 38, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 38, 335, 45),
        Box("web", "settings", "security_intro", null, "content", 48, 49, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 49, 335, 53),
        Box("web", "settings", "setup", null, "container", 48, 57, 48, null, null, 36, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 57, 335, 92),
        Box("web", "settings", "disable", null, "container", 48, 96, 48, null, null, 54, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 96, 335, 149),
        Box("web", "settings", "back", null, "content", 48, 153, 48, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 153, 335, 159),
        Box("gov", "circles", "content", null, "container", 0, 0, 0, null, null, 189, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 383, 188),
        Box("gov", "circles", "title", "content", "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("gov", "circles", "block1", "content", "content", 48, 17, 48, null, null, 20, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 17, 335, 36),
        Box("gov", "constitution", "content", null, "container", 0, 0, 0, null, null, 189, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 383, 188),
        Box("gov", "constitution", "title", "content", "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("gov", "constitution", "block1", "content", "content", 48, 17, 48, null, null, 15, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 17, 335, 31),
    )

    private fun boxesChunk2(): List<Box> = listOf(
        Box("gov", "constitution", "block2", "content", "content", 48, 34, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 34, 335, 41),
        Box("gov", "constitution", "block3", "content", "container", 48, 44, 48, null, null, 35, 0, "y", "block3_item", 5, 0, false, 0, 0, 0, 0, 48, 44, 335, 78),
        Box("gov", "constitution", "block3_item", "block3", "content", 0, null, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("gov", "constitution", "block4", "content", "content", 48, 81, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 81, 335, 88),
        Box("gov", "constitution", "block5", "content", "content", 48, 91, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 91, 335, 95),
        Box("gov", "constitution", "block6", "content", "container", 48, 98, 48, null, null, 40, 0, "y", "block6_item", 5, 0, false, 0, 0, 0, 0, 48, 98, 335, 137),
        Box("gov", "constitution", "block6_item", "block6", "content", 0, null, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("gov", "constitution", "block7", "content", "content", 48, 140, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 140, 335, 147),
        Box("gov", "constitution", "block8", "content", "content", 48, 150, 48, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 150, 335, 159),
        Box("gov", "constitution", "block9", "content", "content", 48, 162, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 162, 335, 169),
        Box("gov", "constitution", "block10", "content", "content", 48, 172, 48, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 172, 335, 181),
        Box("gov", "journal", "content", null, "container", 0, 0, 0, null, null, 189, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 383, 188),
        Box("gov", "journal", "title", "content", "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("gov", "journal", "block1", "content", "content", 48, 17, 48, null, null, 20, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 17, 335, 36),
        Box("gov", "login", "content", null, "container", 0, 0, 0, null, null, 189, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 383, 188),
        Box("gov", "login", "title", "content", "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("gov", "login", "intro", "content", "content", 48, 15, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 19),
        Box("gov", "login", "form", "content", "container", 48, 23, 48, null, null, 88, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 23, 335, 110),
        Box("gov", "moderation", "content", null, "container", 0, 0, 0, null, null, 189, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 383, 188),
        Box("gov", "moderation", "title", "content", "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("gov", "moderation", "block1", "content", "content", 48, 17, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 17, 335, 21),
        Box("gov", "moderation", "block2", "content", "content", 48, 24, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 24, 335, 31),
        Box("gov", "moderation", "block3", "content", "container", 48, 34, 48, null, null, 15, 0, "y", "block3_item", 5, 0, false, 0, 0, 0, 0, 48, 34, 335, 48),
        Box("gov", "moderation", "block3_item", "block3", "content", 0, null, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("gov", "moderation", "block4", "content", "content", 48, 51, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 51, 335, 58),
        Box("gov", "moderation", "block5", "content", "container", 48, 61, 48, null, null, 25, 0, "y", "block5_item", 5, 0, false, 0, 0, 0, 0, 48, 61, 335, 85),
        Box("gov", "moderation", "block5_item", "block5", "content", 0, null, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("gov", "moderation", "block6", "content", "content", 48, 88, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 88, 335, 95),
        Box("gov", "moderation", "block7", "content", "container", 48, 98, 48, null, null, 25, 0, "y", "block7_item", 5, 0, false, 0, 0, 0, 0, 48, 98, 335, 122),
        Box("gov", "moderation", "block7_item", "block7", "content", 0, null, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("gov", "moderation", "block8", "content", "content", 48, 125, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 125, 335, 132),
        Box("gov", "moderation", "block9", "content", "container", 48, 135, 48, null, null, 10, 0, "y", "block9_item", 5, 0, false, 0, 0, 0, 0, 48, 135, 335, 144),
        Box("gov", "moderation", "block9_item", "block9", "content", 0, null, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("gov", "moderation", "block10", "content", "content", 48, 147, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 147, 335, 154),
        Box("gov", "moderation", "block11", "content", "content", 48, 157, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 157, 335, 161),
        Box("gov", "moderation", "block12", "content", "content", 48, 164, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 164, 335, 171),
        Box("gov", "moderation", "block13", "content", "container", 48, 174, 48, null, null, 15, 0, "y", "block13_item", 5, 0, false, 0, 0, 0, 0, 48, 174, 335, 188),
        Box("gov", "moderation", "block13_item", "block13", "content", 0, null, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("gov", "overview", "content", null, "container", 0, 0, 0, null, null, 189, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 383, 188),
        Box("gov", "overview", "title", "content", "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("gov", "overview", "block1", "content", "content", 48, 17, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 17, 335, 21),
        Box("gov", "overview", "block2", "content", "content", 48, 27, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 27, 335, 31),
        Box("gov", "overview", "block3", "content", "content", 48, 37, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 37, 335, 41),
        Box("gov", "proposals", "content", null, "container", 0, 0, 0, null, null, 189, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 383, 188),
        Box("gov", "proposals", "title", "content", "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("gov", "proposals", "block1", "content", "content", 48, 17, 48, null, null, 15, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 17, 335, 31),
        Box("gov", "sortition", "content", null, "container", 0, 0, 0, null, null, 189, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 383, 188),
        Box("gov", "sortition", "title", "content", "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("gov", "sortition", "block1", "content", "content", 48, 17, 48, null, null, 15, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 17, 335, 31),
        Box("gov", "treasury", "content", null, "container", 0, 0, 0, null, null, 189, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 383, 188),
        Box("gov", "treasury", "title", "content", "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("gov", "treasury", "block1", "content", "content", 48, 17, 48, null, null, 20, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 17, 335, 36),
        Box("mobile", "communities", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "communities", "top_bar_menu", "top_bar", "content", 3, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "communities", "top_bar_title", "top_bar", "content", 15, 8, 22, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 8, 49, 16),
        Box("mobile", "communities", "top_bar_search_button", "top_bar", "content", 50, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 50, 8, 58, 16),
        Box("mobile", "communities", "top_bar_create_button", "top_bar", "content", 60, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 8, 68, 16),
        Box("mobile", "communities", "search_bar", "top_bar", "overlay", 3, 8, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 68, 16),
        Box("mobile", "communities", "search_icon", "search_bar", "content", 1, 2, null, null, 4, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 10, 7, 14),
        Box("mobile", "communities", "search_input", "search_bar", "content", 6, 1, 9, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 9, 9, 59, 15),
        Box("mobile", "communities", "search_clear_button", "search_bar", "content", 58, 2, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 61, 10, 66, 15),
        Box("mobile", "communities", "status_bar_fill", null, "decor", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 4),
        Box("mobile", "communities", "communities_tabs", null, "container", 3, 18, 3, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 18, 68, 24),
        Box("mobile", "communities", "tab_recommendations", "communities_tabs", "content", 0, 0, null, null, 28, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 18, 30, 24),
    )

    private fun boxesChunk3(): List<Box> = listOf(
        Box("mobile", "communities", "tab_subscriptions", "communities_tabs", "content", 30, 0, null, null, 22, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 33, 18, 54, 24),
        Box("mobile", "communities", "tab_indicator", "communities_tabs", "decor", 0, 6, null, null, 28, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 24, 30, 24),
        Box("mobile", "communities", "communities_list", null, "container", 0, 25, 0, 13, null, null, 0, "y", "community_row", 21, 0, true, 0, 0, 0, 0, 0, 25, 71, 142),
        Box("mobile", "communities", "community_row", "communities_list", "container", 0, null, 0, null, null, 21, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "communities", "community_avatar", "community_row", "content", 3, 6, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "communities", "community_body", "community_row", "container", 15, 6, 12, 6, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "communities", "community_name", "community_body", "content", 0, 0, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "communities", "community_members", "community_body", "content", 0, 5, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "communities", "community_action_button", "community_row", "content", 62, 7, null, null, 7, 7, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "communities", "empty", null, "overlay", 4, 64, 4, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 64, 67, 73),
        Box("mobile", "communities", "create_community_sheet", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "communities", "create_header", "create_community_sheet", "container", 3, 8, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 68, 16),
        Box("mobile", "communities", "create_close", "create_header", "content", 0, 0, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "communities", "create_title", "create_header", "content", 20, 0, 24, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 23, 8, 44, 16),
        Box("mobile", "communities", "create_submit", "create_header", "content", 48, 0, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 51, 8, 68, 16),
        Box("mobile", "communities", "create_form", "create_community_sheet", "container", 3, 22, 3, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 22, 68, 155),
        Box("mobile", "communities", "name_field", "create_form", "content", 0, 0, 0, null, null, 14, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 22, 68, 35),
        Box("mobile", "communities", "slug_field", "create_form", "content", 0, 20, 0, null, null, 14, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 42, 68, 55),
        Box("mobile", "communities", "public_switch_row", "create_form", "content", 0, 40, 0, null, null, 16, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 62, 68, 77),
        Box("mobile", "communities", "create_error", "create_form", "content", 0, 62, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 84, 68, 91),
        Box("mobile", "communities", "tab_bar", null, "container", 0, 143, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 143, 71, 155),
        Box("mobile", "communities", "tab_feed", "tab_bar", "content", 1, 2, null, null, 13, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 145, 13, 152),
        Box("mobile", "communities", "tab_music", "tab_bar", "content", 15, 2, null, null, 13, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 145, 27, 152),
        Box("mobile", "communities", "tab_messages", "tab_bar", "content", 29, 2, null, null, 13, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 145, 41, 152),
        Box("mobile", "communities", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 13, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 145, 55, 152),
        Box("mobile", "communities", "tab_profile", "tab_bar", "content", 57, 2, null, null, 13, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 145, 69, 152),
        Box("mobile", "community", "top_bar", null, "content", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "community", "header", null, "container", 0, 18, 0, null, null, 66, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 18, 71, 83),
        Box("mobile", "community", "header_cover", "header", "decor", 3, 3, 3, null, null, 21, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 21, 68, 41),
        Box("mobile", "community", "header_avatar", "header", "content", 6, 15, null, null, 20, 20, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 33, 25, 52),
        Box("mobile", "community", "header_name", "header", "content", 5, 37, 22, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 55, 49, 60),
        Box("mobile", "community", "header_members", "header", "content", 5, 45, 22, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 63, 49, 66),
        Box("mobile", "community", "header_actions", "header", "container", 5, 52, 5, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 70, 66, 77),
        Box("mobile", "community", "compose_button", "header_actions", "content", 0, 0, null, null, 26, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 70, 30, 77),
        Box("mobile", "community", "settings_button", "header_actions", "content", 29, 0, null, null, 22, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 34, 70, 55, 77),
        Box("mobile", "community", "community_posts", null, "container", 0, 84, 0, 13, null, null, 0, "y", "post_card", 56, 0, true, 0, 0, 0, 0, 0, 84, 71, 142),
        Box("mobile", "community", "post_card", "community_posts", "container", 0, null, 0, null, null, 56, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "community", "post_avatar", "post_card", "content", 3, 6, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "community", "post_body", "post_card", "container", 15, 6, 5, 6, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "community", "post_header", "post_body", "container", 0, 0, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "community", "post_author", "post_header", "content", 0, 1, null, null, 20, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "community", "post_handle", "post_header", "content", 22, 1, null, null, 18, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "community", "post_more_button", "post_header", "content", 43, 0, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "community", "post_text", "post_body", "content", 0, 10, 4, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "community", "post_media", "post_body", "content", 0, 20, 4, null, null, 15, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "community", "post_actions", "post_body", "container", 0, 36, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "community", "post_like", "post_actions", "content", 0, 0, null, null, 11, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "community", "post_comment", "post_actions", "content", 12, 0, null, null, 11, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "community", "post_repost", "post_actions", "content", 24, 0, null, null, 11, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "community", "post_time", "post_actions", "content", 40, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "community", "empty", null, "overlay", 4, 100, 4, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 100, 67, 109),
        Box("mobile", "community", "edit_post_sheet", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "community", "edit_post_header", "edit_post_sheet", "content", 3, 8, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 68, 16),
        Box("mobile", "community", "edit_post_body", "edit_post_sheet", "content", 4, 18, 4, 14, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 18, 67, 141),
        Box("mobile", "community", "edit_post_toolbar", "edit_post_sheet", "content", 0, 144, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 144, 71, 155),
        Box("mobile", "community", "lightbox_overlay", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "community", "lightbox_image", "lightbox_overlay", "content", 4, 4, 4, 4, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 4, 67, 151),
        Box("mobile", "community", "tab_bar", null, "container", 0, 143, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 143, 71, 155),
        Box("mobile", "community", "tab_feed", "tab_bar", "content", 1, 2, null, null, 13, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 145, 13, 152),
        Box("mobile", "community", "tab_music", "tab_bar", "content", 15, 2, null, null, 13, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 145, 27, 152),
        Box("mobile", "community", "tab_messages", "tab_bar", "content", 29, 2, null, null, 13, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 145, 41, 152),
        Box("mobile", "community", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 13, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 145, 55, 152),
        Box("mobile", "community", "tab_profile", "tab_bar", "content", 57, 2, null, null, 13, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 145, 69, 152),
        Box("mobile", "community_settings", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
    )

    private fun boxesChunk4(): List<Box> = listOf(
        Box("mobile", "community_settings", "top_bar_back", "top_bar", "content", 1, 8, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 8, 8, 15),
        Box("mobile", "community_settings", "top_bar_title", "top_bar", "content", 12, 8, 12, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 8, 59, 16),
        Box("mobile", "community_settings", "settings_content", null, "container", 0, 17, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 17, 71, 155),
        Box("mobile", "community_settings", "section_main", "settings_content", "container", 3, 2, 3, null, null, 54, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 19, 68, 72),
        Box("mobile", "community_settings", "section_main_title", "section_main", "content", 2, 2, 2, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 21, 66, 24),
        Box("mobile", "community_settings", "avatar_row", "section_main", "container", 2, 8, 2, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 27, 66, 38),
        Box("mobile", "community_settings", "community_avatar", "avatar_row", "content", 0, 0, null, null, 12, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 27, 16, 38),
        Box("mobile", "community_settings", "avatar_hint", "avatar_row", "content", 15, 4, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 20, 31, 66, 34),
        Box("mobile", "community_settings", "name_field", "section_main", "container", 2, 22, 2, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 41, 66, 52),
        Box("mobile", "community_settings", "name_label", "name_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 41, 66, 43),
        Box("mobile", "community_settings", "name_input", "name_field", "content", 0, 4, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 45, 66, 52),
        Box("mobile", "community_settings", "slug_field", "section_main", "container", 2, 36, 2, null, null, 16, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 55, 66, 70),
        Box("mobile", "community_settings", "slug_label", "slug_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 55, 66, 57),
        Box("mobile", "community_settings", "slug_input", "slug_field", "content", 0, 4, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 59, 66, 66),
        Box("mobile", "community_settings", "slug_hint", "slug_field", "content", 0, 13, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 68, 66, 70),
        Box("mobile", "community_settings", "section_privacy", "settings_content", "container", 3, 58, 3, null, null, 24, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 75, 68, 98),
        Box("mobile", "community_settings", "section_privacy_title", "section_privacy", "content", 2, 2, 2, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 77, 66, 80),
        Box("mobile", "community_settings", "privacy_row", "section_privacy", "container", 2, 8, 2, null, null, 14, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 83, 66, 96),
        Box("mobile", "community_settings", "privacy_title", "privacy_row", "content", 0, 0, 12, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 83, 54, 86),
        Box("mobile", "community_settings", "privacy_desc", "privacy_row", "content", 0, 5, 12, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 88, 54, 96),
        Box("mobile", "community_settings", "privacy_switch", "privacy_row", "content", 50, 3, null, null, 9, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 55, 86, 63, 91),
        Box("mobile", "community_settings", "save_button", "settings_content", "content", 3, 84, 3, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 101, 68, 108),
        Box("mobile", "community_settings", "section_danger", "settings_content", "container", 3, 94, 3, null, null, 40, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 111, 68, 150),
        Box("mobile", "community_settings", "section_danger_title", "section_danger", "content", 2, 2, 2, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 113, 66, 116),
        Box("mobile", "community_settings", "danger_hint", "section_danger", "content", 2, 8, 2, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 119, 66, 124),
        Box("mobile", "community_settings", "confirm_field", "section_danger", "container", 2, 16, 2, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 127, 66, 138),
        Box("mobile", "community_settings", "confirm_label", "confirm_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 127, 66, 129),
        Box("mobile", "community_settings", "confirm_input", "confirm_field", "content", 0, 4, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 131, 66, 138),
        Box("mobile", "community_settings", "delete_button", "section_danger", "content", 2, 30, 2, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 141, 66, 148),
        Box("mobile", "community_settings", "no_access_overlay", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "community_settings", "message", "no_access_overlay", "content", 4, 64, 4, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 64, 67, 75),
        Box("mobile", "community_settings", "back", "no_access_overlay", "content", 4, 80, 4, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 80, 67, 91),
        Box("mobile", "community_settings", "loading_overlay", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "community_settings", "loading_indicator", "loading_overlay", "content", 33, 75, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 33, 75, 38, 80),
        Box("mobile", "complete_profile", "top_bar", null, "content", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "complete_profile", "auth_content", null, "container", 0, 17, 0, 6, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 17, 71, 149),
        Box("mobile", "complete_profile", "logo", "auth_content", "content", 4, 33, 4, null, null, 13, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 50, 67, 62),
        Box("mobile", "complete_profile", "auth_form", "auth_content", "container", 4, 55, 4, null, null, 34, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 72, 67, 105),
        Box("mobile", "complete_profile", "name_field", "auth_form", "content", 0, 0, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 72, 67, 80),
        Box("mobile", "complete_profile", "username_field", "auth_form", "content", 0, 12, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 84, 67, 92),
        Box("mobile", "complete_profile", "submit", "auth_form", "content", 0, 24, 0, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 96, 67, 105),
        Box("mobile", "complete_profile", "back_link", "auth_content", "content", 20, 95, null, null, 32, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 20, 112, 51, 115),
        Box("mobile", "complete_profile", "busy_overlay", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "complete_profile", "busy_indicator", "busy_overlay", "content", 33, 75, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 33, 75, 38, 80),
        Box("mobile", "complete_profile", "error", null, "overlay", 4, 144, 4, 3, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 144, 67, 152),
        Box("mobile", "complete_profile", "error_text", "error", "content", 2, 2, 2, 2, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 146, 65, 150),
        Box("mobile", "contribute", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "contribute", "menu_button", "top_bar", "content", 3, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "contribute", "title", "top_bar", "content", 15, 8, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 8, 68, 16),
        Box("mobile", "contribute", "tabs", null, "container", 0, 18, 0, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 18, 71, 24),
        Box("mobile", "contribute", "tab_development", "tabs", "content", 3, 0, null, null, 26, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 18, 28, 24),
        Box("mobile", "contribute", "tab_donations", "tabs", "content", 30, 0, null, null, 28, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 30, 18, 57, 24),
        Box("mobile", "contribute", "tab_indicator", "tabs", "decor", 4, 6, null, null, 24, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 24, 27, 24),
        Box("mobile", "contribute", "content", null, "container", 0, 26, 0, 17, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 26, 71, 138),
        Box("mobile", "contribute", "copy_block", "content", "container", 3, 6, 3, null, null, 21, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 32, 68, 52),
        Box("mobile", "contribute", "lead_text", "copy_block", "content", 0, 0, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 32, 68, 40),
        Box("mobile", "contribute", "note_text", "copy_block", "content", 0, 12, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 44, 68, 52),
        Box("mobile", "contribute", "action_button", "content", "content", 3, 33, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 59, 68, 67),
        Box("mobile", "contribute", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "contribute", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "contribute", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "contribute", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "contribute", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "contribute", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
    )

    private fun boxesChunk5(): List<Box> = listOf(
        Box("mobile", "feed", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "feed", "top_bar_menu", "top_bar", "content", 3, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "feed", "top_bar_title", "top_bar", "content", 15, 8, 22, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 8, 49, 16),
        Box("mobile", "feed", "top_bar_search_button", "top_bar", "content", 50, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 50, 8, 58, 16),
        Box("mobile", "feed", "top_bar_create_button", "top_bar", "content", 60, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 8, 68, 16),
        Box("mobile", "feed", "search_bar", "top_bar", "overlay", 3, 8, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 68, 16),
        Box("mobile", "feed", "search_icon", "search_bar", "content", 1, 2, null, null, 4, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 10, 7, 14),
        Box("mobile", "feed", "search_input", "search_bar", "content", 6, 1, 9, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 9, 9, 59, 15),
        Box("mobile", "feed", "search_clear_button", "search_bar", "content", 58, 2, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 61, 10, 66, 15),
        Box("mobile", "feed", "status_bar_fill", null, "decor", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 4),
        Box("mobile", "feed", "feed_tabs", null, "container", 3, 18, 3, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 18, 68, 24),
        Box("mobile", "feed", "tab_recommendations", "feed_tabs", "content", 0, 0, null, null, 28, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 18, 30, 24),
        Box("mobile", "feed", "tab_subscriptions", "feed_tabs", "content", 30, 0, null, null, 22, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 33, 18, 54, 24),
        Box("mobile", "feed", "tab_indicator", "feed_tabs", "decor", 0, 6, null, null, 28, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 24, 30, 24),
        Box("mobile", "feed", "feed_list", null, "container", 0, 25, 0, 13, null, null, 0, "y", "post_card", 56, 0, true, 0, 0, 0, 0, 0, 25, 71, 142),
        Box("mobile", "feed", "post_card", "feed_list", "container", 0, null, 0, null, null, 56, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed", "post_avatar", "post_card", "content", 3, 6, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed", "post_body", "post_card", "container", 15, 6, 5, 6, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed", "post_header", "post_body", "container", 0, 0, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed", "post_author", "post_header", "content", 0, 1, null, null, 20, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed", "post_handle", "post_header", "content", 22, 1, null, null, 18, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed", "post_more_button", "post_header", "content", 43, 0, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed", "post_text", "post_body", "content", 0, 10, 4, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed", "post_media", "post_body", "content", 0, 20, 4, null, null, 15, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed", "post_actions", "post_body", "container", 0, 36, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed", "post_like", "post_actions", "content", 0, 0, null, null, 11, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed", "post_comment", "post_actions", "content", 12, 0, null, null, 11, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed", "post_repost", "post_actions", "content", 24, 0, null, null, 11, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed", "post_time", "post_actions", "content", 40, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed", "new_posts_banner", null, "overlay", 3, 26, 3, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 26, 68, 32),
        Box("mobile", "feed", "empty", null, "overlay", 4, 64, 4, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 64, 67, 73),
        Box("mobile", "feed", "compose_push_dim", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "feed", "edit_post_sheet", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "feed", "edit_post_header", "edit_post_sheet", "content", 3, 8, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 68, 16),
        Box("mobile", "feed", "edit_post_body", "edit_post_sheet", "content", 4, 18, 4, 14, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 18, 67, 141),
        Box("mobile", "feed", "edit_post_toolbar", "edit_post_sheet", "content", 0, 144, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 144, 71, 155),
        Box("mobile", "feed", "lightbox_overlay", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "feed", "lightbox_image", "lightbox_overlay", "content", 4, 4, 4, 4, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 4, 67, 151),
        Box("mobile", "feed", "tab_bar", null, "container", 0, 143, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 143, 71, 155),
        Box("mobile", "feed", "tab_feed", "tab_bar", "content", 1, 2, null, null, 13, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 145, 13, 152),
        Box("mobile", "feed", "tab_music", "tab_bar", "content", 15, 2, null, null, 13, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 145, 27, 152),
        Box("mobile", "feed", "tab_messages", "tab_bar", "content", 29, 2, null, null, 13, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 145, 41, 152),
        Box("mobile", "feed", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 13, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 145, 55, 152),
        Box("mobile", "feed", "tab_profile", "tab_bar", "content", 57, 2, null, null, 13, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 145, 69, 152),
        Box("mobile", "feed_compose", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "feed_compose", "top_bar_back", "top_bar", "content", 3, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "feed_compose", "top_bar_title", "top_bar", "content", 15, 8, 22, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 8, 49, 16),
        Box("mobile", "feed_compose", "top_bar_more", "top_bar", "content", 60, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 8, 68, 16),
        Box("mobile", "feed_compose", "mode_tab", null, "container", 3, 18, 3, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 18, 68, 24),
        Box("mobile", "feed_compose", "mode_tab_profile", "mode_tab", "content", 0, 0, null, null, 18, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 18, 20, 24),
        Box("mobile", "feed_compose", "mode_tab_community", "mode_tab", "content", 20, 0, null, null, 24, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 23, 18, 46, 24),
        Box("mobile", "feed_compose", "mode_tab_indicator", "mode_tab", "decor", 0, 6, null, null, 18, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 24, 20, 24),
        Box("mobile", "feed_compose", "compose_card", null, "container", 0, 26, 0, 13, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 26, 71, 142),
        Box("mobile", "feed_compose", "author", "compose_card", "container", 3, 6, 5, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 32, 66, 40),
        Box("mobile", "feed_compose", "author_avatar", "author", "content", 0, 0, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 32, 11, 40),
        Box("mobile", "feed_compose", "author_name", "author", "content", 12, 1, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 33, 66, 36),
        Box("mobile", "feed_compose", "body", "compose_card", "content", 3, 17, 5, null, null, 58, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 43, 66, 100),
        Box("mobile", "feed_compose", "media_preview", "compose_card", "content", 3, 76, 5, null, null, 16, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 102, 66, 117),
        Box("mobile", "feed_compose", "counter", "compose_card", "content", 3, 93, 5, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 119, 66, 122),
        Box("mobile", "feed_compose", "error", "compose_card", "content", 3, 98, 5, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 124, 66, 133),
        Box("mobile", "feed_compose", "toolbar", null, "container", 0, 143, 0, 2, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 143, 71, 153),
        Box("mobile", "feed_compose", "toolbar_attach", "toolbar", "content", 1, 1, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 144, 9, 152),
        Box("mobile", "feed_compose", "toolbar_emoji", "toolbar", "content", 11, 1, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 11, 144, 19, 152),
        Box("mobile", "feed_compose", "toolbar_save", "toolbar", "content", 24, 1, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 24, 144, 32, 152),
    )

    private fun boxesChunk6(): List<Box> = listOf(
        Box("mobile", "feed_compose", "toolbar_clear", "toolbar", "content", 34, 1, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 34, 144, 42, 152),
        Box("mobile", "feed_compose", "toolbar_publish", "toolbar", "content", 44, 1, 1, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 44, 144, 70, 152),
        Box("mobile", "feed_compose", "header_menu", null, "overlay", 32, 17, 3, null, null, 26, 0, null, null, null, null, null, 0, 0, 0, 0, 32, 17, 68, 42),
        Box("mobile", "feed_compose", "menu_drafts", "header_menu", "content", 1, 0, 1, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 33, 17, 67, 24),
        Box("mobile", "feed_compose", "menu_save", "header_menu", "content", 1, 9, 1, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 33, 26, 67, 33),
        Box("mobile", "feed_compose", "menu_clear", "header_menu", "content", 1, 18, 1, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 33, 35, 67, 42),
        Box("mobile", "feed_compose", "emoji_backdrop", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "feed_compose", "emoji_sheet", null, "overlay", 0, 87, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 87, 71, 155),
        Box("mobile", "feed_compose", "emoji_card", "emoji_sheet", "content", 3, 3, 3, 2, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 90, 68, 153),
        Box("mobile", "feed_compose", "drafts_sheet", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "feed_compose", "drafts_header", "drafts_sheet", "container", 3, 8, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 68, 16),
        Box("mobile", "feed_compose", "drafts_header_close", "drafts_header", "content", 0, 0, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "feed_compose", "drafts_header_title", "drafts_header", "content", 12, 0, 20, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 8, 48, 16),
        Box("mobile", "feed_compose", "drafts_header_search_button", "drafts_header", "content", 47, 0, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 50, 8, 58, 16),
        Box("mobile", "feed_compose", "drafts_header_add_button", "drafts_header", "content", 57, 0, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 8, 68, 16),
        Box("mobile", "feed_compose", "drafts_tabs", "drafts_sheet", "container", 3, 18, 3, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 18, 68, 24),
        Box("mobile", "feed_compose", "drafts_tab_profile", "drafts_tabs", "content", 0, 0, null, null, 18, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 18, 20, 24),
        Box("mobile", "feed_compose", "drafts_tab_community", "drafts_tabs", "content", 20, 0, null, null, 24, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 23, 18, 46, 24),
        Box("mobile", "feed_compose", "drafts_tab_indicator", "drafts_tabs", "decor", 0, 6, null, null, 18, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 24, 20, 24),
        Box("mobile", "feed_compose", "drafts_list", "drafts_sheet", "container", 3, 26, 3, 2, null, null, 0, "y", "draft_row", 14, 1, true, 0, 0, 0, 0, 3, 26, 68, 153),
        Box("mobile", "feed_compose", "draft_row", "drafts_list", "container", 0, null, 0, null, null, 14, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed_compose", "draft_title", "draft_row", "content", 2, 2, 10, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed_compose", "draft_preview", "draft_row", "content", 2, 7, 10, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed_compose", "draft_delete_button", "draft_row", "content", 58, 3, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "feed_compose", "drafts_rename_dialog", null, "overlay", 6, 60, 6, null, null, 28, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 60, 65, 87),
        Box("mobile", "feed_compose", "rename_title", "drafts_rename_dialog", "content", 3, 3, 3, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 9, 63, 62, 66),
        Box("mobile", "feed_compose", "rename_input", "drafts_rename_dialog", "content", 3, 9, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 9, 69, 62, 77),
        Box("mobile", "feed_compose", "rename_cancel", "drafts_rename_dialog", "content", 24, 19, null, null, 14, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 30, 79, 43, 84),
        Box("mobile", "feed_compose", "rename_save", "drafts_rename_dialog", "content", 40, 19, null, null, 16, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 46, 79, 61, 84),
        Box("mobile", "feed_compose", "attach_menu", null, "overlay", 1, 122, null, null, 32, 20, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 122, 32, 141),
        Box("mobile", "feed_compose", "attach_photo", "attach_menu", "content", 1, 1, 1, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 2, 123, 31, 130),
        Box("mobile", "feed_compose", "attach_video", "attach_menu", "content", 1, 10, 1, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 2, 132, 31, 139),
        Box("mobile", "login", "top_bar", null, "content", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "login", "auth_content", null, "container", 0, 17, 0, 6, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 17, 71, 149),
        Box("mobile", "login", "logo", "auth_content", "content", 4, 28, 4, null, null, 13, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 45, 67, 57),
        Box("mobile", "login", "auth_form", "auth_content", "container", 4, 50, 4, null, null, 44, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 67, 67, 110),
        Box("mobile", "login", "email_field", "auth_form", "content", 0, 0, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 67, 67, 75),
        Box("mobile", "login", "password_field", "auth_form", "content", 0, 12, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 79, 67, 87),
        Box("mobile", "login", "pre_submit_slot", "auth_form", "container", 0, 24, 0, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 91, 67, 97),
        Box("mobile", "login", "forgot_password_link", "pre_submit_slot", "content", 44, 0, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 91, 67, 94),
        Box("mobile", "login", "submit_button", "auth_form", "content", 0, 34, 0, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 101, 67, 110),
        Box("mobile", "login", "footer", "auth_content", "container", 4, 100, 4, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 117, 67, 120),
        Box("mobile", "login", "footer_prompt", "footer", "content", 7, 0, null, null, 30, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 11, 117, 40, 120),
        Box("mobile", "login", "footer_arrow", "footer", "content", 40, 0, null, null, 3, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 44, 117, 46, 120),
        Box("mobile", "login", "footer_action", "footer", "content", 46, 0, null, null, 11, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 50, 117, 60, 120),
        Box("mobile", "login", "busy_overlay", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "login", "busy_indicator", "busy_overlay", "content", 33, 75, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 33, 75, 38, 80),
        Box("mobile", "login", "login_error", null, "overlay", 4, 144, 4, 3, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 144, 67, 152),
        Box("mobile", "login", "login_error_text", "login_error", "content", 2, 2, 2, 2, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 146, 65, 150),
        Box("mobile", "messages", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "messages", "menu_button", "top_bar", "content", 3, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "messages", "title", "top_bar", "content", 15, 8, 22, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 8, 49, 16),
        Box("mobile", "messages", "search_button", "top_bar", "content", 50, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 50, 8, 58, 16),
        Box("mobile", "messages", "create_button", "top_bar", "content", 60, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 8, 68, 16),
        Box("mobile", "messages", "filter_row", null, "container", 0, 18, 0, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 18, 71, 24),
        Box("mobile", "messages", "sort_picker", "filter_row", "content", 3, 0, null, null, 24, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 18, 26, 24),
        Box("mobile", "messages", "chat_folders", "filter_row", "container", 31, 0, 3, null, null, 7, 0, "x", "folder_item", 9, 2, false, 0, 0, 0, 0, 31, 18, 68, 24),
        Box("mobile", "messages", "folder_item", "chat_folders", "content", null, 0, null, 0, 9, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "content", null, "container", 0, 26, 0, 17, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 26, 71, 138),
        Box("mobile", "messages", "conversations_list", "content", "container", 0, 0, 0, 0, null, null, 0, "y", "conversation_row", 20, 0, false, 0, 0, 0, 0, 0, 26, 71, 138),
        Box("mobile", "messages", "conversation_row", "conversations_list", "container", 0, null, 0, null, null, 20, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "conv_avatar", "conversation_row", "content", 3, 5, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "conv_body", "conversation_row", "container", 15, 5, 22, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "conv_name", "conv_body", "content", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
    )

    private fun boxesChunk7(): List<Box> = listOf(
        Box("mobile", "messages", "conv_preview", "conv_body", "content", 0, 5, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "conv_badge", "conversation_row", "content", 63, 7, null, null, 5, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "search_overlay", null, "overlay", 0, 26, 0, 17, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 26, 71, 138),
        Box("mobile", "messages", "search_list", "search_overlay", "container", 0, 0, 0, 0, null, null, 0, "y", "search_row", 20, 0, false, 0, 0, 0, 0, 0, 26, 71, 138),
        Box("mobile", "messages", "search_row", "search_list", "container", 0, null, 0, null, null, 20, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "search_avatar", "search_row", "content", 3, 5, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "search_name", "search_row", "content", 15, 5, 14, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "search_preview", "search_row", "content", 15, 10, 14, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "create_folder_sheet", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "messages", "sheet_header", "create_folder_sheet", "container", 3, 8, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 68, 16),
        Box("mobile", "messages", "sheet_close", "sheet_header", "content", 0, 0, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 10, 15),
        Box("mobile", "messages", "sheet_title", "sheet_header", "content", 11, 1, 14, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 9, 54, 14),
        Box("mobile", "messages", "sheet_create_action", "sheet_header", "content", 54, 1, null, null, 12, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 9, 68, 15),
        Box("mobile", "messages", "folder_name_field", "create_folder_sheet", "content", 3, 20, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 20, 68, 28),
        Box("mobile", "messages", "folder_icon_picker", "create_folder_sheet", "container", 3, 31, 3, null, null, 7, 0, "x", "folder_icon_chip", 9, 2, false, 0, 0, 0, 0, 3, 31, 68, 37),
        Box("mobile", "messages", "folder_icon_chip", "folder_icon_picker", "content", null, 0, null, 0, 9, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "folder_members_list", "create_folder_sheet", "container", 3, 40, 3, 8, null, null, 0, "y", "folder_member_row", 12, 0, false, 0, 0, 0, 0, 3, 40, 68, 147),
        Box("mobile", "messages", "folder_member_row", "folder_members_list", "container", 0, null, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "member_avatar", "folder_member_row", "content", 0, 2, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "member_name", "folder_member_row", "content", 10, 2, 3, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "member_handle", "folder_member_row", "content", 10, 6, 3, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "create_group_sheet", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "messages", "group_header", "create_group_sheet", "container", 3, 8, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 68, 16),
        Box("mobile", "messages", "group_close", "group_header", "content", 0, 0, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 10, 15),
        Box("mobile", "messages", "group_title", "group_header", "content", 11, 1, 14, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 9, 54, 14),
        Box("mobile", "messages", "group_create_action", "group_header", "content", 54, 1, null, null, 12, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 9, 68, 15),
        Box("mobile", "messages", "group_title_field", "create_group_sheet", "content", 3, 20, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 20, 68, 28),
        Box("mobile", "messages", "group_search_field", "create_group_sheet", "content", 3, 31, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 31, 68, 39),
        Box("mobile", "messages", "group_candidates_list", "create_group_sheet", "container", 3, 42, 3, 8, null, null, 0, "y", "group_candidate_row", 12, 0, false, 0, 0, 0, 0, 3, 42, 68, 147),
        Box("mobile", "messages", "group_candidate_row", "group_candidates_list", "container", 0, null, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "candidate_avatar", "group_candidate_row", "content", 0, 2, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "candidate_name", "group_candidate_row", "content", 10, 2, 3, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "candidate_handle", "group_candidate_row", "content", 10, 6, 3, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages", "fscp_unlock_sheet", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "messages", "unlock_sheet", "fscp_unlock_sheet", "container", 6, 55, 6, null, null, 48, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 55, 65, 102),
        Box("mobile", "messages", "unlock_title", "unlock_sheet", "content", 4, 4, 4, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 59, 61, 64),
        Box("mobile", "messages", "unlock_text", "unlock_sheet", "content", 4, 11, 4, null, null, 16, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 66, 61, 81),
        Box("mobile", "messages", "unlock_password_field", "unlock_sheet", "content", 4, 28, 4, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 83, 61, 91),
        Box("mobile", "messages", "unlock_actions", "unlock_sheet", "container", 4, 39, 4, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 94, 61, 100),
        Box("mobile", "messages", "unlock_later_button", "unlock_actions", "content", 0, 0, null, null, 24, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 94, 33, 100),
        Box("mobile", "messages", "unlock_restore_button", "unlock_actions", "content", 28, 0, null, null, 24, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 38, 94, 61, 100),
        Box("mobile", "messages", "create_menu", null, "overlay", 30, 20, 2, null, null, 20, 0, null, null, null, null, null, 0, 0, 0, 0, 30, 20, 69, 39),
        Box("mobile", "messages", "menu_item_folder", "create_menu", "content", 2, 2, 2, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 32, 22, 67, 28),
        Box("mobile", "messages", "menu_item_group", "create_menu", "content", 2, 10, 2, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 32, 30, 67, 36),
        Box("mobile", "messages", "chat_push_dim", null, "decor", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "messages", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "messages", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "messages", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "messages", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "messages", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "messages", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "messages_thread", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "messages_thread", "back_button", "top_bar", "content", 2, 8, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 2, 8, 7, 13),
        Box("mobile", "messages_thread", "thread_avatar", "top_bar", "content", 10, 7, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 7, 18, 15),
        Box("mobile", "messages_thread", "thread_info", "top_bar", "container", 22, 7, 12, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 22, 7, 59, 15),
        Box("mobile", "messages_thread", "thread_name", "thread_info", "content", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 22, 7, 59, 11),
        Box("mobile", "messages_thread", "thread_status", "thread_info", "content", 0, 5, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 22, 12, 59, 15),
        Box("mobile", "messages_thread", "thread_more", "top_bar", "content", 60, 7, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 7, 68, 15),
        Box("mobile", "messages_thread", "messages_area", null, "container", 0, 18, 0, 20, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 18, 71, 135),
        Box("mobile", "messages_thread", "messages_list", "messages_area", "container", 0, 0, 0, 0, null, null, 0, "y", "message_row", 18, 3, false, 0, 0, 0, 0, 0, 18, 71, 135),
        Box("mobile", "messages_thread", "message_row", "messages_list", "container", 0, null, 0, null, null, 18, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages_thread", "message_avatar", "message_row", "content", 3, 9, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages_thread", "message_bubble", "message_row", "content", 15, 0, 6, null, null, 18, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages_thread", "jump_to_latest", "messages_area", "overlay", 22, 105, 22, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 22, 123, 49, 129),
    )

    private fun boxesChunk8(): List<Box> = listOf(
        Box("mobile", "messages_thread", "composer", null, "container", 0, 136, 0, null, null, 20, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 136, 71, 155),
        Box("mobile", "messages_thread", "compose_field", "composer", "container", 3, 3, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 139, 68, 147),
        Box("mobile", "messages_thread", "emoji_button", "compose_field", "content", 1, 2, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 141, 9, 146),
        Box("mobile", "messages_thread", "compose_input", "compose_field", "content", 8, 1, 15, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 11, 140, 53, 146),
        Box("mobile", "messages_thread", "attach_button", "compose_field", "content", 52, 2, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 55, 141, 60, 146),
        Box("mobile", "messages_thread", "send_button", "compose_field", "content", 59, 2, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 62, 141, 67, 146),
        Box("mobile", "messages_thread", "voice_bar", "composer", "overlay", 3, 3, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 139, 68, 147),
        Box("mobile", "messages_thread", "voice_discard", "voice_bar", "content", 1, 2, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 141, 9, 146),
        Box("mobile", "messages_thread", "voice_timer", "voice_bar", "content", 9, 2, null, null, 7, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 141, 18, 145),
        Box("mobile", "messages_thread", "voice_waveform", "voice_bar", "content", 18, 2, 15, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 21, 141, 53, 145),
        Box("mobile", "messages_thread", "voice_send", "voice_bar", "content", 59, 2, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 62, 141, 67, 146),
        Box("mobile", "messages_thread", "chat_more_menu", null, "overlay", 28, 18, 3, null, null, 52, 0, null, null, null, null, null, 0, 0, 0, 0, 28, 18, 68, 69),
        Box("mobile", "messages_thread", "menu_search", "chat_more_menu", "content", 2, 2, 2, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 30, 20, 66, 26),
        Box("mobile", "messages_thread", "menu_media", "chat_more_menu", "content", 2, 10, 2, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 30, 28, 66, 34),
        Box("mobile", "messages_thread", "menu_pinned", "chat_more_menu", "content", 2, 18, 2, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 30, 36, 66, 42),
        Box("mobile", "messages_thread", "menu_mute", "chat_more_menu", "content", 2, 26, 2, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 30, 44, 66, 50),
        Box("mobile", "messages_thread", "menu_archive", "chat_more_menu", "content", 2, 34, 2, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 30, 52, 66, 58),
        Box("mobile", "messages_thread", "menu_delete", "chat_more_menu", "content", 2, 42, 2, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 30, 60, 66, 66),
        Box("mobile", "messages_thread", "bubble_menu", null, "overlay", 20, 60, 20, null, null, 32, 0, null, null, null, null, null, 0, 0, 0, 0, 20, 60, 51, 91),
        Box("mobile", "messages_thread", "menu_reply", "bubble_menu", "content", 2, 2, 2, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 22, 62, 49, 67),
        Box("mobile", "messages_thread", "menu_copy", "bubble_menu", "content", 2, 9, 2, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 22, 69, 49, 74),
        Box("mobile", "messages_thread", "menu_report", "bubble_menu", "content", 2, 16, 2, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 22, 76, 49, 81),
        Box("mobile", "messages_thread", "menu_delete_message", "bubble_menu", "content", 2, 23, 2, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 22, 83, 49, 88),
        Box("mobile", "messages_thread", "group_members_sheet", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "messages_thread", "members_header", "group_members_sheet", "container", 6, 8, 6, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 8, 65, 16),
        Box("mobile", "messages_thread", "members_close", "members_header", "content", 0, 1, null, null, 12, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 9, 17, 15),
        Box("mobile", "messages_thread", "members_title", "members_header", "content", 13, 1, 13, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 19, 9, 52, 14),
        Box("mobile", "messages_thread", "members_save", "members_header", "content", 48, 1, null, null, 12, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 54, 9, 65, 15),
        Box("mobile", "messages_thread", "members_title_field", "group_members_sheet", "content", 6, 20, 6, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 20, 65, 28),
        Box("mobile", "messages_thread", "members_list", "group_members_sheet", "container", 6, 31, 6, 8, null, null, 0, "y", "member_row", 12, 0, false, 0, 0, 0, 0, 6, 31, 65, 147),
        Box("mobile", "messages_thread", "member_row", "members_list", "container", 0, null, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages_thread", "row_avatar", "member_row", "content", 0, 2, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages_thread", "row_name", "member_row", "content", 10, 2, 14, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages_thread", "row_handle", "member_row", "content", 10, 6, 14, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages_thread", "row_kick", "member_row", "content", 49, 3, null, null, 11, 6, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "messages_thread", "fscp_unlock_sheet", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "messages_thread", "unlock_sheet", "fscp_unlock_sheet", "container", 6, 55, 6, null, null, 48, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 55, 65, 102),
        Box("mobile", "messages_thread", "unlock_title", "unlock_sheet", "content", 4, 4, 4, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 59, 61, 64),
        Box("mobile", "messages_thread", "unlock_text", "unlock_sheet", "content", 4, 11, 4, null, null, 16, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 66, 61, 81),
        Box("mobile", "messages_thread", "unlock_password_field", "unlock_sheet", "content", 4, 28, 4, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 83, 61, 91),
        Box("mobile", "messages_thread", "unlock_actions", "unlock_sheet", "container", 4, 39, 4, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 94, 61, 100),
        Box("mobile", "messages_thread", "unlock_later_button", "unlock_actions", "content", 0, 0, null, null, 24, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 94, 33, 100),
        Box("mobile", "messages_thread", "unlock_restore_button", "unlock_actions", "content", 28, 0, null, null, 24, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 38, 94, 61, 100),
        Box("mobile", "messages_thread", "safety_number_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "messages_thread", "safety_dialog", "safety_number_modal", "container", 6, 40, 6, null, null, 70, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 40, 65, 109),
        Box("mobile", "messages_thread", "safety_title", "safety_dialog", "content", 4, 4, 4, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 44, 61, 49),
        Box("mobile", "messages_thread", "safety_body", "safety_dialog", "content", 4, 11, 4, null, null, 28, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 51, 61, 78),
        Box("mobile", "messages_thread", "safety_verify_button", "safety_dialog", "content", 4, 42, 4, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 82, 61, 90),
        Box("mobile", "messages_thread", "safety_close_button", "safety_dialog", "content", 4, 53, 4, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 93, 61, 100),
        Box("mobile", "messages_thread", "report_message_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "messages_thread", "report_dialog", "report_message_modal", "container", 8, 50, 8, null, null, 50, 0, null, null, null, null, null, 0, 0, 0, 0, 8, 50, 63, 99),
        Box("mobile", "messages_thread", "report_title", "report_dialog", "content", 4, 4, 4, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 54, 59, 59),
        Box("mobile", "messages_thread", "report_body", "report_dialog", "content", 4, 11, 4, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 61, 59, 70),
        Box("mobile", "messages_thread", "report_category_field", "report_dialog", "content", 4, 22, 4, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 72, 59, 80),
        Box("mobile", "messages_thread", "report_cancel_button", "report_dialog", "content", 4, 33, 4, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 83, 59, 89),
        Box("mobile", "messages_thread", "report_confirm_button", "report_dialog", "content", 4, 41, 4, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 91, 59, 97),
        Box("mobile", "music", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "music", "menu_button", "top_bar", "content", 3, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "music", "title", "top_bar", "content", 15, 8, 22, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 8, 49, 16),
        Box("mobile", "music", "search_button", "top_bar", "content", 50, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 50, 8, 58, 16),
        Box("mobile", "music", "create_button", "top_bar", "content", 60, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 8, 68, 16),
        Box("mobile", "music", "tabs", null, "container", 0, 18, 0, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 18, 71, 24),
        Box("mobile", "music", "tab_recommendations", "tabs", "content", 3, 0, null, null, 27, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 18, 29, 24),
        Box("mobile", "music", "tab_my_music", "tabs", "content", 31, 0, null, null, 24, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 31, 18, 54, 24),
    )

    private fun boxesChunk9(): List<Box> = listOf(
        Box("mobile", "music", "tab_indicator", "tabs", "decor", 4, 6, null, null, 25, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 24, 28, 24),
        Box("mobile", "music", "body", null, "container", 0, 26, 0, 29, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 26, 71, 126),
        Box("mobile", "music", "flow_card", "body", "container", 3, 3, 3, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 29, 68, 45),
        Box("mobile", "music", "flow_art", "flow_card", "content", 3, 3, null, null, 11, 11, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 32, 16, 42),
        Box("mobile", "music", "flow_meta", "flow_card", "content", 16, 3, 12, null, null, 11, 0, null, null, null, null, null, 0, 0, 0, 0, 19, 32, 56, 42),
        Box("mobile", "music", "flow_play", "flow_card", "content", 54, 4, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 33, 65, 41),
        Box("mobile", "music", "genres_section", "body", "container", 0, 23, 0, null, null, 25, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 49, 71, 73),
        Box("mobile", "music", "genres_title", "genres_section", "content", 3, 0, 3, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 49, 68, 54),
        Box("mobile", "music", "genres_list", "genres_section", "container", 0, 7, 0, null, null, 18, 0, "x", "genre_card", 27, 3, false, 0, 0, 0, 0, 0, 56, 71, 73),
        Box("mobile", "music", "genre_card", "genres_list", "container", null, 0, null, 0, 27, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music", "genre_icon", "genre_card", "content", 3, 3, null, null, 5, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music", "genre_title", "genre_card", "content", 3, 11, 3, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music", "search_overlay", null, "overlay", 0, 26, 0, 29, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 26, 71, 126),
        Box("mobile", "music", "search_list", "search_overlay", "container", 0, 3, 0, 3, null, null, 0, "y", "track_row", 13, 0, false, 0, 0, 0, 0, 0, 29, 71, 123),
        Box("mobile", "music", "track_row", "search_list", "container", 3, null, 3, null, null, 13, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music", "track_cover", "track_row", "content", 3, 2, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music", "track_meta", "track_row", "content", 13, 2, 13, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music", "track_duration", "track_row", "content", 55, 4, null, null, 8, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music", "add_track_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "music", "modal_header", "add_track_modal", "container", 3, 8, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 68, 16),
        Box("mobile", "music", "modal_close", "modal_header", "content", 0, 0, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 10, 15),
        Box("mobile", "music", "modal_title", "modal_header", "content", 11, 1, 11, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 9, 57, 14),
        Box("mobile", "music", "upload_tabs", "add_track_modal", "container", 3, 18, 3, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 18, 68, 24),
        Box("mobile", "music", "upload_tab_self", "upload_tabs", "content", 0, 0, null, null, 20, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 18, 22, 24),
        Box("mobile", "music", "upload_tab_platform", "upload_tabs", "content", 22, 0, null, null, 24, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 25, 18, 48, 24),
        Box("mobile", "music", "upload_form", "add_track_modal", "container", 3, 26, 3, null, null, 87, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 26, 68, 112),
        Box("mobile", "music", "form_title", "upload_form", "content", 3, 3, 3, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 29, 65, 34),
        Box("mobile", "music", "file_picker", "upload_form", "content", 3, 10, 3, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 36, 65, 47),
        Box("mobile", "music", "title_field", "upload_form", "content", 3, 23, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 49, 65, 57),
        Box("mobile", "music", "artist_field", "upload_form", "content", 3, 33, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 59, 65, 67),
        Box("mobile", "music", "tags_field", "upload_form", "content", 3, 43, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 69, 65, 77),
        Box("mobile", "music", "palette_label", "upload_form", "content", 3, 53, 3, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 79, 65, 83),
        Box("mobile", "music", "palette_row", "upload_form", "container", 3, 59, 3, null, null, 7, 0, "x", "palette_dot", 7, 2, false, 0, 0, 0, 0, 6, 85, 65, 91),
        Box("mobile", "music", "palette_dot", "palette_row", "content", null, 0, null, 0, 7, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music", "kind_chips", "upload_form", "container", 3, 67, 3, null, null, 7, 0, "x", "kind_chip", 16, 2, false, 0, 0, 0, 0, 6, 93, 65, 99),
        Box("mobile", "music", "kind_chip", "kind_chips", "content", null, 0, null, 0, 16, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music", "submit_button", "upload_form", "content", 3, 75, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 101, 65, 109),
        Box("mobile", "music", "mini_player", null, "container", 0, 127, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 127, 71, 138),
        Box("mobile", "music", "mini_cover", "mini_player", "content", 3, 2, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 129, 10, 136),
        Box("mobile", "music", "mini_meta", "mini_player", "container", 13, 1, 38, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 128, 33, 137),
        Box("mobile", "music", "mini_title", "mini_meta", "content", 0, 0, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 128, 33, 131),
        Box("mobile", "music", "mini_artist", "mini_meta", "content", 0, 4, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 132, 33, 135),
        Box("mobile", "music", "mini_progress", "mini_meta", "content", 0, 9, 0, null, null, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 137, 33, 137),
        Box("mobile", "music", "mini_time", "mini_player", "content", 34, 4, null, null, 7, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 34, 131, 40, 134),
        Box("mobile", "music", "mini_prev", "mini_player", "content", 41, 3, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 41, 130, 46, 135),
        Box("mobile", "music", "mini_play", "mini_player", "content", 47, 2, null, null, 7, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 47, 129, 53, 136),
        Box("mobile", "music", "mini_next", "mini_player", "content", 55, 3, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 55, 130, 60, 135),
        Box("mobile", "music", "mini_close", "mini_player", "content", 63, 3, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 63, 130, 68, 135),
        Box("mobile", "music", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "music", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "music", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "music", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "music", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "music", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "music_artist", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "music_artist", "back_button", "top_bar", "content", 3, 8, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 10, 15),
        Box("mobile", "music_artist", "title_block", "top_bar", "container", 14, 8, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 8, 68, 16),
        Box("mobile", "music_artist", "title_text", "title_block", "content", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 8, 68, 12),
        Box("mobile", "music_artist", "subtitle_text", "title_block", "content", 0, 5, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 13, 68, 16),
        Box("mobile", "music_artist", "content", null, "container", 0, 18, 0, 29, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 18, 71, 126),
        Box("mobile", "music_artist", "hero", "content", "container", 3, 3, 3, null, null, 25, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 21, 68, 45),
        Box("mobile", "music_artist", "hero_cover", "hero", "content", 3, 3, null, null, 19, 19, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 24, 24, 42),
        Box("mobile", "music_artist", "hero_meta", "hero", "container", 25, 3, 3, null, null, 19, 0, null, null, null, null, null, 0, 0, 0, 0, 28, 24, 65, 42),
        Box("mobile", "music_artist", "hero_title", "hero_meta", "content", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 28, 24, 65, 28),
    )

    private fun boxesChunk10(): List<Box> = listOf(
        Box("mobile", "music_artist", "hero_subtitle", "hero_meta", "content", 0, 5, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 28, 29, 65, 32),
        Box("mobile", "music_artist", "play_all_button", "hero_meta", "content", 0, 10, null, null, 21, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 28, 34, 48, 41),
        Box("mobile", "music_artist", "tracks_title", "content", "content", 3, 31, 3, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 49, 68, 54),
        Box("mobile", "music_artist", "tracks_list", "content", "container", 0, 39, 0, 3, null, null, 0, "y", "track_row", 13, 0, false, 0, 0, 0, 0, 0, 57, 71, 123),
        Box("mobile", "music_artist", "track_row", "tracks_list", "container", 3, null, 3, null, null, 13, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music_artist", "track_cover", "track_row", "content", 3, 2, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music_artist", "track_meta", "track_row", "content", 13, 2, 13, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music_artist", "track_duration", "track_row", "content", 55, 4, null, null, 8, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music_artist", "mini_player", null, "container", 0, 127, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 127, 71, 138),
        Box("mobile", "music_artist", "mini_cover", "mini_player", "content", 3, 2, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 129, 10, 136),
        Box("mobile", "music_artist", "mini_meta", "mini_player", "container", 13, 1, 38, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 128, 33, 137),
        Box("mobile", "music_artist", "mini_title", "mini_meta", "content", 0, 0, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 128, 33, 131),
        Box("mobile", "music_artist", "mini_artist", "mini_meta", "content", 0, 4, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 132, 33, 135),
        Box("mobile", "music_artist", "mini_progress", "mini_meta", "content", 0, 9, 0, null, null, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 137, 33, 137),
        Box("mobile", "music_artist", "mini_time", "mini_player", "content", 34, 4, null, null, 7, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 34, 131, 40, 134),
        Box("mobile", "music_artist", "mini_prev", "mini_player", "content", 41, 3, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 41, 130, 46, 135),
        Box("mobile", "music_artist", "mini_play", "mini_player", "content", 47, 2, null, null, 7, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 47, 129, 53, 136),
        Box("mobile", "music_artist", "mini_next", "mini_player", "content", 55, 3, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 55, 130, 60, 135),
        Box("mobile", "music_artist", "mini_close", "mini_player", "content", 63, 3, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 63, 130, 68, 135),
        Box("mobile", "music_artist", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "music_artist", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "music_artist", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "music_artist", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "music_artist", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "music_artist", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "music_genre", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "music_genre", "back_button", "top_bar", "content", 3, 8, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 10, 15),
        Box("mobile", "music_genre", "title_block", "top_bar", "container", 14, 8, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 8, 68, 16),
        Box("mobile", "music_genre", "title_text", "title_block", "content", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 8, 68, 12),
        Box("mobile", "music_genre", "subtitle_text", "title_block", "content", 0, 5, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 13, 68, 16),
        Box("mobile", "music_genre", "content", null, "container", 0, 18, 0, 29, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 18, 71, 126),
        Box("mobile", "music_genre", "flow_card", "content", "container", 3, 3, 3, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 21, 68, 37),
        Box("mobile", "music_genre", "flow_art", "flow_card", "content", 3, 3, null, null, 11, 11, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 24, 16, 34),
        Box("mobile", "music_genre", "flow_meta", "flow_card", "content", 16, 3, 12, null, null, 11, 0, null, null, null, null, null, 0, 0, 0, 0, 19, 24, 56, 34),
        Box("mobile", "music_genre", "flow_play", "flow_card", "content", 54, 4, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 25, 65, 33),
        Box("mobile", "music_genre", "subgenres_section", "content", "container", 0, 23, 0, null, null, 20, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 41, 71, 60),
        Box("mobile", "music_genre", "subgenres_title", "subgenres_section", "content", 3, 0, 3, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 41, 68, 46),
        Box("mobile", "music_genre", "subgenres_chips", "subgenres_section", "container", 0, 7, 0, null, null, 7, 0, "x", "subgenre_chip", 20, 2, false, 0, 0, 0, 0, 0, 48, 71, 54),
        Box("mobile", "music_genre", "subgenre_chip", "subgenres_chips", "content", null, 0, null, 0, 20, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music_genre", "collection_title", "content", "content", 3, 46, 3, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 64, 68, 69),
        Box("mobile", "music_genre", "tracks_list", "content", "container", 0, 53, 0, 3, null, null, 0, "y", "track_row", 13, 0, false, 0, 0, 0, 0, 0, 71, 71, 123),
        Box("mobile", "music_genre", "track_row", "tracks_list", "container", 3, null, 3, null, null, 13, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music_genre", "track_cover", "track_row", "content", 3, 2, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music_genre", "track_meta", "track_row", "content", 13, 2, 13, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music_genre", "track_duration", "track_row", "content", 55, 4, null, null, 8, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music_genre", "mini_player", null, "container", 0, 127, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 127, 71, 138),
        Box("mobile", "music_genre", "mini_cover", "mini_player", "content", 3, 2, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 129, 10, 136),
        Box("mobile", "music_genre", "mini_meta", "mini_player", "container", 13, 1, 38, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 128, 33, 137),
        Box("mobile", "music_genre", "mini_title", "mini_meta", "content", 0, 0, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 128, 33, 131),
        Box("mobile", "music_genre", "mini_artist", "mini_meta", "content", 0, 4, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 132, 33, 135),
        Box("mobile", "music_genre", "mini_progress", "mini_meta", "content", 0, 9, 0, null, null, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 137, 33, 137),
        Box("mobile", "music_genre", "mini_time", "mini_player", "content", 34, 4, null, null, 7, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 34, 131, 40, 134),
        Box("mobile", "music_genre", "mini_prev", "mini_player", "content", 41, 3, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 41, 130, 46, 135),
        Box("mobile", "music_genre", "mini_play", "mini_player", "content", 47, 2, null, null, 7, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 47, 129, 53, 136),
        Box("mobile", "music_genre", "mini_next", "mini_player", "content", 55, 3, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 55, 130, 60, 135),
        Box("mobile", "music_genre", "mini_close", "mini_player", "content", 63, 3, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 63, 130, 68, 135),
        Box("mobile", "music_genre", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "music_genre", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "music_genre", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "music_genre", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "music_genre", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "music_genre", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "music_playlist", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "music_playlist", "back_button", "top_bar", "content", 3, 8, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 10, 15),
    )

    private fun boxesChunk11(): List<Box> = listOf(
        Box("mobile", "music_playlist", "title_block", "top_bar", "container", 14, 8, 12, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 8, 59, 16),
        Box("mobile", "music_playlist", "title_text", "title_block", "content", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 8, 59, 12),
        Box("mobile", "music_playlist", "subtitle_text", "title_block", "content", 0, 5, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 13, 59, 16),
        Box("mobile", "music_playlist", "delete_button", "top_bar", "content", 61, 8, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 61, 8, 68, 15),
        Box("mobile", "music_playlist", "content", null, "container", 0, 18, 0, 29, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 18, 71, 126),
        Box("mobile", "music_playlist", "hero", "content", "container", 3, 3, 3, null, null, 25, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 21, 68, 45),
        Box("mobile", "music_playlist", "hero_cover", "hero", "content", 3, 3, null, null, 19, 19, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 24, 24, 42),
        Box("mobile", "music_playlist", "hero_meta", "hero", "container", 25, 3, 3, null, null, 19, 0, null, null, null, null, null, 0, 0, 0, 0, 28, 24, 65, 42),
        Box("mobile", "music_playlist", "hero_title", "hero_meta", "content", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 28, 24, 65, 28),
        Box("mobile", "music_playlist", "hero_subtitle", "hero_meta", "content", 0, 5, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 28, 29, 65, 32),
        Box("mobile", "music_playlist", "play_all_button", "hero_meta", "content", 0, 10, null, null, 21, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 28, 34, 48, 41),
        Box("mobile", "music_playlist", "tracks_title", "content", "content", 3, 31, 3, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 49, 68, 54),
        Box("mobile", "music_playlist", "tracks_list", "content", "container", 0, 39, 0, 3, null, null, 0, "y", "track_row", 13, 0, false, 0, 0, 0, 0, 0, 57, 71, 123),
        Box("mobile", "music_playlist", "track_row", "tracks_list", "container", 3, null, 3, null, null, 13, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music_playlist", "track_cover", "track_row", "content", 3, 2, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music_playlist", "track_meta", "track_row", "content", 13, 2, 13, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music_playlist", "track_duration", "track_row", "content", 55, 4, null, null, 8, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music_playlist", "mini_player", null, "container", 0, 127, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 127, 71, 138),
        Box("mobile", "music_playlist", "mini_cover", "mini_player", "content", 3, 2, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 129, 10, 136),
        Box("mobile", "music_playlist", "mini_meta", "mini_player", "container", 13, 1, 38, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 128, 33, 137),
        Box("mobile", "music_playlist", "mini_title", "mini_meta", "content", 0, 0, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 128, 33, 131),
        Box("mobile", "music_playlist", "mini_artist", "mini_meta", "content", 0, 4, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 132, 33, 135),
        Box("mobile", "music_playlist", "mini_progress", "mini_meta", "content", 0, 9, 0, null, null, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 137, 33, 137),
        Box("mobile", "music_playlist", "mini_time", "mini_player", "content", 34, 4, null, null, 7, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 34, 131, 40, 134),
        Box("mobile", "music_playlist", "mini_prev", "mini_player", "content", 41, 3, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 41, 130, 46, 135),
        Box("mobile", "music_playlist", "mini_play", "mini_player", "content", 47, 2, null, null, 7, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 47, 129, 53, 136),
        Box("mobile", "music_playlist", "mini_next", "mini_player", "content", 55, 3, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 55, 130, 60, 135),
        Box("mobile", "music_playlist", "mini_close", "mini_player", "content", 63, 3, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 63, 130, 68, 135),
        Box("mobile", "music_playlist", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "music_playlist", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "music_playlist", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "music_playlist", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "music_playlist", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "music_playlist", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "music_subgenre", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "music_subgenre", "back_button", "top_bar", "content", 3, 8, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 10, 15),
        Box("mobile", "music_subgenre", "title_block", "top_bar", "container", 14, 8, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 8, 68, 16),
        Box("mobile", "music_subgenre", "title_text", "title_block", "content", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 8, 68, 12),
        Box("mobile", "music_subgenre", "subtitle_text", "title_block", "content", 0, 5, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 13, 68, 16),
        Box("mobile", "music_subgenre", "content", null, "container", 0, 18, 0, 29, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 18, 71, 126),
        Box("mobile", "music_subgenre", "flow_card", "content", "container", 3, 3, 3, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 21, 68, 37),
        Box("mobile", "music_subgenre", "flow_art", "flow_card", "content", 3, 3, null, null, 11, 11, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 24, 16, 34),
        Box("mobile", "music_subgenre", "flow_meta", "flow_card", "content", 16, 3, 12, null, null, 11, 0, null, null, null, null, null, 0, 0, 0, 0, 19, 24, 56, 34),
        Box("mobile", "music_subgenre", "flow_play", "flow_card", "content", 54, 4, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 25, 65, 33),
        Box("mobile", "music_subgenre", "collection_title", "content", "content", 3, 23, 3, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 41, 68, 46),
        Box("mobile", "music_subgenre", "tracks_list", "content", "container", 0, 31, 0, 3, null, null, 0, "y", "track_row", 13, 0, false, 0, 0, 0, 0, 0, 49, 71, 123),
        Box("mobile", "music_subgenre", "track_row", "tracks_list", "container", 3, null, 3, null, null, 13, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music_subgenre", "track_cover", "track_row", "content", 3, 2, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music_subgenre", "track_meta", "track_row", "content", 13, 2, 13, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music_subgenre", "track_duration", "track_row", "content", 55, 4, null, null, 8, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "music_subgenre", "mini_player", null, "container", 0, 127, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 127, 71, 138),
        Box("mobile", "music_subgenre", "mini_cover", "mini_player", "content", 3, 2, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 129, 10, 136),
        Box("mobile", "music_subgenre", "mini_meta", "mini_player", "container", 13, 1, 38, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 128, 33, 137),
        Box("mobile", "music_subgenre", "mini_title", "mini_meta", "content", 0, 0, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 128, 33, 131),
        Box("mobile", "music_subgenre", "mini_artist", "mini_meta", "content", 0, 4, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 132, 33, 135),
        Box("mobile", "music_subgenre", "mini_progress", "mini_meta", "content", 0, 9, 0, null, null, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 13, 137, 33, 137),
        Box("mobile", "music_subgenre", "mini_time", "mini_player", "content", 34, 4, null, null, 7, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 34, 131, 40, 134),
        Box("mobile", "music_subgenre", "mini_prev", "mini_player", "content", 41, 3, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 41, 130, 46, 135),
        Box("mobile", "music_subgenre", "mini_play", "mini_player", "content", 47, 2, null, null, 7, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 47, 129, 53, 136),
        Box("mobile", "music_subgenre", "mini_next", "mini_player", "content", 55, 3, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 55, 130, 60, 135),
        Box("mobile", "music_subgenre", "mini_close", "mini_player", "content", 63, 3, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 63, 130, 68, 135),
        Box("mobile", "music_subgenre", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "music_subgenre", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "music_subgenre", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
    )

    private fun boxesChunk12(): List<Box> = listOf(
        Box("mobile", "music_subgenre", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "music_subgenre", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "music_subgenre", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "not_found", "top_bar", null, "content", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "not_found", "title", null, "content", 4, 68, 4, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 68, 67, 73),
        Box("mobile", "not_found", "link", null, "content", 4, 78, 4, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 78, 67, 87),
        Box("mobile", "notifications", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "notifications", "menu_button", "top_bar", "content", 3, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "notifications", "title", "top_bar", "content", 15, 8, 13, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 8, 58, 16),
        Box("mobile", "notifications", "search_button", "top_bar", "content", 60, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 8, 68, 16),
        Box("mobile", "notifications", "nav_row", null, "container", 0, 18, 0, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 18, 71, 24),
        Box("mobile", "notifications", "category_picker", "nav_row", "content", 3, 0, null, null, 30, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 18, 32, 24),
        Box("mobile", "notifications", "clear_button", "nav_row", "content", 46, 0, null, null, 23, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 46, 18, 68, 24),
        Box("mobile", "notifications", "list", null, "container", 0, 26, 0, 17, null, null, 0, "y", "notification_row", 24, 0, false, 0, 0, 0, 0, 0, 26, 71, 138),
        Box("mobile", "notifications", "notification_row", "list", "container", 0, null, 0, null, null, 24, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "notifications", "notif_icon", "notification_row", "content", 3, 7, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "notifications", "notif_body", "notification_row", "container", 15, 5, 22, null, null, 14, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "notifications", "notif_text", "notif_body", "content", 0, 0, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "notifications", "notif_time", "notif_body", "content", 0, 9, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "notifications", "notif_action", "notification_row", "content", 52, 8, null, null, 18, 8, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "notifications", "clear_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "notifications", "clear_dialog", "clear_modal", "container", 6, 48, 6, null, null, 60, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 48, 65, 107),
        Box("mobile", "notifications", "clear_icon", "clear_dialog", "content", 25, 4, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 31, 52, 39, 60),
        Box("mobile", "notifications", "clear_title", "clear_dialog", "content", 4, 15, 4, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 63, 61, 68),
        Box("mobile", "notifications", "clear_body", "clear_dialog", "content", 4, 22, 4, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 70, 61, 79),
        Box("mobile", "notifications", "clear_confirm", "clear_dialog", "content", 4, 34, 4, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 82, 61, 90),
        Box("mobile", "notifications", "clear_cancel", "clear_dialog", "content", 4, 44, 4, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 92, 61, 99),
        Box("mobile", "notifications", "app_update_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "notifications", "update_dialog", "app_update_modal", "container", 8, 56, 8, null, null, 44, 0, null, null, null, null, null, 0, 0, 0, 0, 8, 56, 63, 99),
        Box("mobile", "notifications", "update_icon", "update_dialog", "content", 23, 4, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 31, 60, 39, 68),
        Box("mobile", "notifications", "update_title", "update_dialog", "content", 4, 15, 4, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 71, 59, 76),
        Box("mobile", "notifications", "update_bar", "update_dialog", "content", 4, 23, 4, null, null, 2, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 79, 59, 80),
        Box("mobile", "notifications", "update_pct", "update_dialog", "content", 4, 26, 4, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 82, 59, 85),
        Box("mobile", "notifications", "update_close", "update_dialog", "content", 4, 33, 4, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 89, 59, 96),
        Box("mobile", "notifications", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "notifications", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "notifications", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "notifications", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "notifications", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "notifications", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "people", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "people", "menu_button", "top_bar", "content", 3, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "people", "title", "top_bar", "content", 15, 8, 13, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 8, 58, 16),
        Box("mobile", "people", "search_button", "top_bar", "content", 60, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 8, 68, 16),
        Box("mobile", "people", "tabs", null, "container", 0, 18, 0, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 18, 71, 24),
        Box("mobile", "people", "tab_recommended", "tabs", "content", 3, 0, null, null, 30, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 18, 32, 24),
        Box("mobile", "people", "tab_friends", "tabs", "content", 34, 0, null, null, 20, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 34, 18, 53, 24),
        Box("mobile", "people", "content", null, "container", 0, 26, 0, 17, null, null, 0, "y", "person_row", 20, 0, false, 0, 0, 0, 0, 0, 26, 71, 138),
        Box("mobile", "people", "person_row", "content", "container", 0, null, 0, null, null, 20, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "people", "person_avatar", "person_row", "content", 3, 5, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "people", "person_body", "person_row", "container", 15, 4, 12, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "people", "person_display_name", "person_body", "content", 0, 0, null, null, 26, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "people", "person_username", "person_body", "content", 27, 0, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "people", "person_followers", "person_body", "content", 0, 6, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "people", "person_follow_button", "person_row", "content", 62, 6, null, null, 7, 7, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "people", "search_overlay", null, "overlay", 0, 26, 0, 17, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 26, 71, 138),
        Box("mobile", "people", "search_list", "search_overlay", "container", 0, 0, 0, 0, null, null, 0, "y", "search_person_row", 20, 0, false, 0, 0, 0, 0, 0, 26, 71, 138),
        Box("mobile", "people", "search_person_row", "search_list", "container", 0, null, 0, null, null, 20, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "people", "s_avatar", "search_person_row", "content", 3, 5, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "people", "s_name", "search_person_row", "content", 15, 4, 12, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "people", "s_followers", "search_person_row", "content", 15, 10, 12, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "people", "s_follow_button", "search_person_row", "content", 62, 6, null, null, 7, 7, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "people", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "people", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
    )

    private fun boxesChunk13(): List<Box> = listOf(
        Box("mobile", "people", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "people", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "people", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "people", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "profile", "top_bar", null, "content", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "profile", "header", null, "container", 0, 18, 0, null, null, 62, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 18, 71, 79),
        Box("mobile", "profile", "profile_cover", "header", "decor", 3, 3, 3, null, null, 21, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 21, 68, 41),
        Box("mobile", "profile", "profile_info", "header", "container", 3, 15, 3, null, null, 45, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 33, 68, 77),
        Box("mobile", "profile", "profile_avatar", "profile_info", "content", 1, 0, null, null, 20, 20, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 33, 23, 52),
        Box("mobile", "profile", "profile_display_name", "profile_info", "content", 2, 22, null, null, 32, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 55, 36, 59),
        Box("mobile", "profile", "profile_username", "profile_info", "content", 36, 23, 3, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 39, 56, 65, 59),
        Box("mobile", "profile", "profile_stats", "profile_info", "content", 2, 28, 3, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 61, 65, 65),
        Box("mobile", "profile", "profile_actions", "profile_info", "container", 2, 36, 16, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 69, 52, 76),
        Box("mobile", "profile", "edit_profile_button", "profile_actions", "content", 0, 0, null, null, 38, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 69, 42, 76),
        Box("mobile", "profile", "profile_details_button", "profile_info", "content", 57, 34, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 67, 67, 74),
        Box("mobile", "profile", "posts_list", null, "container", 0, 82, 0, 17, null, null, 0, "y", "profile_post", 27, 2, false, 0, 0, 0, 0, 0, 82, 71, 138),
        Box("mobile", "profile", "profile_post", "posts_list", "container", 3, null, 3, null, null, 27, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "profile", "post_avatar", "profile_post", "content", 0, 2, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "profile", "post_content", "profile_post", "container", 12, 2, 2, null, null, 23, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "profile", "post_author", "post_content", "content", 0, 0, 8, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "profile", "post_more", "post_content", "content", 46, 0, null, null, 6, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "profile", "post_text", "post_content", "content", 0, 5, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "profile", "post_actions", "post_content", "content", 0, 12, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "profile", "profile_details_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "profile", "details_dialog", "profile_details_modal", "container", 8, 45, 8, null, null, 66, 0, null, null, null, null, null, 0, 0, 0, 0, 8, 45, 63, 110),
        Box("mobile", "profile", "details_title", "details_dialog", "content", 4, 4, 12, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 49, 51, 54),
        Box("mobile", "profile", "details_close", "details_dialog", "content", 46, 4, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 54, 49, 59, 54),
        Box("mobile", "profile", "details_body", "details_dialog", "container", 4, 12, 4, null, null, 30, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 57, 59, 86),
        Box("mobile", "profile", "detail_name_label", "details_body", "content", 0, 0, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 57, 59, 60),
        Box("mobile", "profile", "detail_name_value", "details_body", "content", 0, 4, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 61, 59, 64),
        Box("mobile", "profile", "detail_username_label", "details_body", "content", 0, 10, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 67, 59, 70),
        Box("mobile", "profile", "detail_username_value", "details_body", "content", 0, 14, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 71, 59, 74),
        Box("mobile", "profile", "detail_status_label", "details_body", "content", 0, 20, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 77, 59, 80),
        Box("mobile", "profile", "detail_status_value", "details_body", "content", 0, 24, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 81, 59, 84),
        Box("mobile", "profile", "details_edit_button", "details_dialog", "content", 4, 46, 4, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 91, 59, 98),
        Box("mobile", "profile", "avatar_editor_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "profile", "avatar_dialog", "avatar_editor_modal", "container", 10, 44, 10, null, null, 68, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 44, 61, 111),
        Box("mobile", "profile", "avatar_dialog_title", "avatar_dialog", "content", 4, 4, 12, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 48, 49, 53),
        Box("mobile", "profile", "avatar_dialog_close", "avatar_dialog", "content", 42, 4, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 52, 48, 57, 53),
        Box("mobile", "profile", "avatar_preview", "avatar_dialog", "content", 10, 12, null, null, 32, 32, 0, null, null, null, null, null, 0, 0, 0, 0, 20, 56, 51, 87),
        Box("mobile", "profile", "avatar_pick_button", "avatar_dialog", "content", 4, 46, 4, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 90, 57, 97),
        Box("mobile", "profile", "avatar_delete_button", "avatar_dialog", "content", 4, 55, 4, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 99, 57, 106),
        Box("mobile", "profile", "edit_post_sheet", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "profile", "edit_sheet_bar", "edit_post_sheet", "container", 3, 8, 3, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 68, 16),
        Box("mobile", "profile", "edit_sheet_close", "edit_sheet_bar", "content", 0, 0, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 10, 15),
        Box("mobile", "profile", "edit_sheet_title", "edit_sheet_bar", "content", 11, 1, 14, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 14, 9, 54, 14),
        Box("mobile", "profile", "edit_sheet_save", "edit_sheet_bar", "content", 54, 1, null, null, 12, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 9, 68, 15),
        Box("mobile", "profile", "edit_sheet_body", "edit_post_sheet", "content", 3, 20, 3, null, null, 60, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 20, 68, 79),
        Box("mobile", "profile", "edit_sheet_toolbar", "edit_post_sheet", "container", 3, 90, 3, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 90, 68, 101),
        Box("mobile", "profile", "edit_toolbar_media", "edit_sheet_toolbar", "content", 0, 2, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 92, 10, 99),
        Box("mobile", "profile", "edit_toolbar_emoji", "edit_sheet_toolbar", "content", 58, 2, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 61, 92, 68, 99),
        Box("mobile", "profile", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "profile", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "profile", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "profile", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "profile", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "profile", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "profile_username", "top_bar", null, "content", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "profile_username", "header", null, "container", 0, 18, 0, null, null, 62, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 18, 71, 79),
        Box("mobile", "profile_username", "profile_cover", "header", "decor", 3, 3, 3, null, null, 21, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 21, 68, 41),
        Box("mobile", "profile_username", "profile_info", "header", "container", 3, 15, 3, null, null, 45, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 33, 68, 77),
        Box("mobile", "profile_username", "profile_avatar", "profile_info", "content", 1, 0, null, null, 20, 20, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 33, 23, 52),
        Box("mobile", "profile_username", "profile_display_name", "profile_info", "content", 2, 22, null, null, 32, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 55, 36, 59),
        Box("mobile", "profile_username", "profile_username", "profile_info", "content", 36, 23, 3, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 39, 56, 65, 59),
    )

    private fun boxesChunk14(): List<Box> = listOf(
        Box("mobile", "profile_username", "profile_stats", "profile_info", "content", 2, 28, 3, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 61, 65, 65),
        Box("mobile", "profile_username", "profile_actions", "profile_info", "container", 2, 36, 16, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 69, 52, 76),
        Box("mobile", "profile_username", "write_button", "profile_actions", "content", 0, 0, null, null, 20, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 69, 24, 76),
        Box("mobile", "profile_username", "follow_button", "profile_actions", "content", 22, 0, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 27, 69, 34, 76),
        Box("mobile", "profile_username", "profile_details_button", "profile_info", "content", 57, 34, null, null, 8, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 67, 67, 74),
        Box("mobile", "profile_username", "posts_list", null, "container", 0, 82, 0, 17, null, null, 0, "y", "profile_post", 27, 2, false, 0, 0, 0, 0, 0, 82, 71, 138),
        Box("mobile", "profile_username", "profile_post", "posts_list", "container", 3, null, 3, null, null, 27, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "profile_username", "post_avatar", "profile_post", "content", 0, 2, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "profile_username", "post_content", "profile_post", "container", 12, 2, 2, null, null, 23, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "profile_username", "post_author", "post_content", "content", 0, 0, 8, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "profile_username", "post_more", "post_content", "content", 46, 0, null, null, 6, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "profile_username", "post_text", "post_content", "content", 0, 5, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "profile_username", "post_actions", "post_content", "content", 0, 12, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "profile_username", "profile_details_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "profile_username", "details_dialog", "profile_details_modal", "container", 8, 45, 8, null, null, 46, 0, null, null, null, null, null, 0, 0, 0, 0, 8, 45, 63, 90),
        Box("mobile", "profile_username", "details_title", "details_dialog", "content", 4, 4, 12, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 49, 51, 54),
        Box("mobile", "profile_username", "details_close", "details_dialog", "content", 46, 4, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 54, 49, 59, 54),
        Box("mobile", "profile_username", "details_body", "details_dialog", "container", 4, 12, 4, null, null, 30, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 57, 59, 86),
        Box("mobile", "profile_username", "detail_name_label", "details_body", "content", 0, 0, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 57, 59, 60),
        Box("mobile", "profile_username", "detail_name_value", "details_body", "content", 0, 4, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 61, 59, 64),
        Box("mobile", "profile_username", "detail_username_label", "details_body", "content", 0, 10, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 67, 59, 70),
        Box("mobile", "profile_username", "detail_username_value", "details_body", "content", 0, 14, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 71, 59, 74),
        Box("mobile", "profile_username", "detail_status_label", "details_body", "content", 0, 20, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 77, 59, 80),
        Box("mobile", "profile_username", "detail_status_value", "details_body", "content", 0, 24, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 81, 59, 84),
        Box("mobile", "profile_username", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "profile_username", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "profile_username", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "profile_username", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "profile_username", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "profile_username", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "register", "top_bar", null, "content", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "register", "auth_content", null, "container", 0, 17, 0, 6, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 17, 71, 149),
        Box("mobile", "register", "logo", "auth_content", "content", 4, 22, 4, null, null, 13, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 39, 67, 51),
        Box("mobile", "register", "auth_form", "auth_content", "container", 4, 44, 4, null, null, 56, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 61, 67, 116),
        Box("mobile", "register", "email_field", "auth_form", "content", 0, 0, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 61, 67, 69),
        Box("mobile", "register", "password_field", "auth_form", "content", 0, 12, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 73, 67, 81),
        Box("mobile", "register", "confirm_password_field", "auth_form", "content", 0, 24, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 85, 67, 93),
        Box("mobile", "register", "submit", "auth_form", "content", 0, 46, 0, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 107, 67, 116),
        Box("mobile", "register", "footer", "auth_content", "container", 4, 106, 4, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 123, 67, 126),
        Box("mobile", "register", "footer_prompt", "footer", "content", 7, 0, null, null, 28, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 11, 123, 38, 126),
        Box("mobile", "register", "footer_arrow", "footer", "content", 40, 0, null, null, 3, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 44, 123, 46, 126),
        Box("mobile", "register", "footer_action", "footer", "content", 46, 0, null, null, 8, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 50, 123, 57, 126),
        Box("mobile", "register", "busy_overlay", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "register", "busy_indicator", "busy_overlay", "content", 33, 75, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 33, 75, 38, 80),
        Box("mobile", "register", "error", null, "overlay", 4, 144, 4, 3, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 4, 144, 67, 152),
        Box("mobile", "register", "error_text", "error", "content", 2, 2, 2, 2, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 146, 65, 150),
        Box("mobile", "settings", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "settings", "status_bar_fill", "top_bar", "decor", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 4),
        Box("mobile", "settings", "menu_button", "top_bar", "content", 3, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "settings", "title", "top_bar", "content", 15, 8, 22, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 8, 49, 16),
        Box("mobile", "settings", "discard_button", "top_bar", "content", 50, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 50, 8, 58, 16),
        Box("mobile", "settings", "save_button", "top_bar", "content", 60, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 8, 68, 16),
        Box("mobile", "settings", "sections_strip", null, "container", 0, 17, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 17, 71, 24),
        Box("mobile", "settings", "sections_chips", "sections_strip", "container", 3, 0, 3, null, null, 7, 0, "x", "section_chip", 21, 0, false, 0, 0, 0, 0, 3, 17, 68, 23),
        Box("mobile", "settings", "section_chip", "sections_chips", "content", null, 0, null, 0, 21, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings", "section_chip_label", "section_chip", "content", 4, 2, 4, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings", "section_indicator", "sections_strip", "decor", 3, 6, null, null, 21, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 23, 23, 23),
        Box("mobile", "settings", "sections_divider", "sections_strip", "decor", 0, 7, 0, null, null, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 24, 71, 24),
        Box("mobile", "settings", "content", null, "container", 0, 25, 0, 17, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 25, 71, 138),
        Box("mobile", "settings", "avatar_section", "content", "container", 3, 3, 3, null, null, 30, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 28, 68, 57),
        Box("mobile", "settings", "avatar_section_title", "avatar_section", "content", 0, 0, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 28, 68, 33),
        Box("mobile", "settings", "avatar_row", "avatar_section", "container", 0, 9, 0, null, null, 21, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 37, 68, 57),
        Box("mobile", "settings", "avatar_image", "avatar_row", "content", 0, 0, null, null, 21, 21, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 37, 23, 57),
        Box("mobile", "settings", "avatar_actions", "avatar_row", "container", 27, 2, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 30, 39, 68, 55),
    )

    private fun boxesChunk15(): List<Box> = listOf(
        Box("mobile", "settings", "change_avatar_button", "avatar_actions", "content", 0, 0, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 30, 39, 68, 46),
        Box("mobile", "settings", "delete_avatar_button", "avatar_actions", "content", 0, 9, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 30, 48, 68, 55),
        Box("mobile", "settings", "profile_section", "content", "container", 3, 36, 3, null, null, 72, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 61, 68, 132),
        Box("mobile", "settings", "profile_section_title", "profile_section", "content", 0, 0, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 61, 68, 66),
        Box("mobile", "settings", "display_name_field", "profile_section", "container", 0, 9, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 70, 68, 81),
        Box("mobile", "settings", "display_name_label", "display_name_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 70, 68, 72),
        Box("mobile", "settings", "display_name_input", "display_name_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 73, 68, 81),
        Box("mobile", "settings", "username_field", "profile_section", "container", 0, 23, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 84, 68, 95),
        Box("mobile", "settings", "username_label", "username_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 84, 68, 86),
        Box("mobile", "settings", "username_input", "username_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 87, 68, 95),
        Box("mobile", "settings", "birth_date_field", "profile_section", "container", 0, 37, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 98, 68, 109),
        Box("mobile", "settings", "birth_date_label", "birth_date_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 98, 68, 100),
        Box("mobile", "settings", "birth_date_input", "birth_date_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 101, 68, 109),
        Box("mobile", "settings", "status_field", "profile_section", "container", 0, 51, 0, null, null, 21, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 112, 68, 132),
        Box("mobile", "settings", "status_label", "status_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 112, 68, 114),
        Box("mobile", "settings", "status_input", "status_field", "content", 0, 3, 0, null, null, 18, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 115, 68, 132),
        Box("mobile", "settings", "settings_confirm_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "settings", "confirm_card", "settings_confirm_modal", "container", 6, 45, 6, null, null, 66, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 45, 65, 110),
        Box("mobile", "settings", "confirm_icon", "confirm_card", "content", 25, 6, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 31, 51, 39, 59),
        Box("mobile", "settings", "confirm_title", "confirm_card", "content", 6, 18, 6, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 63, 59, 67),
        Box("mobile", "settings", "confirm_body", "confirm_card", "content", 6, 26, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 71, 59, 74),
        Box("mobile", "settings", "confirm_error", "confirm_card", "content", 6, 33, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 78, 59, 81),
        Box("mobile", "settings", "confirm_button", "confirm_card", "content", 6, 41, 6, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 86, 59, 94),
        Box("mobile", "settings", "confirm_cancel_button", "confirm_card", "content", 6, 53, 6, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 98, 59, 105),
        Box("mobile", "settings", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "settings", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "settings", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "settings", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "settings", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "settings", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "settings_account", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "settings_account", "status_bar_fill", "top_bar", "decor", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 4),
        Box("mobile", "settings_account", "menu_button", "top_bar", "content", 3, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "settings_account", "title", "top_bar", "content", 15, 8, 22, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 8, 49, 16),
        Box("mobile", "settings_account", "discard_button", "top_bar", "content", 50, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 50, 8, 58, 16),
        Box("mobile", "settings_account", "save_button", "top_bar", "content", 60, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 8, 68, 16),
        Box("mobile", "settings_account", "sections_strip", null, "container", 0, 17, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 17, 71, 24),
        Box("mobile", "settings_account", "sections_chips", "sections_strip", "container", 3, 0, 3, null, null, 7, 0, "x", "section_chip", 21, 0, false, 0, 0, 0, 0, 3, 17, 68, 23),
        Box("mobile", "settings_account", "section_chip", "sections_chips", "content", null, 0, null, 0, 21, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_account", "section_chip_label", "section_chip", "content", 4, 2, 4, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_account", "section_indicator", "sections_strip", "decor", 3, 6, null, null, 21, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 23, 23, 23),
        Box("mobile", "settings_account", "sections_divider", "sections_strip", "decor", 0, 7, 0, null, null, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 24, 71, 24),
        Box("mobile", "settings_account", "content", null, "container", 0, 25, 0, 17, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 25, 71, 138),
        Box("mobile", "settings_account", "avatar_section", "content", "container", 3, 3, 3, null, null, 30, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 28, 68, 57),
        Box("mobile", "settings_account", "avatar_section_title", "avatar_section", "content", 0, 0, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 28, 68, 33),
        Box("mobile", "settings_account", "avatar_row", "avatar_section", "container", 0, 9, 0, null, null, 21, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 37, 68, 57),
        Box("mobile", "settings_account", "avatar_image", "avatar_row", "content", 0, 0, null, null, 21, 21, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 37, 23, 57),
        Box("mobile", "settings_account", "avatar_actions", "avatar_row", "container", 27, 2, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 30, 39, 68, 55),
        Box("mobile", "settings_account", "change_avatar_button", "avatar_actions", "content", 0, 0, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 30, 39, 68, 46),
        Box("mobile", "settings_account", "delete_avatar_button", "avatar_actions", "content", 0, 9, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 30, 48, 68, 55),
        Box("mobile", "settings_account", "profile_section", "content", "container", 3, 36, 3, null, null, 72, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 61, 68, 132),
        Box("mobile", "settings_account", "profile_section_title", "profile_section", "content", 0, 0, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 61, 68, 66),
        Box("mobile", "settings_account", "display_name_field", "profile_section", "container", 0, 9, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 70, 68, 81),
        Box("mobile", "settings_account", "display_name_label", "display_name_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 70, 68, 72),
        Box("mobile", "settings_account", "display_name_input", "display_name_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 73, 68, 81),
        Box("mobile", "settings_account", "username_field", "profile_section", "container", 0, 23, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 84, 68, 95),
        Box("mobile", "settings_account", "username_label", "username_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 84, 68, 86),
        Box("mobile", "settings_account", "username_input", "username_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 87, 68, 95),
        Box("mobile", "settings_account", "birth_date_field", "profile_section", "container", 0, 37, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 98, 68, 109),
        Box("mobile", "settings_account", "birth_date_label", "birth_date_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 98, 68, 100),
        Box("mobile", "settings_account", "birth_date_input", "birth_date_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 101, 68, 109),
        Box("mobile", "settings_account", "status_field", "profile_section", "container", 0, 51, 0, null, null, 21, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 112, 68, 132),
        Box("mobile", "settings_account", "status_label", "status_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 112, 68, 114),
        Box("mobile", "settings_account", "status_input", "status_field", "content", 0, 3, 0, null, null, 18, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 115, 68, 132),
    )

    private fun boxesChunk16(): List<Box> = listOf(
        Box("mobile", "settings_account", "settings_confirm_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "settings_account", "confirm_card", "settings_confirm_modal", "container", 6, 45, 6, null, null, 66, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 45, 65, 110),
        Box("mobile", "settings_account", "confirm_icon", "confirm_card", "content", 25, 6, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 31, 51, 39, 59),
        Box("mobile", "settings_account", "confirm_title", "confirm_card", "content", 6, 18, 6, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 63, 59, 67),
        Box("mobile", "settings_account", "confirm_body", "confirm_card", "content", 6, 26, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 71, 59, 74),
        Box("mobile", "settings_account", "confirm_error", "confirm_card", "content", 6, 33, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 78, 59, 81),
        Box("mobile", "settings_account", "confirm_button", "confirm_card", "content", 6, 41, 6, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 86, 59, 94),
        Box("mobile", "settings_account", "confirm_cancel_button", "confirm_card", "content", 6, 53, 6, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 98, 59, 105),
        Box("mobile", "settings_account", "avatar_delete_alert", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "settings_account", "avatar_delete_dialog", "avatar_delete_alert", "container", 9, 58, 9, null, null, 32, 0, null, null, null, null, null, 0, 0, 0, 0, 9, 58, 62, 89),
        Box("mobile", "settings_account", "avatar_delete_title", "avatar_delete_dialog", "content", 3, 3, 3, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 61, 59, 64),
        Box("mobile", "settings_account", "avatar_delete_message", "avatar_delete_dialog", "content", 3, 8, 3, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 66, 59, 71),
        Box("mobile", "settings_account", "avatar_delete_cancel", "avatar_delete_dialog", "content", 3, 21, 29, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 79, 33, 86),
        Box("mobile", "settings_account", "avatar_delete_confirm", "avatar_delete_dialog", "content", 27, 21, 3, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 36, 79, 59, 86),
        Box("mobile", "settings_account", "logout_confirm_alert", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "settings_account", "logout_alert_dialog", "logout_confirm_alert", "container", 9, 58, 9, null, null, 32, 0, null, null, null, null, null, 0, 0, 0, 0, 9, 58, 62, 89),
        Box("mobile", "settings_account", "logout_alert_title", "logout_alert_dialog", "content", 3, 3, 3, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 61, 59, 64),
        Box("mobile", "settings_account", "logout_alert_message", "logout_alert_dialog", "content", 3, 8, 3, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 66, 59, 71),
        Box("mobile", "settings_account", "logout_alert_cancel", "logout_alert_dialog", "content", 3, 21, 29, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 79, 33, 86),
        Box("mobile", "settings_account", "logout_alert_confirm", "logout_alert_dialog", "content", 27, 21, 3, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 36, 79, 59, 86),
        Box("mobile", "settings_account", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "settings_account", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "settings_account", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "settings_account", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "settings_account", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "settings_account", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "settings_customization", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "settings_customization", "status_bar_fill", "top_bar", "decor", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 4),
        Box("mobile", "settings_customization", "menu_button", "top_bar", "content", 3, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "settings_customization", "title", "top_bar", "content", 15, 8, 22, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 8, 49, 16),
        Box("mobile", "settings_customization", "discard_button", "top_bar", "content", 50, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 50, 8, 58, 16),
        Box("mobile", "settings_customization", "save_button", "top_bar", "content", 60, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 8, 68, 16),
        Box("mobile", "settings_customization", "sections_strip", null, "container", 0, 17, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 17, 71, 24),
        Box("mobile", "settings_customization", "sections_chips", "sections_strip", "container", 3, 0, 3, null, null, 7, 0, "x", "section_chip", 21, 0, false, 0, 0, 0, 0, 3, 17, 68, 23),
        Box("mobile", "settings_customization", "section_chip", "sections_chips", "content", null, 0, null, 0, 21, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_customization", "section_chip_label", "section_chip", "content", 4, 2, 4, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_customization", "section_indicator", "sections_strip", "decor", 3, 6, null, null, 21, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 23, 23, 23),
        Box("mobile", "settings_customization", "sections_divider", "sections_strip", "decor", 0, 7, 0, null, null, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 24, 71, 24),
        Box("mobile", "settings_customization", "content", null, "container", 0, 25, 0, 17, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 25, 71, 138),
        Box("mobile", "settings_customization", "theme_section", "content", "container", 3, 3, 3, null, null, 69, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 28, 68, 96),
        Box("mobile", "settings_customization", "theme_section_title", "theme_section", "content", 0, 0, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 28, 68, 36),
        Box("mobile", "settings_customization", "theme_options", "theme_section", "container", 0, 15, 0, null, null, 54, 0, "y", "theme_option_card", 16, 3, false, 0, 0, 0, 0, 3, 43, 68, 96),
        Box("mobile", "settings_customization", "theme_option_card", "theme_options", "container", 0, null, 0, null, null, 16, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_customization", "theme_preview", "theme_option_card", "content", 3, 3, null, null, 15, 10, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_customization", "theme_preview_sidebar", "theme_preview", "decor", 0, 0, null, 0, 5, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_customization", "theme_card_info", "theme_option_card", "container", 24, 3, 13, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_customization", "theme_card_title", "theme_card_info", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_customization", "theme_card_description", "theme_card_info", "content", 0, 4, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_customization", "theme_check", "theme_option_card", "content", 59, 6, null, null, 4, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_customization", "settings_confirm_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "settings_customization", "confirm_card", "settings_confirm_modal", "container", 6, 45, 6, null, null, 66, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 45, 65, 110),
        Box("mobile", "settings_customization", "confirm_icon", "confirm_card", "content", 25, 6, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 31, 51, 39, 59),
        Box("mobile", "settings_customization", "confirm_title", "confirm_card", "content", 6, 18, 6, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 63, 59, 67),
        Box("mobile", "settings_customization", "confirm_body", "confirm_card", "content", 6, 26, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 71, 59, 74),
        Box("mobile", "settings_customization", "confirm_error", "confirm_card", "content", 6, 33, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 78, 59, 81),
        Box("mobile", "settings_customization", "confirm_button", "confirm_card", "content", 6, 41, 6, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 86, 59, 94),
        Box("mobile", "settings_customization", "confirm_cancel_button", "confirm_card", "content", 6, 53, 6, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 98, 59, 105),
        Box("mobile", "settings_customization", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "settings_customization", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "settings_customization", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "settings_customization", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "settings_customization", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "settings_customization", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "settings_feed", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
    )

    private fun boxesChunk17(): List<Box> = listOf(
        Box("mobile", "settings_feed", "status_bar_fill", "top_bar", "decor", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 4),
        Box("mobile", "settings_feed", "menu_button", "top_bar", "content", 3, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "settings_feed", "title", "top_bar", "content", 15, 8, 22, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 8, 49, 16),
        Box("mobile", "settings_feed", "discard_button", "top_bar", "content", 50, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 50, 8, 58, 16),
        Box("mobile", "settings_feed", "save_button", "top_bar", "content", 60, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 8, 68, 16),
        Box("mobile", "settings_feed", "sections_strip", null, "container", 0, 17, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 17, 71, 24),
        Box("mobile", "settings_feed", "sections_chips", "sections_strip", "container", 3, 0, 3, null, null, 7, 0, "x", "section_chip", 21, 0, false, 0, 0, 0, 0, 3, 17, 68, 23),
        Box("mobile", "settings_feed", "section_chip", "sections_chips", "content", null, 0, null, 0, 21, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_feed", "section_chip_label", "section_chip", "content", 4, 2, 4, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_feed", "section_indicator", "sections_strip", "decor", 3, 6, null, null, 21, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 23, 23, 23),
        Box("mobile", "settings_feed", "sections_divider", "sections_strip", "decor", 0, 7, 0, null, null, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 24, 71, 24),
        Box("mobile", "settings_feed", "content", null, "container", 0, 25, 0, 17, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 25, 71, 138),
        Box("mobile", "settings_feed", "recommendations_section", "content", "container", 3, 3, 3, null, null, 63, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 28, 68, 90),
        Box("mobile", "settings_feed", "recommendations_title", "recommendations_section", "content", 0, 0, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 28, 68, 33),
        Box("mobile", "settings_feed", "freshness_field", "recommendations_section", "container", 0, 9, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 37, 68, 48),
        Box("mobile", "settings_feed", "freshness_label", "freshness_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 37, 68, 39),
        Box("mobile", "settings_feed", "freshness_select", "freshness_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 40, 68, 48),
        Box("mobile", "settings_feed", "exploration_field", "recommendations_section", "container", 0, 23, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 51, 68, 62),
        Box("mobile", "settings_feed", "exploration_label", "exploration_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 51, 68, 53),
        Box("mobile", "settings_feed", "exploration_select", "exploration_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 54, 68, 62),
        Box("mobile", "settings_feed", "author_diversity_field", "recommendations_section", "container", 0, 37, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 65, 68, 76),
        Box("mobile", "settings_feed", "author_diversity_label", "author_diversity_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 65, 68, 67),
        Box("mobile", "settings_feed", "author_diversity_select", "author_diversity_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 68, 68, 76),
        Box("mobile", "settings_feed", "seen_posts_field", "recommendations_section", "container", 0, 51, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 79, 68, 90),
        Box("mobile", "settings_feed", "seen_posts_label", "seen_posts_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 79, 68, 81),
        Box("mobile", "settings_feed", "seen_posts_select", "seen_posts_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 82, 68, 90),
        Box("mobile", "settings_feed", "content_section", "content", "container", 3, 69, 3, null, null, 41, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 94, 68, 134),
        Box("mobile", "settings_feed", "content_section_title", "content_section", "content", 0, 0, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 94, 68, 99),
        Box("mobile", "settings_feed", "reposts_card", "content_section", "container", 0, 9, 0, null, null, 15, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 103, 68, 117),
        Box("mobile", "settings_feed", "reposts_info", "reposts_card", "container", 4, 2, 17, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 105, 51, 114),
        Box("mobile", "settings_feed", "reposts_title", "reposts_info", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 105, 51, 107),
        Box("mobile", "settings_feed", "reposts_description", "reposts_info", "content", 0, 4, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 109, 51, 114),
        Box("mobile", "settings_feed", "reposts_switch", "reposts_card", "content", 52, 4, null, null, 10, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 55, 107, 64, 112),
        Box("mobile", "settings_feed", "community_posts_card", "content_section", "container", 0, 26, 0, null, null, 15, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 120, 68, 134),
        Box("mobile", "settings_feed", "community_posts_info", "community_posts_card", "container", 4, 2, 17, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 122, 51, 131),
        Box("mobile", "settings_feed", "community_posts_title", "community_posts_info", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 122, 51, 124),
        Box("mobile", "settings_feed", "community_posts_description", "community_posts_info", "content", 0, 4, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 126, 51, 131),
        Box("mobile", "settings_feed", "community_posts_switch", "community_posts_card", "content", 52, 4, null, null, 10, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 55, 124, 64, 129),
        Box("mobile", "settings_feed", "select_sheet_overlay", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "settings_feed", "select_sheet_card", "select_sheet_overlay", "container", 6, 54, 6, null, null, 47, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 54, 65, 100),
        Box("mobile", "settings_feed", "select_sheet_title", "select_sheet_card", "content", 4, 1, 4, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 55, 61, 59),
        Box("mobile", "settings_feed", "select_sheet_options", "select_sheet_card", "container", 3, 7, 3, null, null, 39, 0, "y", "select_option_row", 9, 1, false, 0, 0, 0, 0, 9, 61, 62, 99),
        Box("mobile", "settings_feed", "select_option_row", "select_sheet_options", "container", 0, null, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_feed", "select_option_label", "select_option_row", "content", 1, 2, 8, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_feed", "select_option_check", "select_option_row", "content", 48, 2, null, null, 4, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_feed", "feed_hidden_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "settings_feed", "feed_hidden_card", "feed_hidden_modal", "container", 6, 31, 6, null, null, 94, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 31, 65, 124),
        Box("mobile", "settings_feed", "feed_hidden_header", "feed_hidden_card", "container", 6, 6, 6, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 37, 59, 43),
        Box("mobile", "settings_feed", "feed_hidden_title", "feed_hidden_header", "content", 0, 1, 10, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 38, 49, 42),
        Box("mobile", "settings_feed", "feed_hidden_close", "feed_hidden_header", "content", 41, 0, null, null, 7, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 53, 37, 59, 43),
        Box("mobile", "settings_feed", "feed_hidden_body", "feed_hidden_card", "content", 6, 16, 6, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 47, 59, 52),
        Box("mobile", "settings_feed", "feed_hidden_error", "feed_hidden_card", "content", 6, 25, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 56, 59, 59),
        Box("mobile", "settings_feed", "feed_hidden_list", "feed_hidden_card", "container", 6, 32, 6, null, null, 56, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 63, 59, 118),
        Box("mobile", "settings_feed", "hidden_authors_label", "feed_hidden_list", "content", 0, 0, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 63, 59, 66),
        Box("mobile", "settings_feed", "hidden_authors_list", "feed_hidden_list", "container", 0, 5, 0, null, null, 22, 0, "y", "hidden_author_row", 11, 0, false, 0, 0, 0, 0, 12, 68, 59, 89),
        Box("mobile", "settings_feed", "hidden_author_row", "hidden_authors_list", "container", 0, null, 0, null, null, 11, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_feed", "hidden_author_copy", "hidden_author_row", "container", 0, 1, 20, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_feed", "hidden_author_name", "hidden_author_copy", "content", 0, 0, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_feed", "hidden_author_handle", "hidden_author_copy", "content", 0, 5, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_feed", "hidden_author_action", "hidden_author_row", "content", 30, 2, null, null, 18, 7, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_feed", "hidden_communities_label", "feed_hidden_list", "content", 0, 29, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 92, 59, 95),
        Box("mobile", "settings_feed", "hidden_communities_list", "feed_hidden_list", "container", 0, 34, 0, null, null, 22, 0, "y", "hidden_community_row", 11, 0, false, 0, 0, 0, 0, 12, 97, 59, 118),
        Box("mobile", "settings_feed", "hidden_community_row", "hidden_communities_list", "container", 0, null, 0, null, null, 11, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_feed", "hidden_community_copy", "hidden_community_row", "container", 0, 1, 20, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
    )

    private fun boxesChunk18(): List<Box> = listOf(
        Box("mobile", "settings_feed", "hidden_community_name", "hidden_community_copy", "content", 0, 0, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_feed", "hidden_community_slug", "hidden_community_copy", "content", 0, 5, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_feed", "hidden_community_action", "hidden_community_row", "content", 30, 2, null, null, 18, 7, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_feed", "settings_confirm_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "settings_feed", "confirm_card", "settings_confirm_modal", "container", 6, 45, 6, null, null, 66, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 45, 65, 110),
        Box("mobile", "settings_feed", "confirm_icon", "confirm_card", "content", 25, 6, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 31, 51, 39, 59),
        Box("mobile", "settings_feed", "confirm_title", "confirm_card", "content", 6, 18, 6, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 63, 59, 67),
        Box("mobile", "settings_feed", "confirm_body", "confirm_card", "content", 6, 26, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 71, 59, 74),
        Box("mobile", "settings_feed", "confirm_error", "confirm_card", "content", 6, 33, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 78, 59, 81),
        Box("mobile", "settings_feed", "confirm_button", "confirm_card", "content", 6, 41, 6, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 86, 59, 94),
        Box("mobile", "settings_feed", "confirm_cancel_button", "confirm_card", "content", 6, 53, 6, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 98, 59, 105),
        Box("mobile", "settings_feed", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "settings_feed", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "settings_feed", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "settings_feed", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "settings_feed", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "settings_feed", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "settings_notifications", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "settings_notifications", "status_bar_fill", "top_bar", "decor", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 4),
        Box("mobile", "settings_notifications", "menu_button", "top_bar", "content", 3, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "settings_notifications", "title", "top_bar", "content", 15, 8, 22, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 8, 49, 16),
        Box("mobile", "settings_notifications", "discard_button", "top_bar", "content", 50, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 50, 8, 58, 16),
        Box("mobile", "settings_notifications", "save_button", "top_bar", "content", 60, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 8, 68, 16),
        Box("mobile", "settings_notifications", "sections_strip", null, "container", 0, 17, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 17, 71, 24),
        Box("mobile", "settings_notifications", "sections_chips", "sections_strip", "container", 3, 0, 3, null, null, 7, 0, "x", "section_chip", 21, 0, false, 0, 0, 0, 0, 3, 17, 68, 23),
        Box("mobile", "settings_notifications", "section_chip", "sections_chips", "content", null, 0, null, 0, 21, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_notifications", "section_chip_label", "section_chip", "content", 4, 2, 4, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_notifications", "section_indicator", "sections_strip", "decor", 3, 6, null, null, 21, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 23, 23, 23),
        Box("mobile", "settings_notifications", "sections_divider", "sections_strip", "decor", 0, 7, 0, null, null, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 24, 71, 24),
        Box("mobile", "settings_notifications", "content", null, "container", 0, 25, 0, 17, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 25, 71, 138),
        Box("mobile", "settings_notifications", "channels_section", "content", "container", 3, 3, 3, null, null, 58, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 28, 68, 85),
        Box("mobile", "settings_notifications", "channels_title", "channels_section", "content", 0, 0, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 28, 68, 33),
        Box("mobile", "settings_notifications", "push_notifications_card", "channels_section", "container", 0, 9, 0, null, null, 15, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 37, 68, 51),
        Box("mobile", "settings_notifications", "push_notifications_info", "push_notifications_card", "container", 4, 2, 17, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 39, 51, 48),
        Box("mobile", "settings_notifications", "push_notifications_title", "push_notifications_info", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 39, 51, 41),
        Box("mobile", "settings_notifications", "push_notifications_description", "push_notifications_info", "content", 0, 4, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 43, 51, 48),
        Box("mobile", "settings_notifications", "push_notifications_switch", "push_notifications_card", "content", 52, 4, null, null, 10, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 55, 41, 64, 46),
        Box("mobile", "settings_notifications", "email_notifications_card", "channels_section", "container", 0, 26, 0, null, null, 15, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 54, 68, 68),
        Box("mobile", "settings_notifications", "email_notifications_info", "email_notifications_card", "container", 4, 2, 17, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 56, 51, 65),
        Box("mobile", "settings_notifications", "email_notifications_title", "email_notifications_info", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 56, 51, 58),
        Box("mobile", "settings_notifications", "email_notifications_description", "email_notifications_info", "content", 0, 4, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 60, 51, 65),
        Box("mobile", "settings_notifications", "email_notifications_switch", "email_notifications_card", "content", 52, 4, null, null, 10, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 55, 58, 64, 63),
        Box("mobile", "settings_notifications", "message_text_card", "channels_section", "container", 0, 43, 0, null, null, 15, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 71, 68, 85),
        Box("mobile", "settings_notifications", "message_text_info", "message_text_card", "container", 4, 2, 17, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 73, 51, 82),
        Box("mobile", "settings_notifications", "message_text_title", "message_text_info", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 73, 51, 75),
        Box("mobile", "settings_notifications", "message_text_description", "message_text_info", "content", 0, 4, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 77, 51, 82),
        Box("mobile", "settings_notifications", "message_text_switch", "message_text_card", "content", 52, 4, null, null, 10, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 55, 75, 64, 80),
        Box("mobile", "settings_notifications", "quiet_section", "content", "container", 3, 64, 3, null, null, 45, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 89, 68, 133),
        Box("mobile", "settings_notifications", "quiet_section_title", "quiet_section", "content", 0, 0, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 89, 68, 94),
        Box("mobile", "settings_notifications", "quiet_card", "quiet_section", "container", 0, 9, 0, null, null, 15, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 98, 68, 112),
        Box("mobile", "settings_notifications", "quiet_toggle_row", "quiet_card", "container", 3, 2, 3, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 100, 65, 109),
        Box("mobile", "settings_notifications", "quiet_toggle_info", "quiet_toggle_row", "container", 0, 0, 14, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 100, 51, 109),
        Box("mobile", "settings_notifications", "quiet_toggle_title", "quiet_toggle_info", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 100, 51, 102),
        Box("mobile", "settings_notifications", "quiet_toggle_description", "quiet_toggle_info", "content", 0, 4, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 104, 51, 109),
        Box("mobile", "settings_notifications", "quiet_toggle_switch", "quiet_toggle_row", "content", 50, 2, null, null, 10, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 56, 102, 65, 107),
        Box("mobile", "settings_notifications", "quiet_expand", "quiet_section", "container", 0, 24, 0, null, null, 21, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 113, 68, 133),
        Box("mobile", "settings_notifications", "quiet_time_row", "quiet_expand", "container", 0, 0, 0, null, null, 11, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 113, 68, 123),
        Box("mobile", "settings_notifications", "quiet_from_field", "quiet_time_row", "container", 0, 0, 34, null, null, 11, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 113, 34, 123),
        Box("mobile", "settings_notifications", "quiet_from_label", "quiet_from_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 113, 34, 115),
        Box("mobile", "settings_notifications", "quiet_from_input", "quiet_from_field", "content", 0, 3, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 116, 34, 123),
        Box("mobile", "settings_notifications", "quiet_to_field", "quiet_time_row", "container", 35, 0, 0, null, null, 11, 0, null, null, null, null, null, 0, 0, 0, 0, 38, 113, 68, 123),
        Box("mobile", "settings_notifications", "quiet_to_label", "quiet_to_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 38, 113, 68, 115),
        Box("mobile", "settings_notifications", "quiet_to_input", "quiet_to_field", "content", 0, 3, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 38, 116, 68, 123),
        Box("mobile", "settings_notifications", "quiet_important_row", "quiet_expand", "container", 0, 13, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 126, 68, 133),
    )

    private fun boxesChunk19(): List<Box> = listOf(
        Box("mobile", "settings_notifications", "quiet_important_checkbox", "quiet_important_row", "content", 0, 0, null, null, 4, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 126, 6, 129),
        Box("mobile", "settings_notifications", "quiet_important_label", "quiet_important_row", "content", 8, 0, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 11, 126, 68, 133),
        Box("mobile", "settings_notifications", "settings_confirm_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "settings_notifications", "confirm_card", "settings_confirm_modal", "container", 6, 45, 6, null, null, 66, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 45, 65, 110),
        Box("mobile", "settings_notifications", "confirm_icon", "confirm_card", "content", 25, 6, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 31, 51, 39, 59),
        Box("mobile", "settings_notifications", "confirm_title", "confirm_card", "content", 6, 18, 6, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 63, 59, 67),
        Box("mobile", "settings_notifications", "confirm_body", "confirm_card", "content", 6, 26, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 71, 59, 74),
        Box("mobile", "settings_notifications", "confirm_error", "confirm_card", "content", 6, 33, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 78, 59, 81),
        Box("mobile", "settings_notifications", "confirm_button", "confirm_card", "content", 6, 41, 6, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 86, 59, 94),
        Box("mobile", "settings_notifications", "confirm_cancel_button", "confirm_card", "content", 6, 53, 6, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 98, 59, 105),
        Box("mobile", "settings_notifications", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "settings_notifications", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "settings_notifications", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "settings_notifications", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "settings_notifications", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "settings_notifications", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "settings_privacy", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "settings_privacy", "status_bar_fill", "top_bar", "decor", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 4),
        Box("mobile", "settings_privacy", "menu_button", "top_bar", "content", 3, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "settings_privacy", "title", "top_bar", "content", 15, 8, 22, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 8, 49, 16),
        Box("mobile", "settings_privacy", "discard_button", "top_bar", "content", 50, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 50, 8, 58, 16),
        Box("mobile", "settings_privacy", "save_button", "top_bar", "content", 60, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 8, 68, 16),
        Box("mobile", "settings_privacy", "sections_strip", null, "container", 0, 17, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 17, 71, 24),
        Box("mobile", "settings_privacy", "sections_chips", "sections_strip", "container", 3, 0, 3, null, null, 7, 0, "x", "section_chip", 21, 0, false, 0, 0, 0, 0, 3, 17, 68, 23),
        Box("mobile", "settings_privacy", "section_chip", "sections_chips", "content", null, 0, null, 0, 21, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_privacy", "section_chip_label", "section_chip", "content", 4, 2, 4, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_privacy", "section_indicator", "sections_strip", "decor", 3, 6, null, null, 21, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 23, 23, 23),
        Box("mobile", "settings_privacy", "sections_divider", "sections_strip", "decor", 0, 7, 0, null, null, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 24, 71, 24),
        Box("mobile", "settings_privacy", "content", null, "container", 0, 25, 0, 17, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 25, 71, 138),
        Box("mobile", "settings_privacy", "profile_visibility_section", "content", "container", 3, 3, 3, null, null, 75, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 28, 68, 102),
        Box("mobile", "settings_privacy", "profile_visibility_title", "profile_visibility_section", "content", 0, 0, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 28, 68, 31),
        Box("mobile", "settings_privacy", "friends_visibility_field", "profile_visibility_section", "container", 0, 7, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 35, 68, 46),
        Box("mobile", "settings_privacy", "friends_visibility_label", "friends_visibility_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 35, 68, 37),
        Box("mobile", "settings_privacy", "friends_visibility_select", "friends_visibility_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 38, 68, 46),
        Box("mobile", "settings_privacy", "subscriptions_visibility_field", "profile_visibility_section", "container", 0, 21, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 49, 68, 60),
        Box("mobile", "settings_privacy", "subscriptions_visibility_label", "subscriptions_visibility_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 49, 68, 51),
        Box("mobile", "settings_privacy", "subscriptions_visibility_select", "subscriptions_visibility_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 52, 68, 60),
        Box("mobile", "settings_privacy", "posts_visibility_field", "profile_visibility_section", "container", 0, 35, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 63, 68, 74),
        Box("mobile", "settings_privacy", "posts_visibility_label", "posts_visibility_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 63, 68, 65),
        Box("mobile", "settings_privacy", "posts_visibility_select", "posts_visibility_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 66, 68, 74),
        Box("mobile", "settings_privacy", "likes_visibility_field", "profile_visibility_section", "container", 0, 49, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 77, 68, 88),
        Box("mobile", "settings_privacy", "likes_visibility_label", "likes_visibility_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 77, 68, 79),
        Box("mobile", "settings_privacy", "likes_visibility_select", "likes_visibility_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 80, 68, 88),
        Box("mobile", "settings_privacy", "reposts_visibility_field", "profile_visibility_section", "container", 0, 63, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 91, 68, 102),
        Box("mobile", "settings_privacy", "reposts_visibility_label", "reposts_visibility_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 91, 68, 93),
        Box("mobile", "settings_privacy", "reposts_visibility_select", "reposts_visibility_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 94, 68, 102),
        Box("mobile", "settings_privacy", "interaction_section", "content", "container", 3, 80, 3, null, null, 33, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 105, 68, 137),
        Box("mobile", "settings_privacy", "interaction_title", "interaction_section", "content", 0, 0, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 105, 68, 108),
        Box("mobile", "settings_privacy", "messages_from_field", "interaction_section", "container", 0, 7, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 112, 68, 123),
        Box("mobile", "settings_privacy", "messages_from_label", "messages_from_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 112, 68, 114),
        Box("mobile", "settings_privacy", "messages_from_select", "messages_from_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 115, 68, 123),
        Box("mobile", "settings_privacy", "comments_from_field", "interaction_section", "container", 0, 21, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 126, 68, 137),
        Box("mobile", "settings_privacy", "comments_from_label", "comments_from_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 126, 68, 128),
        Box("mobile", "settings_privacy", "comments_from_select", "comments_from_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 129, 68, 137),
        Box("mobile", "settings_privacy", "select_sheet_overlay", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "settings_privacy", "select_sheet_card", "select_sheet_overlay", "container", 6, 54, 6, null, null, 47, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 54, 65, 100),
        Box("mobile", "settings_privacy", "select_sheet_title", "select_sheet_card", "content", 4, 1, 4, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 55, 61, 59),
        Box("mobile", "settings_privacy", "select_sheet_options", "select_sheet_card", "container", 3, 7, 3, null, null, 39, 0, "y", "select_option_row", 9, 1, false, 0, 0, 0, 0, 9, 61, 62, 99),
        Box("mobile", "settings_privacy", "select_option_row", "select_sheet_options", "container", 0, null, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_privacy", "select_option_label", "select_option_row", "content", 1, 2, 8, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_privacy", "select_option_check", "select_option_row", "content", 48, 2, null, null, 4, 5, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_privacy", "blocklist_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "settings_privacy", "blocklist_card", "blocklist_modal", "container", 6, 33, 6, null, null, 90, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 33, 65, 122),
        Box("mobile", "settings_privacy", "blocklist_header", "blocklist_card", "container", 6, 6, 6, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 39, 59, 45),
    )

    private fun boxesChunk20(): List<Box> = listOf(
        Box("mobile", "settings_privacy", "blocklist_title", "blocklist_header", "content", 0, 1, 10, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 40, 49, 44),
        Box("mobile", "settings_privacy", "blocklist_close", "blocklist_header", "content", 41, 0, null, null, 7, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 53, 39, 59, 45),
        Box("mobile", "settings_privacy", "blocklist_body", "blocklist_card", "content", 6, 16, 6, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 49, 59, 54),
        Box("mobile", "settings_privacy", "blocklist_add_row", "blocklist_card", "container", 6, 25, 6, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 58, 59, 66),
        Box("mobile", "settings_privacy", "blocklist_input", "blocklist_add_row", "content", 0, 0, 17, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 58, 42, 66),
        Box("mobile", "settings_privacy", "blocklist_add_button", "blocklist_add_row", "content", 33, 0, null, null, 15, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 45, 58, 59, 66),
        Box("mobile", "settings_privacy", "blocklist_error", "blocklist_card", "content", 6, 37, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 70, 59, 73),
        Box("mobile", "settings_privacy", "blocklist_list", "blocklist_card", "container", 6, 44, 6, null, null, 40, 0, "y", "blocklist_row", 12, 0, false, 0, 0, 0, 0, 12, 77, 59, 116),
        Box("mobile", "settings_privacy", "blocklist_row", "blocklist_list", "container", 0, null, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_privacy", "blocklist_row_copy", "blocklist_row", "container", 0, 1, 21, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_privacy", "blocklist_row_title", "blocklist_row_copy", "content", 0, 0, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_privacy", "blocklist_row_handle", "blocklist_row_copy", "content", 0, 5, 0, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_privacy", "blocklist_unblock_button", "blocklist_row", "content", 30, 2, null, null, 18, 8, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_privacy", "settings_confirm_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "settings_privacy", "confirm_card", "settings_confirm_modal", "container", 6, 45, 6, null, null, 66, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 45, 65, 110),
        Box("mobile", "settings_privacy", "confirm_icon", "confirm_card", "content", 25, 6, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 31, 51, 39, 59),
        Box("mobile", "settings_privacy", "confirm_title", "confirm_card", "content", 6, 18, 6, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 63, 59, 67),
        Box("mobile", "settings_privacy", "confirm_body", "confirm_card", "content", 6, 26, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 71, 59, 74),
        Box("mobile", "settings_privacy", "confirm_error", "confirm_card", "content", 6, 33, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 78, 59, 81),
        Box("mobile", "settings_privacy", "confirm_button", "confirm_card", "content", 6, 41, 6, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 86, 59, 94),
        Box("mobile", "settings_privacy", "confirm_cancel_button", "confirm_card", "content", 6, 53, 6, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 98, 59, 105),
        Box("mobile", "settings_privacy", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "settings_privacy", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "settings_privacy", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "settings_privacy", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "settings_privacy", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "settings_privacy", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "settings_security", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "settings_security", "status_bar_fill", "top_bar", "decor", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 4),
        Box("mobile", "settings_security", "menu_button", "top_bar", "content", 3, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "settings_security", "title", "top_bar", "content", 15, 8, 22, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 8, 49, 16),
        Box("mobile", "settings_security", "discard_button", "top_bar", "content", 50, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 50, 8, 58, 16),
        Box("mobile", "settings_security", "save_button", "top_bar", "content", 60, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 8, 68, 16),
        Box("mobile", "settings_security", "sections_strip", null, "container", 0, 17, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 17, 71, 24),
        Box("mobile", "settings_security", "sections_chips", "sections_strip", "container", 3, 0, 3, null, null, 7, 0, "x", "section_chip", 21, 0, false, 0, 0, 0, 0, 3, 17, 68, 23),
        Box("mobile", "settings_security", "section_chip", "sections_chips", "content", null, 0, null, 0, 21, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_security", "section_chip_label", "section_chip", "content", 4, 2, 4, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_security", "section_indicator", "sections_strip", "decor", 3, 6, null, null, 21, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 23, 23, 23),
        Box("mobile", "settings_security", "sections_divider", "sections_strip", "decor", 0, 7, 0, null, null, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 24, 71, 24),
        Box("mobile", "settings_security", "content", null, "container", 0, 25, 0, 17, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 25, 71, 138),
        Box("mobile", "settings_security", "login_section", "content", "container", 3, 3, 3, null, null, 54, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 28, 68, 81),
        Box("mobile", "settings_security", "login_section_title", "login_section", "content", 0, 0, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 28, 68, 36),
        Box("mobile", "settings_security", "email_field", "login_section", "container", 0, 12, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 40, 68, 51),
        Box("mobile", "settings_security", "email_label_row", "email_field", "container", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 40, 68, 42),
        Box("mobile", "settings_security", "email_label", "email_label_row", "content", 0, 0, null, null, 11, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 40, 13, 42),
        Box("mobile", "settings_security", "email_status_icon", "email_label_row", "content", 12, 0, null, null, 4, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 40, 18, 42),
        Box("mobile", "settings_security", "email_input", "email_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 43, 68, 51),
        Box("mobile", "settings_security", "phone_field", "login_section", "container", 0, 27, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 55, 68, 66),
        Box("mobile", "settings_security", "phone_label_row", "phone_field", "container", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 55, 68, 57),
        Box("mobile", "settings_security", "phone_label", "phone_label_row", "content", 0, 0, null, null, 23, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 55, 25, 57),
        Box("mobile", "settings_security", "phone_status_icon", "phone_label_row", "content", 24, 0, null, null, 4, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 27, 55, 30, 57),
        Box("mobile", "settings_security", "phone_input", "phone_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 58, 68, 66),
        Box("mobile", "settings_security", "phone_country_flag", "phone_input", "content", 57, 1, null, null, 6, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 59, 65, 65),
        Box("mobile", "settings_security", "password_field", "login_section", "container", 0, 42, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 70, 68, 81),
        Box("mobile", "settings_security", "password_label", "password_field", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 70, 68, 72),
        Box("mobile", "settings_security", "password_input", "password_field", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 73, 68, 81),
        Box("mobile", "settings_security", "delete_section", "content", "container", 3, 63, 3, null, null, 27, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 88, 68, 114),
        Box("mobile", "settings_security", "delete_section_title", "delete_section", "content", 0, 0, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 88, 68, 96),
        Box("mobile", "settings_security", "delete_account_card", "delete_section", "container", 0, 12, 0, null, null, 15, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 100, 68, 114),
        Box("mobile", "settings_security", "delete_account_info", "delete_account_card", "container", 4, 2, 20, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 102, 48, 111),
        Box("mobile", "settings_security", "delete_account_title", "delete_account_info", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 102, 48, 104),
        Box("mobile", "settings_security", "delete_account_description", "delete_account_info", "content", 0, 4, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 106, 48, 111),
        Box("mobile", "settings_security", "delete_account_button", "delete_account_card", "content", 51, 3, null, null, 11, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 54, 103, 64, 110),
        Box("mobile", "settings_security", "security_hint_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
    )

    private fun boxesChunk21(): List<Box> = listOf(
        Box("mobile", "settings_security", "security_hint_panel", "security_hint_modal", "container", 28, 36, 10, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 28, 36, 61, 47),
        Box("mobile", "settings_security", "security_hint_text", "security_hint_panel", "content", 2, 2, 2, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 30, 38, 59, 45),
        Box("mobile", "settings_security", "settings_confirm_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "settings_security", "confirm_card", "settings_confirm_modal", "container", 6, 45, 6, null, null, 66, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 45, 65, 110),
        Box("mobile", "settings_security", "confirm_icon", "confirm_card", "content", 25, 6, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 31, 51, 39, 59),
        Box("mobile", "settings_security", "confirm_title", "confirm_card", "content", 6, 18, 6, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 63, 59, 67),
        Box("mobile", "settings_security", "confirm_body", "confirm_card", "content", 6, 26, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 71, 59, 74),
        Box("mobile", "settings_security", "confirm_error", "confirm_card", "content", 6, 33, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 78, 59, 81),
        Box("mobile", "settings_security", "confirm_button", "confirm_card", "content", 6, 41, 6, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 86, 59, 94),
        Box("mobile", "settings_security", "confirm_cancel_button", "confirm_card", "content", 6, 53, 6, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 98, 59, 105),
        Box("mobile", "settings_security", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "settings_security", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "settings_security", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "settings_security", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "settings_security", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "settings_security", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "settings_updates", "top_bar", null, "container", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "settings_updates", "status_bar_fill", "top_bar", "decor", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 4),
        Box("mobile", "settings_updates", "menu_button", "top_bar", "content", 3, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 8, 11, 16),
        Box("mobile", "settings_updates", "title", "top_bar", "content", 15, 8, 22, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 8, 49, 16),
        Box("mobile", "settings_updates", "discard_button", "top_bar", "content", 50, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 50, 8, 58, 16),
        Box("mobile", "settings_updates", "save_button", "top_bar", "content", 60, 8, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 60, 8, 68, 16),
        Box("mobile", "settings_updates", "sections_strip", null, "container", 0, 17, 0, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 17, 71, 24),
        Box("mobile", "settings_updates", "sections_chips", "sections_strip", "container", 3, 0, 3, null, null, 7, 0, "x", "section_chip", 21, 0, false, 0, 0, 0, 0, 3, 17, 68, 23),
        Box("mobile", "settings_updates", "section_chip", "sections_chips", "content", null, 0, null, 0, 21, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_updates", "section_chip_label", "section_chip", "content", 4, 2, 4, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("mobile", "settings_updates", "section_indicator", "sections_strip", "decor", 3, 6, null, null, 21, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 23, 23, 23),
        Box("mobile", "settings_updates", "sections_divider", "sections_strip", "decor", 0, 7, 0, null, null, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 24, 71, 24),
        Box("mobile", "settings_updates", "content", null, "container", 0, 25, 0, 17, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 25, 71, 138),
        Box("mobile", "settings_updates", "version_section", "content", "container", 3, 3, 3, null, null, 68, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 28, 68, 95),
        Box("mobile", "settings_updates", "version_section_title", "version_section", "content", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 28, 68, 32),
        Box("mobile", "settings_updates", "version_card", "version_section", "container", 0, 7, 0, null, null, 15, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 35, 68, 49),
        Box("mobile", "settings_updates", "version_card_info", "version_card", "container", 4, 2, 20, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 37, 48, 46),
        Box("mobile", "settings_updates", "installed_version", "version_card_info", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 37, 48, 39),
        Box("mobile", "settings_updates", "build_officiality", "version_card_info", "content", 0, 4, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 41, 48, 46),
        Box("mobile", "settings_updates", "version_badge", "version_card", "content", 48, 4, null, null, 14, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 51, 39, 64, 44),
        Box("mobile", "settings_updates", "actions_card", "version_section", "container", 0, 24, 0, null, null, 36, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 52, 68, 87),
        Box("mobile", "settings_updates", "channel_row", "actions_card", "container", 0, 0, 0, null, null, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 52, 68, 63),
        Box("mobile", "settings_updates", "channel_label", "channel_row", "content", 3, 2, 12, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 54, 56, 56),
        Box("mobile", "settings_updates", "channel_value", "channel_row", "content", 3, 5, 12, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 57, 56, 61),
        Box("mobile", "settings_updates", "channel_chevron", "channel_row", "content", 59, 4, null, null, 4, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 62, 56, 65, 59),
        Box("mobile", "settings_updates", "actions_divider", "actions_card", "decor", 3, 12, 3, null, null, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 64, 65, 64),
        Box("mobile", "settings_updates", "actions_footer", "actions_card", "container", 3, 13, 3, null, null, 23, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 65, 65, 87),
        Box("mobile", "settings_updates", "check_update_button", "actions_footer", "content", 0, 3, 0, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 68, 65, 76),
        Box("mobile", "settings_updates", "download_page_link", "actions_footer", "content", 0, 14, 34, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 79, 31, 84),
        Box("mobile", "settings_updates", "version_hint", "version_section", "content", 0, 62, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 90, 68, 95),
        Box("mobile", "settings_updates", "install_section", "content", "container", 3, 74, 3, null, null, 39, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 99, 68, 137),
        Box("mobile", "settings_updates", "install_section_title", "install_section", "content", 0, 0, 0, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 99, 68, 103),
        Box("mobile", "settings_updates", "install_updates_card", "install_section", "container", 0, 7, 0, null, null, 15, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 106, 68, 120),
        Box("mobile", "settings_updates", "install_updates_info", "install_updates_card", "container", 4, 2, 17, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 108, 51, 117),
        Box("mobile", "settings_updates", "install_updates_title", "install_updates_info", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 108, 51, 110),
        Box("mobile", "settings_updates", "install_updates_description", "install_updates_info", "content", 0, 4, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 112, 51, 117),
        Box("mobile", "settings_updates", "install_updates_switch", "install_updates_card", "content", 52, 4, null, null, 10, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 55, 110, 64, 115),
        Box("mobile", "settings_updates", "background_update_card", "install_section", "container", 0, 24, 0, null, null, 15, 0, null, null, null, null, null, 0, 0, 0, 0, 3, 123, 68, 137),
        Box("mobile", "settings_updates", "background_update_info", "background_update_card", "container", 4, 2, 17, null, null, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 125, 51, 134),
        Box("mobile", "settings_updates", "background_update_title", "background_update_info", "content", 0, 0, 0, null, null, 3, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 125, 51, 127),
        Box("mobile", "settings_updates", "background_update_description", "background_update_info", "content", 0, 4, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 7, 129, 51, 134),
        Box("mobile", "settings_updates", "background_update_switch", "background_update_card", "content", 52, 4, null, null, 10, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 55, 127, 64, 132),
        Box("mobile", "settings_updates", "channel_picker_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "settings_updates", "channel_sheet", "channel_picker_modal", "container", 6, 69, 6, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 69, 65, 85),
        Box("mobile", "settings_updates", "channel_sheet_title", "channel_sheet", "content", 4, 1, 4, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 70, 61, 74),
        Box("mobile", "settings_updates", "channel_option_row", "channel_sheet", "container", 4, 7, 4, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 10, 76, 61, 84),
        Box("mobile", "settings_updates", "channel_option_label", "channel_option_row", "content", 1, 2, 8, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 11, 78, 53, 81),
        Box("mobile", "settings_updates", "channel_option_check", "channel_option_row", "content", 46, 2, null, null, 4, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 56, 78, 59, 82),
    )

    private fun boxesChunk22(): List<Box> = listOf(
        Box("mobile", "settings_updates", "update_progress_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "settings_updates", "update_progress_card", "update_progress_modal", "container", 6, 53, 6, null, null, 49, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 53, 65, 101),
        Box("mobile", "settings_updates", "update_progress_close_button", "update_progress_card", "content", 52, 2, null, null, 6, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 58, 55, 63, 60),
        Box("mobile", "settings_updates", "update_progress_icon", "update_progress_card", "content", 26, 7, null, null, 8, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 32, 60, 39, 66),
        Box("mobile", "settings_updates", "update_progress_title", "update_progress_card", "content", 6, 17, 6, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 70, 59, 74),
        Box("mobile", "settings_updates", "update_progress_bar", "update_progress_card", "content", 6, 25, 6, null, null, 1, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 78, 59, 78),
        Box("mobile", "settings_updates", "update_progress_pct", "update_progress_card", "content", 6, 29, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 82, 59, 85),
        Box("mobile", "settings_updates", "update_progress_action", "update_progress_card", "content", 6, 36, 6, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 89, 59, 96),
        Box("mobile", "settings_updates", "settings_confirm_modal", null, "overlay", 0, 0, 0, 0, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 155),
        Box("mobile", "settings_updates", "confirm_card", "settings_confirm_modal", "container", 6, 45, 6, null, null, 66, 0, null, null, null, null, null, 0, 0, 0, 0, 6, 45, 65, 110),
        Box("mobile", "settings_updates", "confirm_icon", "confirm_card", "content", 25, 6, null, null, 9, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 31, 51, 39, 59),
        Box("mobile", "settings_updates", "confirm_title", "confirm_card", "content", 6, 18, 6, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 63, 59, 67),
        Box("mobile", "settings_updates", "confirm_body", "confirm_card", "content", 6, 26, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 71, 59, 74),
        Box("mobile", "settings_updates", "confirm_error", "confirm_card", "content", 6, 33, 6, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 78, 59, 81),
        Box("mobile", "settings_updates", "confirm_button", "confirm_card", "content", 6, 41, 6, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 86, 59, 94),
        Box("mobile", "settings_updates", "confirm_cancel_button", "confirm_card", "content", 6, 53, 6, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 12, 98, 59, 105),
        Box("mobile", "settings_updates", "tab_bar", null, "container", 0, 139, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 139, 71, 155),
        Box("mobile", "settings_updates", "tab_feed", "tab_bar", "content", 1, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 1, 141, 14, 150),
        Box("mobile", "settings_updates", "tab_music", "tab_bar", "content", 15, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 15, 141, 28, 150),
        Box("mobile", "settings_updates", "tab_messages", "tab_bar", "content", 29, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 29, 141, 42, 150),
        Box("mobile", "settings_updates", "tab_notifications", "tab_bar", "content", 43, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 43, 141, 56, 150),
        Box("mobile", "settings_updates", "tab_profile", "tab_bar", "content", 57, 2, null, null, 14, 10, 0, null, null, null, null, null, 0, 0, 0, 0, 57, 141, 70, 150),
        Box("mobile", "upgrade_required", "top_bar", null, "content", 0, 0, 0, null, null, 17, 0, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 71, 16),
        Box("mobile", "upgrade_required", "title", null, "content", 5, 63, 5, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 63, 66, 68),
        Box("mobile", "upgrade_required", "text", null, "content", 5, 71, 5, null, null, 13, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 71, 66, 83),
        Box("mobile", "upgrade_required", "link", null, "content", 5, 88, 5, null, null, 4, 0, null, null, null, null, null, 0, 0, 0, 0, 5, 88, 66, 91),
    )
}
