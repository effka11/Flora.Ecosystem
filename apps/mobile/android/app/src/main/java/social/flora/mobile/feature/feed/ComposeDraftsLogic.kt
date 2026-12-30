package social.flora.mobile.feature.feed

/** RN compose rename input `maxLength={50}`. */
internal const val MAX_COMPOSE_DRAFT_LABEL_LENGTH: Int = 50

/**
 * RN compose header title: active draft label (trimmed, fallback untitled) or
 * the new-post title when no draft is active.
 */
internal fun composeDraftTitle(
    activeDraftUuid: String?,
    activeDraftLabel: String,
    untitledLabel: String,
    newPostLabel: String,
): String = if (activeDraftUuid != null) {
    activeDraftLabel.trim().ifEmpty { untitledLabel }
} else {
    newPostLabel
}

/** RN drafts sheet search: trimmed case-insensitive match on label or content. */
internal fun filterComposeDrafts(drafts: List<PostDraft>, query: String): List<PostDraft> {
    val q = query.trim().lowercase()
    if (q.isEmpty()) return drafts
    return drafts.filter { it.label.lowercase().contains(q) || it.content.lowercase().contains(q) }
}

/** Empty-list message key of the drafts sheet. */
internal fun draftListEmptyKey(scopeIsProfile: Boolean, searching: Boolean): String = when {
    searching -> "mobile.compose.draft_search_empty"
    scopeIsProfile -> "mobile.compose.draft_empty_profile"
    else -> "mobile.compose.draft_empty_community"
}

/** RN row title fallback (`item.label || "Без названия"`). */
internal fun composeDraftRowLabel(label: String, untitledLabel: String): String =
    label.ifEmpty { untitledLabel }

/** RN delete / long-press alert title fallback (`item.label || "Черновик"`). */
internal fun composeDraftAlertLabel(label: String, fallbackLabel: String): String =
    label.ifEmpty { fallbackLabel }

/** RN draft preview: trimmed content or the empty-draft placeholder. */
internal fun formatDraftPreview(content: String, emptyLabel: String): String =
    content.trim().ifEmpty { emptyLabel }

/** TextInput `maxLength={50}` clamp of the rename field. */
internal fun clampComposeDraftLabel(raw: String): String =
    raw.take(MAX_COMPOSE_DRAFT_LABEL_LENGTH)

/** RN `submitRename`: trimmed non-empty label capped at 50 chars, else null. */
internal fun composeDraftRenameLabel(raw: String): String? =
    raw.trim().take(MAX_COMPOSE_DRAFT_LABEL_LENGTH).takeIf { it.isNotEmpty() }

/**
 * Deterministic in-memory draft storage of debug fixtures: same rules as the
 * server (per-scope list, newest first, partial label/content updates).
 */
class ComposeDraftStore {
    private val items = ArrayList<PostDraft>()
    private var nextSeq = 1

    fun list(communityId: String?): List<PostDraft> {
        val scope = communityId?.trim()?.takeIf { it.isNotEmpty() }
        return items.filter { it.communityId == scope }
    }

    fun create(content: String, communityId: String?, label: String): PostDraft {
        val scope = communityId?.trim()?.takeIf { it.isNotEmpty() }
        val draft = PostDraft(
            draftUuid = "fixture-draft-${nextSeq++}",
            label = label,
            content = content,
            communityId = scope,
        )
        items.add(0, draft)
        return draft
    }

    fun update(draftUuid: String, label: String? = null, content: String? = null): PostDraft? {
        val index = items.indexOfFirst { it.draftUuid == draftUuid }
        if (index < 0) return null
        val current = items[index]
        val updated = current.copy(
            label = label ?: current.label,
            content = content ?: current.content,
        )
        items[index] = updated
        return updated
    }

    fun delete(draftUuid: String): Boolean = items.removeAll { it.draftUuid == draftUuid }
}
