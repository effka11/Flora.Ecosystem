package social.flora.mobile.preload

import java.util.Locale

object FloraPreloadKeys {
    const val SEARCH_PREFIX = "search:"
    const val SEARCH_QUERY_MAX_LENGTH = 80
    const val AUTH_ME = "auth:me"
    const val MESSAGES_CONVERSATIONS = "messages:conversations"
    const val MESSAGES_GROUPS = "messages:groups"
    const val MESSAGES_OVERLAY = "messages:overlay"
    const val MESSAGES_VIEWER_UUID = "messages:viewer-uuid"
    const val NOTIFICATIONS_ALL = "notifications:all"
    const val MUSIC_LIBRARY = "music:library"
    const val MUSIC_PLAYLISTS = "music:playlists"
    const val PEOPLE_RECOMMENDED = "people:recommended"
    const val COMMUNITIES_RECOMMENDED = "communities:recommended"
    const val COMMUNITIES_OWNED = "communities:owned"
    const val SETTINGS_ME = "settings:me"
    const val SETTINGS_SECURITY = "settings:security"
    const val SETTINGS_FEED = "settings:feed"
    const val SETTINGS_PRIVACY = "settings:privacy"

    fun notifications(category: String, search: String): String =
        if (category == "all" && search.trim().isEmpty()) NOTIFICATIONS_ALL
        else "notifications:${category.length}:$category:${search.trim()}"
    fun profile(username: String): String = "profile:${handle(username)}"
    fun profilePosts(username: String): String = "profile:posts:${handle(username)}"
    fun peopleFollowers(username: String): String = "people:followers:${handle(username)}"
    fun peopleFollowing(username: String): String = "people:following:${handle(username)}"
    fun communitiesSubscriptions(username: String): String = "communities:subscriptions:${handle(username)}"
    fun feed(kind: String): String = "feed:$kind"
    fun search(scope: String, query: String): String =
        "$SEARCH_PREFIX$scope:${normalizeSearchQuery(query)}"
    fun normalizeSearchQuery(query: String): String = query.trim()
        .replace(WHITESPACE, " ")
        .lowercase(Locale.ROOT)
        .take(SEARCH_QUERY_MAX_LENGTH)
    fun threadFirst(conversationUuid: String): String = "messages:thread:${uuid(conversationUuid)}:first"
    fun groupDetail(conversationUuid: String): String = "messages:group:${uuid(conversationUuid)}:detail"

    private fun handle(value: String): String = value.trim().trimStart('@').lowercase(Locale.ROOT)
    private fun uuid(value: String): String = value.trim().lowercase(Locale.ROOT)
    private val WHITESPACE = Regex("\\s+")
}

object FloraPreloadTtl {
    const val DEFAULT_MS = 15_000L
    const val NOTIFICATIONS_MS = 30_000L
    const val THREAD_SCREEN_MS = 60_000L
    const val SEARCH_MS = 60_000L
    const val THREAD_PREFETCH_REFRESH_MS = 15_000L
    const val GROUP_DETAIL_PREFETCH_REFRESH_MS = 30_000L
}
