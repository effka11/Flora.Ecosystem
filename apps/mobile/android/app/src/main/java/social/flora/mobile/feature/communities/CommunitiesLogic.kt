package social.flora.mobile.feature.communities

import java.text.NumberFormat
import java.util.Locale
import social.flora.i18n.FloraStrings
import social.flora.i18n.format
import social.flora.mobile.feature.feed.FeedPost

/** Thrown when a create/update mutation cannot be completed. */
internal class CommunityApiException(val errorKey: String) : Exception(errorKey)

/** RN `COMMUNITY_SLUG_RE`. */
internal val COMMUNITY_SLUG_RE = Regex("^[a-zA-Z0-9_-]{1,100}$")

/** RN `COMMUNITY_UUID_RE`. */
private val COMMUNITY_UUID_RE =
    Regex("^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$")

internal const val MAX_COMMUNITY_NAME_LENGTH: Int = 100

/** RN `hasOnlyCommunitySlugChars`: non-empty and every char in `[a-zA-Z0-9_-]`. */
internal fun hasOnlyCommunitySlugChars(raw: String): Boolean {
    val trimmed = raw.trim()
    if (trimmed.isEmpty()) return false
    return trimmed.all { it == '-' || it == '_' || it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' }
}

/** RN `normalizeCommunitySlug`: lowercase, keep `[a-z0-9_-]`, cap at 100 chars. */
internal fun normalizeCommunitySlug(raw: String): String {
    if (raw.trim().isEmpty()) return ""
    val lowered = raw.trim().lowercase(Locale.ROOT)
    val chars = lowered.filter { it == '-' || it == '_' || it in 'a'..'z' || it in '0'..'9' }
    return if (chars.length > 100) chars.take(100) else chars
}

/** RN `isReservedCommunitySlug`: exact, separator-collapsed and prefix tables. */
internal fun isReservedCommunitySlug(raw: String): Boolean {
    val normalized = normalizeCommunitySlug(raw)
    if (normalized.isEmpty()) return true
    if (normalized in ReservedCommunitySlugs) return true
    val collapsed = normalized.filter { it != '-' && it != '_' }
    if (collapsed != normalized && collapsed in ReservedCommunitySlugs) return true
    return ReservedCommunitySlugPrefixes.any { normalized.startsWith(it) }
}

/** RN `isCommunityUuid` (row join/leave is only offered for backend UUIDs). */
internal fun isCommunityUuid(value: String): Boolean = COMMUNITY_UUID_RE.matches(value.trim())

/** RN `formatMembers`: ru-RU grouping plus «N участников». */
private val RuIntegerFormat: NumberFormat =
    NumberFormat.getIntegerInstance(Locale.forLanguageTag("ru-RU"))

internal fun formatCommunityMemberCount(count: Int): String =
    synchronized(RuIntegerFormat) { RuIntegerFormat.format(count.toLong()) }

internal fun formatCommunityMembers(count: Int, strings: FloraStrings): String =
    strings.format("mobile.communities.members", "count" to formatCommunityMemberCount(count))

/** RN `emptyMessage(tab, hasSearch)` key. */
internal fun communityEmptyMessageKey(tab: CommunityTab, hasSearch: Boolean): String = when {
    hasSearch -> "mobile.common.empty_search"
    tab == CommunityTab.SUBSCRIPTIONS -> "mobile.communities.empty_subscriptions"
    else -> "mobile.communities.empty_recommendations"
}

/** Tab labels of the communities hub (RN `COMMUNITY_TABS`). */
internal fun communityTabLabelKey(tab: CommunityTab): String = when (tab) {
    CommunityTab.RECOMMENDED -> "mobile.common.recommendations"
    CommunityTab.SUBSCRIPTIONS -> "mobile.common.subscriptions"
}

/** Search suggestion tags of the communities header (RN `SEARCH_SUGGESTION_TAGS`). */
internal val CommunitySearchTags: List<Pair<String, String>> = listOf(
    "topics" to "mobile.common.search_scope_general",
    "exact" to "mobile.common.search_scope_exact",
)

internal fun communityTabIndex(tab: CommunityTab): Int =
    if (tab == CommunityTab.RECOMMENDED) 0 else 1

/** RN `memberIdsFromServer`: owned, subscriptions and Owner/Member roles. */
internal fun communityMemberIdsFromServer(
    owned: List<CommunityItem>,
    subscriptions: List<CommunityItem>,
    recommended: List<CommunityItem>,
    search: List<CommunityItem>,
): Set<String> = buildSet {
    owned.forEach { add(it.communityId) }
    subscriptions.forEach { add(it.communityId) }
    (recommended + search).forEach { item ->
        if (item.role == CommunityRole.OWNER || item.role == CommunityRole.MEMBER) {
            add(item.communityId)
        }
    }
}

/** RN `isMember(community)`. */
internal fun isCommunityMember(
    community: CommunityItem,
    ownedIds: Set<String>,
    localJoined: Map<String, Boolean>,
    memberIdsFromServer: Set<String>,
): Boolean {
    if (community.role == CommunityRole.OWNER || community.communityId in ownedIds) return true
    localJoined[community.communityId]?.let { return it }
    return community.role == CommunityRole.MEMBER || community.communityId in memberIdsFromServer
}

/** RN `rowActionsFor(tab, searching)`. */
internal fun communityRowActions(
    community: CommunityItem,
    tab: CommunityTab,
    searching: Boolean,
    ownedIds: Set<String>,
    isMember: Boolean,
): CommunityRowActions {
    if (community.role == CommunityRole.OWNER || community.communityId in ownedIds) {
        return CommunityRowActions(showJoin = false, showLeave = false)
    }
    if (!isCommunityUuid(community.communityId)) {
        return CommunityRowActions(showJoin = false, showLeave = false)
    }
    if (isMember) {
        val showLeave = searching || tab == CommunityTab.SUBSCRIPTIONS || community.role == CommunityRole.MEMBER
        return CommunityRowActions(showJoin = false, showLeave = showLeave)
    }
    return CommunityRowActions(showJoin = true, showLeave = false)
}

/** RN `fetchCommunitiesSubscriptionsQuery`: profile communities merged with the public list. */
internal fun mergeCommunitySubscriptions(
    profileItems: List<ProfileCommunity>,
    publicList: List<CommunityItem>,
): List<CommunityItem> {
    val bySlug = publicList.associateBy { it.slug }
    return profileItems.map { item ->
        val full = bySlug[item.slug]
        if (full != null) {
            full.copy(role = CommunityRole.MEMBER)
        } else {
            CommunityItem(
                communityId = item.slug,
                name = item.name,
                slug = item.slug,
                memberCount = 0,
                avatarUuid = null,
                role = CommunityRole.MEMBER,
            )
        }
    }
}

/** RN `toggleMembership` error copy keys. */
internal fun membershipErrorKey(join: Boolean): String =
    if (join) "mobile.communities.follow_error" else "mobile.communities.unfollow_error"

/** RN `communityScreenHref` / `communitySettingsScreenHref` slug normalization. */
internal fun communityRouteSlug(slug: String): String =
    normalizeCommunitySlug(slug).ifEmpty { slug.trim() }

/** RN create-sheet validation result. */
sealed interface CreateCommunityValidation {
    data class Valid(val name: String, val slug: String) : CreateCommunityValidation
    data class Invalid(val errorKey: String) : CreateCommunityValidation
}

/**
 * RN `CreateCommunitySheet.submit` validation (before the network call):
 * trimmed name, 100-char cap, touched slug characters, non-empty normalized
 * slug, slug format and reserved table. The normalized slug is derived from
 * the name while the slug input was never edited.
 */
internal fun validateCreateCommunityInput(
    name: String,
    slug: String,
    slugTouched: Boolean,
): CreateCommunityValidation {
    val trimmedName = name.trim()
    if (trimmedName.isEmpty()) {
        return CreateCommunityValidation.Invalid("mobile.communities.create_sheet.name_required")
    }
    if (trimmedName.length > MAX_COMMUNITY_NAME_LENGTH) {
        return CreateCommunityValidation.Invalid("mobile.communities.create_sheet.name_too_long")
    }
    if (slugTouched && !hasOnlyCommunitySlugChars(slug)) {
        return CreateCommunityValidation.Invalid("mobile.communities.slug_format")
    }
    val normalizedSlug = normalizeCommunitySlug(if (slugTouched) slug else trimmedName)
    if (normalizedSlug.isEmpty()) {
        return CreateCommunityValidation.Invalid("mobile.communities.create_sheet.slug_empty")
    }
    if (!COMMUNITY_SLUG_RE.matches(normalizedSlug)) {
        return CreateCommunityValidation.Invalid("mobile.communities.slug_format")
    }
    if (isReservedCommunitySlug(normalizedSlug)) {
        return CreateCommunityValidation.Invalid("mobile.communities.slug_reserved")
    }
    return CreateCommunityValidation.Valid(trimmedName, normalizedSlug)
}

/** RN `communitySettingsDraftFromProfile`. */
internal fun communitySettingsDraftFromProfile(community: CommunityItem): CommunitySettingsDraft =
    CommunitySettingsDraft(
        name = community.name,
        slug = community.slug,
        isPrivate = community.isPrivate ?: true,
    )

/** RN `communitySettingsDraftHasChanges`. */
internal fun communitySettingsDraftHasChanges(
    draft: CommunitySettingsDraft,
    community: CommunityItem,
): Boolean =
    draft.name.trim() != community.name.trim() ||
        normalizeCommunitySlug(draft.slug) != normalizeCommunitySlug(community.slug) ||
        draft.isPrivate != (community.isPrivate ?: true)

/** RN `validateCommunitySettingsDraft`: error key or null when valid. */
internal fun validateCommunitySettingsDraft(draft: CommunitySettingsDraft): String? {
    val trimmedName = draft.name.trim()
    val trimmedSlug = draft.slug.trim()
    if (trimmedName.isEmpty()) return "mobile.communities.create_sheet.name_required"
    if (trimmedName.length > MAX_COMMUNITY_NAME_LENGTH) {
        return "mobile.communities.create_sheet.name_too_long"
    }
    if (!hasOnlyCommunitySlugChars(trimmedSlug)) return "mobile.communities.slug_format"
    val normalizedSlug = normalizeCommunitySlug(trimmedSlug)
    if (!COMMUNITY_SLUG_RE.matches(normalizedSlug)) return "mobile.communities.slug_format"
    if (isReservedCommunitySlug(normalizedSlug)) return "mobile.communities.slug_reserved"
    return null
}

/** RN `communitySettingsDraftToUpdatePayload`. */
internal fun communitySettingsDraftToPayload(
    draft: CommunitySettingsDraft,
): CommunitySettingsDraft = CommunitySettingsDraft(
    name = draft.name.trim(),
    slug = normalizeCommunitySlug(draft.slug),
    isPrivate = draft.isPrivate,
)

/** RN delete confirmation: trimmed exact name match. */
internal fun communityDeleteConfirmMatches(confirmName: String, communityName: String): Boolean =
    confirmName.trim() == communityName.trim()

/** RN `communityPostToFeedPost`: the community header replaces the author label. */
internal fun communityPostToFeedPost(post: CommunityPost, community: CommunityItem): FeedPost =
    FeedPost(
        postUuid = post.postUuid,
        authorUserUuid = post.authorUserUuid,
        authorUsername = post.authorUsername,
        authorDisplayName = post.authorDisplayName,
        authorAvatarUuid = post.authorAvatarUuid,
        authorAccountBlocked = false,
        communityUuid = community.communityId,
        communityName = community.name,
        communitySlug = community.slug,
        communityAvatarUuid = community.avatarUuid,
        text = post.content,
        createdAt = post.createdAt,
        likeCount = post.likesCount,
        commentCount = post.commentsCount,
        repostCount = post.repostsCount,
        viewCount = post.viewsCount,
        likedByMe = post.liked,
        repostedByMe = post.reposted,
        imageUuids = post.imageUuids,
        videoUuid = post.videoUuid,
        videoStatus = post.videoStatus,
    )

/** RN community posts list empty/error copy key (null while loading). */
internal fun communityPostsMessageKey(
    communityLoading: Boolean,
    communityFailed: Boolean,
    postsLoading: Boolean,
    postsForbidden: Boolean,
    postsFailed: Boolean,
    isOwner: Boolean,
): String? = when {
    communityLoading -> null
    communityFailed -> "mobile.communities.not_found"
    postsLoading -> null
    postsForbidden -> "mobile.communities.posts_forbidden"
    postsFailed -> "mobile.communities.posts_error"
    isOwner -> "mobile.communities.posts_empty_owner"
    else -> "mobile.communities.posts_empty"
}

/** Fixture search: case-insensitive substring of the name or slug. */
internal fun filterCommunitySearch(query: String, list: List<CommunityItem>): List<CommunityItem> {
    val needle = query.trim().lowercase(Locale.ROOT)
    if (needle.isEmpty()) return emptyList()
    return list.filter { item ->
        item.name.lowercase(Locale.ROOT).contains(needle) ||
            item.slug.lowercase(Locale.ROOT).contains(needle)
    }
}

/** Joining a community returns role Member and keeps the old avatar when omitted. */
internal fun mergeJoinedCommunity(current: CommunityItem, joined: CommunityItem): CommunityItem =
    current.copy(
        name = joined.name.ifEmpty { current.name },
        slug = joined.slug.ifEmpty { current.slug },
        memberCount = joined.memberCount,
        avatarUuid = joined.avatarUuid ?: current.avatarUuid,
        isPrivate = joined.isPrivate ?: current.isPrivate,
        role = joined.role ?: CommunityRole.MEMBER,
    )

/** Leaving clears the member role and decrements the local count floor at zero. */
internal fun mergeLeftCommunity(current: CommunityItem): CommunityItem =
    current.copy(
        role = null,
        memberCount = maxOf(0, current.memberCount - 1),
    )

/** Updated PATCH response forces Owner role (RN `apiUpdateCommunity`). */
internal fun mergeUpdatedCommunity(updated: CommunityItem): CommunityItem =
    updated.copy(role = CommunityRole.OWNER)
