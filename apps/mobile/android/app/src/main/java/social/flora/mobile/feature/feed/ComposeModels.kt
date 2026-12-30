package social.flora.mobile.feature.feed

import androidx.compose.runtime.Immutable
import androidx.compose.ui.geometry.Rect
import social.flora.mobile.feature.common.stripLeadingAt
import social.flora.mobile.feature.profile.ProfileMe

/** RN `COMPOSE_PROFILE_MODE_ID` (`apps/mobile/lib/compose/compose_modes.ts`). */
internal const val COMPOSE_PROFILE_MODE_ID: String = "primary"

/** RN `COMPOSE_COMMUNITY_MODE_PREFIX`. */
internal const val COMPOSE_COMMUNITY_MODE_PREFIX: String = "community:"

/** RN `COMPOSE_BODY_PLACEHOLDERS` (19 run strings, hardcoded in the RN module). */
internal val COMPOSE_BODY_PLACEHOLDERS: List<String> = listOf(
    "За окном пошел дождь...",
    "Вчера в Краснодарском крае...",
    "С точки зрения автора книги...",
    "Интернет охватило новое слово...",
    "Рынок акций растет в сфере...",
    "В России запретили...",
    "Казалось бы...",
    "Уже в который раз...",
    "Ни оконцев ни дверцов...",
    "По поводу...",
    "Смех смехом, а...",
    "Видели ли вы...",
    "Только что прочитал...",
    "Замечали ли вы...",
    "Бывали случаи когда...",
    "По статистике...",
    "Выходит что...",
    "Волонтеры помогли...",
    "Оцените мой...",
)

/** Pinned placeholder index of the RN `feed_compose` baselines. */
internal const val COMPOSE_FIXTURE_PLACEHOLDER_INDEX: Int = 2

/** Deterministic baseline placeholder «С точки зрения автора книги...». */
internal val COMPOSE_FIXTURE_PLACEHOLDER: String
    get() = COMPOSE_BODY_PLACEHOLDERS[COMPOSE_FIXTURE_PLACEHOLDER_INDEX]

/** RN `composeCommunityModeId`: `community:<uuid>`. */
internal fun composeCommunityModeId(communityId: String): String =
    "$COMPOSE_COMMUNITY_MODE_PREFIX$communityId"

/** RN `isComposeCommunityModeId`. */
internal fun isComposeCommunityModeId(modeId: String): Boolean =
    modeId.startsWith(COMPOSE_COMMUNITY_MODE_PREFIX)

/** RN `composeModeCommunityId`: the community uuid of a community mode, else null. */
internal fun composeModeCommunityId(modeId: String): String? {
    if (!isComposeCommunityModeId(modeId)) return null
    return modeId.removePrefix(COMPOSE_COMMUNITY_MODE_PREFIX).trim().ifEmpty { null }
}

/** RN `pickRandomComposeBodyPlaceholder` with an injectable random fraction. */
internal fun pickComposeBodyPlaceholder(random: Double = Math.random()): String {
    if (COMPOSE_BODY_PLACEHOLDERS.isEmpty()) return ""
    val index = kotlin.math.floor(random * COMPOSE_BODY_PLACEHOLDERS.size)
        .toInt()
        .coerceIn(0, COMPOSE_BODY_PLACEHOLDERS.lastIndex)
    return COMPOSE_BODY_PLACEHOLDERS[index]
}

/** Owned community used by the compose mode tabs (`/api/auth/communities/owned`). */
@Immutable
data class ComposeCommunity(
    val communityId: String,
    val name: String,
    val slug: String = "",
    val avatarUuid: String? = null,
)

/** Signed-in viewer fields of the compose author card (RN `useSessionStore.me`). */
@Immutable
data class ComposeViewer(
    val displayName: String = "",
    val username: String = "",
    val avatarUuid: String? = null,
)

/** One compose mode tab: profile (`primary`) or an owned community. */
@Immutable
data class ComposeTab(val id: String, val label: String)

/** Resolved compose author card: label, optional handle and avatar initials. */
@Immutable
data class ComposeAuthor(
    val label: String,
    val username: String,
    val showHandle: Boolean,
    val communityName: String?,
    val initials: String,
    val avatarUuid: String? = null,
)

/** RN `modeTabs`: «Профиль» first, then every owned community. */
internal fun composeTabs(
    profileLabel: String,
    communities: List<ComposeCommunity>,
): List<ComposeTab> {
    val tabs = ArrayList<ComposeTab>(communities.size + 1)
    tabs.add(ComposeTab(COMPOSE_PROFILE_MODE_ID, profileLabel))
    for (community in communities) {
        tabs.add(ComposeTab(composeCommunityModeId(community.communityId), community.name))
    }
    return tabs
}

/**
 * RN `ComposePostCard` author rules: a community mode shows the community name
 * without a handle; the profile mode shows `profileDisplayName` and `@handle`.
 */
internal fun composeAuthor(
    modeId: String,
    viewer: ComposeViewer?,
    community: ComposeCommunity?,
): ComposeAuthor {
    val active = if (composeModeCommunityId(modeId) != null) community else null
    if (active != null) {
        return ComposeAuthor(
            label = active.name,
            username = active.slug,
            showHandle = false,
            communityName = active.name,
            initials = feedCommunityInitials(active.name),
            avatarUuid = active.avatarUuid,
        )
    }
    val displayName = viewer?.displayName?.trim().orEmpty()
    val username = stripLeadingAt(viewer?.username?.trim().orEmpty())
    val label = displayName.ifEmpty { username.ifEmpty { "Вы" } }
    return ComposeAuthor(
        label = label,
        username = username,
        showHandle = username.isNotEmpty(),
        communityName = null,
        initials = feedProfileInitials(
            if (displayName.isEmpty() && username.isEmpty()) label else displayName,
            username,
        ),
        avatarUuid = viewer?.avatarUuid,
    )
}

/** Maps the shared `/api/auth/me` cache payload into the compose author viewer. */
internal fun composeViewerFromMe(me: ProfileMe?): ComposeViewer? {
    if (me == null) return null
    return ComposeViewer(
        displayName = me.displayName.trim(),
        username = stripLeadingAt(me.username.trim()),
        avatarUuid = me.avatarUuid,
    )
}

/** RN `clampPostContent`: hard cap at [MAX_POST_CONTENT_LENGTH] UTF-16 code units. */
internal fun clampComposeContent(text: String): String = clampFeedPostContent(text)

/** RN compose `canPublish`: trimmed text (or media in the next step), not publishing. */
internal fun canPublishCompose(
    text: String,
    hasMedia: Boolean = false,
    publishing: Boolean = false,
): Boolean = (text.trim().isNotEmpty() || hasMedia) && !publishing

/** RN `canSaveDraft`: non-blank text or an active draft can be saved. */
internal fun canSaveComposeDraft(text: String, activeDraftUuid: String? = null): Boolean =
    text.trim().isNotEmpty() || activeDraftUuid != null

/** RN compose counter `{text.length}/{maxLength}`. */
internal fun composeCounterLabel(
    length: Int,
    max: Int = MAX_POST_CONTENT_LENGTH,
): String = "$length/$max"

/** Header menu entry of the compose ⋮ button. */
enum class ComposeHeaderMenuAction { DRAFTS, SAVE, CLEAR }

/** One header menu item: action, Ionicons glyph and i18n label key. */
data class ComposeHeaderMenuItem(
    val action: ComposeHeaderMenuAction,
    val icon: String,
    val labelKey: String,
)

/** RN header menu: Черновики / Сохранить / Очистить. */
internal fun composeHeaderMenuItems(): List<ComposeHeaderMenuItem> = listOf(
    ComposeHeaderMenuItem(ComposeHeaderMenuAction.DRAFTS, "documents-outline", "mobile.compose.drafts"),
    ComposeHeaderMenuItem(ComposeHeaderMenuAction.SAVE, "save-outline", "mobile.common.save"),
    ComposeHeaderMenuItem(ComposeHeaderMenuAction.CLEAR, "trash-outline", "mobile.compose.clear"),
)

/** RN `floraTabFilter.menuGapBelow` = (35 − 15) / 2 − 2 = 8 dp. */
internal const val COMPOSE_MENU_GAP_BELOW_DP: Float = 8f

/** RN `compose.tsx` header geometry: 15 dp side inset, 45 dp icon buttons. */
internal const val COMPOSE_HEADER_PADDING_DP: Float = 15f
internal const val COMPOSE_HEADER_BUTTON_DP: Float = 45f
internal const val COMPOSE_TOP_BLOCK_PADDING_TOP_DP: Float = 15f

/** Anchored header menu position in root px (`alignEnd`, below the anchor). */
@Immutable
data class ComposeMenuPlacement(val rightPx: Float, val topPx: Float)

/** RN `DropdownMenuOverlay` `alignEnd` + `placement="below"` in root px. */
internal fun composeMenuAnchorLayout(
    anchor: Rect,
    windowWidthPx: Float,
    density: Float,
    menuGapBelowDp: Float = COMPOSE_MENU_GAP_BELOW_DP,
): ComposeMenuPlacement = ComposeMenuPlacement(
    rightPx = maxOf(0f, windowWidthPx - anchor.right),
    topPx = anchor.bottom + menuGapBelowDp * density,
)

/** Root-px anchor rect of the compose header ⋮ button. */
internal fun composeHeaderMenuAnchorRect(
    windowWidthPx: Float,
    density: Float,
    statusTopPx: Float,
): Rect {
    val size = COMPOSE_HEADER_BUTTON_DP * density
    val left = windowWidthPx - (COMPOSE_HEADER_PADDING_DP + COMPOSE_HEADER_BUTTON_DP) * density
    val top = statusTopPx + COMPOSE_TOP_BLOCK_PADDING_TOP_DP * density
    return Rect(left, top, left + size, top + size)
}

/**
 * Screen state of `feed_compose`; every transition is pure so the RN mode
 * switch / clear / text clamp / menu rules stay unit-testable.
 */
@Immutable
data class ComposeUiState(
    val modeId: String = COMPOSE_PROFILE_MODE_ID,
    val text: String = "",
    val error: String? = null,
    val publishing: Boolean = false,
    val emojiOpen: Boolean = false,
    val headerMenuOpen: Boolean = false,
    val attachOpen: Boolean = false,
    val draftsOpen: Boolean = false,
    val savingDraft: Boolean = false,
    val activeDraftUuid: String? = null,
    val activeDraftLabel: String = "",
    val images: List<ComposeMediaItem> = emptyList(),
    val video: ComposeMediaItem? = null,
) {
    val communityId: String? get() = composeModeCommunityId(modeId)
    val hasMedia: Boolean get() = images.isNotEmpty() || video != null
    val canPublish: Boolean get() = canPublishCompose(text, hasMedia = hasMedia, publishing = publishing)
    val canSaveDraft: Boolean get() = canSaveComposeDraft(text, activeDraftUuid)
    val counterLabel: String get() = composeCounterLabel(text.length)

    /** RN `onChangeText`: clamp to 5000 and drop the previous publish error. */
    fun afterTextChange(value: String): ComposeUiState =
        copy(text = clampComposeContent(value), error = null)

    /** RN `clearAll`: empty text, media and error; the active draft stays bound. */
    fun afterClear(): ComposeUiState = copy(text = "", images = emptyList(), video = null, error = null)

    /**
     * RN `switchMode`: ignore the active tab, otherwise reset the draft binding,
     * text, media, error and emoji panel.
     */
    fun afterModeSwitch(nextModeId: String): ComposeUiState =
        if (nextModeId == modeId) {
            this
        } else {
            copy(
                modeId = nextModeId,
                text = "",
                error = null,
                emojiOpen = false,
                attachOpen = false,
                activeDraftUuid = null,
                activeDraftLabel = "",
                images = emptyList(),
                video = null,
            )
        }

    /** RN `onSelectDraft`: bind the draft, load clamped content, clear media, close the sheet. */
    fun afterSelectDraft(draft: PostDraft, scopeModeId: String): ComposeUiState = copy(
        modeId = scopeModeId,
        activeDraftUuid = draft.draftUuid,
        activeDraftLabel = draft.label,
        text = clampComposeContent(draft.content),
        images = emptyList(),
        video = null,
        draftsOpen = false,
        error = null,
    )

    /** RN `onCreateDraft` success: switch scope when needed and bind the created draft. */
    fun afterDraftCreated(scopeModeId: String, draft: PostDraft): ComposeUiState {
        val base = if (scopeModeId != modeId) {
            copy(
                modeId = scopeModeId,
                text = "",
                images = emptyList(),
                video = null,
                activeDraftUuid = null,
                activeDraftLabel = "",
            )
        } else {
            this
        }
        return base.copy(
            activeDraftUuid = draft.draftUuid,
            activeDraftLabel = draft.label,
            error = null,
        )
    }

    /** RN `onSaveDraft` success: bind a newly created draft or refresh its label. */
    fun afterDraftSaved(draft: PostDraft): ComposeUiState = copy(
        savingDraft = false,
        activeDraftUuid = draft.draftUuid,
        activeDraftLabel = draft.label,
        error = null,
    )

    /** RN `onRenameDraft` success: update the header label of the active draft only. */
    fun afterDraftRenamed(draftUuid: String, label: String): ComposeUiState =
        if (activeDraftUuid == draftUuid) copy(activeDraftLabel = label) else this

    /** RN `onDeleteDraft` success: deleting the active draft resets text and media. */
    fun afterDraftDeleted(draftUuid: String): ComposeUiState =
        if (activeDraftUuid == draftUuid) {
            copy(
                activeDraftUuid = null,
                activeDraftLabel = "",
                text = "",
                images = emptyList(),
                video = null,
            )
        } else {
            this
        }

    /** RN `pickImages`: photos clear the video slot. */
    fun afterAddImages(items: List<ComposeMediaItem>): ComposeUiState =
        if (items.isEmpty()) this else copy(images = images + items, video = null, error = null)

    fun afterRemoveImage(index: Int): ComposeUiState =
        if (index in images.indices) {
            copy(images = images.filterIndexed { i, _ -> i != index })
        } else {
            this
        }

    /** RN `pickVideo`: the video replaces every selected photo. */
    fun afterPickVideo(item: ComposeMediaItem): ComposeUiState =
        copy(video = item, images = emptyList(), error = null)

    fun afterClearVideo(): ComposeUiState = copy(video = null)
}
