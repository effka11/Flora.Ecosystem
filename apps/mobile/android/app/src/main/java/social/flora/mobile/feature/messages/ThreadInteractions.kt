package social.flora.mobile.feature.messages

import androidx.compose.runtime.Immutable
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.round
import kotlin.math.sin

// ---------------------------------------------------------------------------
// Menus (RN `chat_more_menu.tsx`, `message_bubble_more_menu.tsx`)
// ---------------------------------------------------------------------------

const val THREAD_MENU_PANEL_WIDTH_DP: Float = 200f
const val THREAD_MENU_PANEL_PADDING_DP: Float = 7.5f
const val THREAD_MENU_ROW_HEIGHT_DP: Float = 39f
const val THREAD_MENU_GAP_DP: Float = 5f
const val THREAD_MENU_FEED_INSET_DP: Float = 20f

const val THREAD_CHAT_MENU_TOP_OFFSET_DP: Float = 98f
const val THREAD_CHAT_MENU_END_DP: Float = 15f
const val THREAD_CHAT_MENU_MIN_WIDTH_DP: Float = 220f
const val THREAD_CHAT_MENU_MAX_WIDTH_DP: Float = 300f

enum class ThreadChatMenuId {
    SEARCH,
    MEDIA,
    PINNED,
    MUTE,
    SAFETY,
    DELETE_CHAT,
    ARCHIVE,
    EXIT_GROUP,
}

/** RN `ChatMoreMenu` rows: DM full set, group archive/exit. */
fun threadChatMenuItems(isGroup: Boolean, isArchived: Boolean = false): List<ThreadChatMenuId> =
    if (isGroup) {
        listOf(ThreadChatMenuId.ARCHIVE, ThreadChatMenuId.EXIT_GROUP)
    } else {
        listOf(
            ThreadChatMenuId.SEARCH,
            ThreadChatMenuId.MEDIA,
            ThreadChatMenuId.PINNED,
            ThreadChatMenuId.MUTE,
            ThreadChatMenuId.SAFETY,
            ThreadChatMenuId.DELETE_CHAT,
        )
    }

enum class ThreadMuteMenuId { FOREVER, TEMPORARY, UNMUTE, SETTINGS }

fun threadMuteMenuItems(): List<ThreadMuteMenuId> = listOf(
    ThreadMuteMenuId.FOREVER,
    ThreadMuteMenuId.TEMPORARY,
    ThreadMuteMenuId.UNMUTE,
    ThreadMuteMenuId.SETTINGS,
)

fun threadMuteUnmuteEnabled(isMuted: Boolean): Boolean = isMuted

enum class ThreadBubbleMenuId { REPLY, COPY, FORWARD, PIN, EDIT, DELETE, REPORT }

@Immutable
data class ThreadBubbleMenuEntry(
    val id: ThreadBubbleMenuId,
    val enabled: Boolean = true,
)

/** RN `MessageBubbleMenuPanel` rows and disabled states. */
fun threadBubbleMenuEntries(
    isFromMe: Boolean,
    canReplyCopy: Boolean,
    canReply: Boolean,
    canDelete: Boolean,
    canReport: Boolean,
): List<ThreadBubbleMenuEntry> {
    val rows = ArrayList<ThreadBubbleMenuEntry>(7)
    rows += ThreadBubbleMenuEntry(ThreadBubbleMenuId.REPLY, enabled = canReply)
    rows += ThreadBubbleMenuEntry(ThreadBubbleMenuId.COPY, enabled = canReplyCopy)
    rows += ThreadBubbleMenuEntry(ThreadBubbleMenuId.FORWARD)
    rows += ThreadBubbleMenuEntry(ThreadBubbleMenuId.PIN)
    if (isFromMe) {
        rows += ThreadBubbleMenuEntry(ThreadBubbleMenuId.EDIT)
        if (canDelete) rows += ThreadBubbleMenuEntry(ThreadBubbleMenuId.DELETE)
    }
    if (!isFromMe && canReport) {
        rows += ThreadBubbleMenuEntry(ThreadBubbleMenuId.REPORT)
    }
    return rows
}

/** RN `estimateMenuPanelHeight` chrome + rows. */
fun threadBubbleMenuHeightDp(rowCount: Int): Float =
    THREAD_MENU_PANEL_PADDING_DP * 2f + rowCount * THREAD_MENU_ROW_HEIGHT_DP

enum class ThreadMenuPlacement { ABOVE, BELOW }

/** RN `resolveMenuPlacement`: upper half of the feed band opens below the bubble. */
fun threadBubbleMenuPlacement(
    bubbleMidYDp: Float,
    feedTopDp: Float,
    feedBottomDp: Float,
): ThreadMenuPlacement =
    if (bubbleMidYDp < (feedTopDp + feedBottomDp) / 2f) {
        ThreadMenuPlacement.BELOW
    } else {
        ThreadMenuPlacement.ABOVE
    }

data class ThreadBubbleMenuOffset(
    val xDp: Float,
    val topDp: Float,
)

/**
 * RN `lockMenuFit` + `menuPanelWindowRect`: gap-pinned side, clamped into the
 * feed band and horizontal screen bounds.
 */
fun threadBubbleMenuOffset(
    bubbleLeftDp: Float,
    bubbleRightDp: Float,
    bubbleTopDp: Float,
    bubbleBottomDp: Float,
    isFromMe: Boolean,
    panelHeightDp: Float,
    feedTopDp: Float,
    feedBottomDp: Float,
    screenWidthDp: Float,
): ThreadBubbleMenuOffset {
    val placement = threadBubbleMenuPlacement(
        bubbleMidYDp = (bubbleTopDp + bubbleBottomDp) / 2f,
        feedTopDp = feedTopDp,
        feedBottomDp = feedBottomDp,
    )
    val minTop = feedTopDp + THREAD_MENU_FEED_INSET_DP
    val maxBottom = max(minTop, feedBottomDp - THREAD_MENU_FEED_INSET_DP)
    val rawTop = if (placement == ThreadMenuPlacement.BELOW) {
        bubbleBottomDp + THREAD_MENU_GAP_DP
    } else {
        bubbleTopDp - THREAD_MENU_GAP_DP - panelHeightDp
    }
    val top = when {
        panelHeightDp >= maxBottom - minTop -> minTop
        rawTop < minTop -> minTop
        rawTop + panelHeightDp > maxBottom -> maxBottom - panelHeightDp
        else -> rawTop
    }
    val maxX = max(0f, screenWidthDp - THREAD_MENU_PANEL_WIDTH_DP)
    val rawX = if (isFromMe) bubbleRightDp - THREAD_MENU_PANEL_WIDTH_DP else bubbleLeftDp
    val x = rawX.coerceIn(0f, maxX)
    return ThreadBubbleMenuOffset(xDp = x, topDp = top)
}

// ---------------------------------------------------------------------------
// Message actions: reply / copy / report / edit / delete
// ---------------------------------------------------------------------------

/** RN `messageBlocksToPreview` fallback labels in the active locale. */
fun threadMessagePreview(message: ThreadMessage, copy: ThreadCopy): String {
    val body = threadBubbleBody(message, copy).trim()
    if (body.isNotEmpty()) return body
    return when {
        message.hasVoice -> copy.voiceMessage
        message.hasImages -> copy.photo
        else -> ""
    }
}

fun threadCanReply(message: ThreadMessage, copy: ThreadCopy): Boolean =
    message.decryptState == ThreadDecryptState.OK &&
        message.sendStatus != ThreadSendStatus.SENDING &&
        threadMessagePreview(message, copy).isNotEmpty()

fun threadCanCopy(message: ThreadMessage, copy: ThreadCopy): Boolean =
    message.decryptState == ThreadDecryptState.OK &&
        threadMessagePreview(message, copy).isNotEmpty()

fun threadCanDelete(message: ThreadMessage): Boolean =
    message.isFromMe && message.sendStatus != ThreadSendStatus.SENDING

fun threadCanReport(message: ThreadMessage): Boolean =
    !message.isFromMe &&
        message.decryptState == ThreadDecryptState.OK &&
        message.sendStatus != ThreadSendStatus.SENDING

/** RN `replyDraftFromMessage` over a decrypted thread row. */
fun threadReplyDraftFromMessage(
    message: ThreadMessage,
    peerDisplayName: String,
    selfName: String,
    copy: ThreadCopy,
): ThreadReplyRef? {
    if (!threadCanReply(message, copy)) return null
    val preview = threadMessagePreview(message, copy)
    if (preview.isEmpty()) return null
    return ThreadReplyRef(
        messageUuid = message.id,
        authorName = if (message.isFromMe) selfName else peerDisplayName,
        text = preview,
        isFromMe = message.isFromMe,
        hasPhoto = message.hasImages,
        hasVoice = message.hasVoice,
    )
}

/** RN `copyMessageContent`: trim, normalize newlines, drop invisible/control noise. */
fun sanitizeThreadCopyText(raw: String): String {
    val normalized = raw.replace("\r\n", "\n").replace('\r', '\n')
    val out = StringBuilder(normalized.length)
    var index = 0
    while (index < normalized.length) {
        val codePoint = normalized.codePointAt(index)
        index += Character.charCount(codePoint)
        when {
            codePoint == 0x200B || codePoint == 0xFEFF -> Unit
            codePoint == '\n'.code || codePoint == '\t'.code -> out.appendCodePoint(codePoint)
            codePoint < 0x20 || codePoint == 0x7F -> Unit
            else -> out.appendCodePoint(codePoint)
        }
    }
    return out.toString().trim()
}

fun threadMessageCopyText(message: ThreadMessage, copy: ThreadCopy): String =
    sanitizeThreadCopyText(threadMessagePreview(message, copy))

fun threadApplyEdit(message: ThreadMessage, rawText: String, maxLength: Int = THREAD_COMPOSE_MAX_LENGTH): ThreadMessage? {
    val trimmed = rawText.trim()
    if (trimmed.isEmpty()) return null
    val bounded = if (trimmed.length <= maxLength) trimmed else trimmed.substring(0, maxLength)
    return message.copy(text = bounded, edited = true)
}

fun threadMessageSent(message: ThreadMessage): ThreadMessage =
    message.copy(sendStatus = null, isRead = false)

fun threadMessageFailed(message: ThreadMessage): ThreadMessage =
    message.copy(sendStatus = ThreadSendStatus.FAILED)

fun threadReplaceMessage(messages: List<ThreadMessage>, updated: ThreadMessage): List<ThreadMessage> =
    messages.map { if (it.id == updated.id) updated else it }

fun threadRemoveMessage(messages: List<ThreadMessage>, messageId: String): List<ThreadMessage> =
    messages.filterNot { it.id == messageId }

// ---------------------------------------------------------------------------
// Report modal (RN `chat_report_message_modal.tsx`)
// ---------------------------------------------------------------------------

val THREAD_REPORT_CATEGORIES: List<ThreadReportCategory> = ThreadReportCategory.entries.toList()

fun threadReportCategoryDefault(): ThreadReportCategory = ThreadReportCategory.ABUSE

// ---------------------------------------------------------------------------
// Group members sheet (RN `group_members_sheet.tsx`)
// ---------------------------------------------------------------------------

sealed interface ThreadGroupTitleResult {
    data class Ok(val title: String) : ThreadGroupTitleResult
    data class Error(val key: String) : ThreadGroupTitleResult
}

fun normalizeThreadGroupTitlePatch(raw: String): ThreadGroupTitleResult {
    val trimmed = raw.trim()
    if (trimmed.isEmpty()) return ThreadGroupTitleResult.Error("mobile.chat.group.members_title_empty")
    if (trimmed.contains('\n') || trimmed.contains('\r')) {
        return ThreadGroupTitleResult.Error("mobile.chat.group.title_multiline")
    }
    if (trimmed.codePointCount(0, trimmed.length) > 40) {
        return ThreadGroupTitleResult.Error("mobile.chat.group.title_too_long")
    }
    return ThreadGroupTitleResult.Ok(trimmed)
}

fun threadGroupTitleDirty(draftTitle: String, title: String): Boolean =
    draftTitle.trim() != title.trim()

fun threadFilterAddCandidates(
    candidates: List<ThreadGroupMember>,
    existingMemberUuids: Collection<String>,
    query: String,
): List<ThreadGroupMember> {
    val existing = existingMemberUuids.map { it.trim().lowercase() }.toSet()
    val needle = query.trim().lowercase()
    return candidates.filter { candidate ->
        val uuid = candidate.userUuid.trim().lowercase()
        if (uuid.isEmpty() || uuid in existing) return@filter false
        if (needle.isEmpty()) return@filter true
        candidate.displayName.lowercase().contains(needle) ||
            candidate.username.lowercase().contains(needle)
    }
}

fun threadMemberCanKick(isCreator: Boolean, isMe: Boolean): Boolean = isCreator && !isMe

fun threadMemberDisplayName(member: ThreadGroupMember): String =
    member.displayName.trim().ifEmpty { member.username.trim() }

fun threadMemberHandle(member: ThreadGroupMember): String {
    val trimmed = member.username.trim().removePrefix("@").trim()
    return "@${trimmed.ifEmpty { "…" }}"
}

// ---------------------------------------------------------------------------
// Safety number modal (RN `v2_safety_number_modal.tsx` + `v2_safety_ui.ts`)
// ---------------------------------------------------------------------------

const val THREAD_SAFETY_NUMBER_HEX_LENGTH: Int = 128
private const val THREAD_SAFETY_NUMBER_GROUP_LENGTH: Int = 8

/** RN `formatV2SafetyNumber`: 128 lowercase hex chars -> sixteen 8-char groups. */
fun formatThreadSafetyNumber(hex: String): String? {
    val trimmed = hex.trim()
    if (trimmed.length != THREAD_SAFETY_NUMBER_HEX_LENGTH) return null
    if (!trimmed.all { it in '0'..'9' || it in 'a'..'f' }) return null
    return trimmed.chunked(THREAD_SAFETY_NUMBER_GROUP_LENGTH).joinToString(" ")
}

fun threadFixtureSafetyHex(): String = "0123456789abcdef".repeat(8)

fun threadSafetyStatusKey(status: ThreadSafetyStatus, verified: Boolean): String =
    when (status) {
        ThreadSafetyStatus.CHANGED -> "mobile.chat.safety.code_changed"
        ThreadSafetyStatus.UNCHANGED -> if (verified) {
            "mobile.chat.safety.status_verified"
        } else {
            "mobile.chat.safety.status_unchanged"
        }
        ThreadSafetyStatus.NEW -> "mobile.chat.safety.status_new"
    }

/** Local fixture verify: marks the shown number verified without touching FSCP (P4-3). */
fun threadSafetyVerifyLocal(state: ThreadSafetyViewState): ThreadSafetyViewState =
    when (state) {
        is ThreadSafetyViewState.Ready -> state.copy(
            status = ThreadSafetyStatus.UNCHANGED,
            verified = true,
        )
        else -> state
    }

// ---------------------------------------------------------------------------
// Voice (RN `voice_waveform.ts` + `chat_voice_compose_bar.tsx` + card)
// ---------------------------------------------------------------------------

const val THREAD_VOICE_WAVE_BAR_COUNT: Int = 48
const val THREAD_VOICE_WAVE_MIN_LEVEL: Float = 0.12f

/** RN `formatVoiceDuration`: `m:ss` from millisecond rounding. */
fun formatThreadVoiceDuration(ms: Long): String {
    val total = max(0L, (ms + 500L) / 1000L)
    val minutes = total / 60L
    val seconds = total % 60L
    return "$minutes:${seconds.toString().padStart(2, '0')}"
}

/** RN `voiceWaveBarHeight`: 6 + level * 22 rounded to whole dp. */
fun threadVoiceBarHeightDp(level: Float): Float =
    round(6f + level.coerceIn(0f, 1f) * 22f)

/** RN `bucketVoiceWaveformByMax`. */
fun bucketThreadVoiceWaveform(values: List<Float>, size: Int): List<Float> {
    if (size <= 0) return emptyList()
    if (values.isEmpty()) return List(size) { THREAD_VOICE_WAVE_MIN_LEVEL }
    return List(size) { index ->
        val start = (index.toLong() * values.size / size).toInt().coerceIn(0, values.size - 1)
        val rawEnd = ((index + 1).toLong() * values.size / size).toInt()
        val end = max(start + 1, rawEnd).coerceIn(start + 1, values.size)
        var peak = THREAD_VOICE_WAVE_MIN_LEVEL
        for (i in start until end) {
            peak = max(peak, values[i].coerceIn(THREAD_VOICE_WAVE_MIN_LEVEL, 1f))
        }
        peak
    }
}

/** Deterministic fixture waveform (no microphone): varied 48-bar profile. */
fun threadFixtureVoiceWaveform(
    size: Int = THREAD_VOICE_WAVE_BAR_COUNT,
    seed: Int = 7,
): List<Float> = List(size) { index ->
    val raw = sin(seed * 1.7 + index * 0.55) * 0.34 +
        cos(seed * 0.9 + index * 0.23) * 0.34 +
        0.34
    raw.toFloat().coerceIn(THREAD_VOICE_WAVE_MIN_LEVEL, 1f)
}

fun threadVoiceBars(values: List<Float>): List<Float> =
    if (values.isEmpty()) {
        List(THREAD_VOICE_WAVE_BAR_COUNT) { THREAD_VOICE_WAVE_MIN_LEVEL }
    } else {
        bucketThreadVoiceWaveform(values, THREAD_VOICE_WAVE_BAR_COUNT)
    }

// ---------------------------------------------------------------------------
// Emoji panel insertion
// ---------------------------------------------------------------------------

fun insertThreadEmoji(draft: String, emoji: String): String =
    clampThreadDraft(draft + emoji)

// ---------------------------------------------------------------------------
// Composer photo strip (RN `chat_compose_image_strip.tsx` + `message_images.ts`)
// ---------------------------------------------------------------------------

const val THREAD_MAX_DRAFT_IMAGES: Int = 10
const val THREAD_COMPOSE_IMAGE_SIZE_DP: Float = 56f
const val THREAD_COMPOSE_IMAGE_GAP_DP: Float = 5f
const val THREAD_COMPOSE_IMAGE_RADIUS_DP: Float = 10f
const val THREAD_COMPOSE_IMAGE_REMOVE_DP: Float = 20f

fun threadCanAddDraftImage(images: List<ThreadDraftImage>): Boolean =
    images.size < THREAD_MAX_DRAFT_IMAGES

fun threadDraftImageAdd(
    images: List<ThreadDraftImage>,
    image: ThreadDraftImage,
): List<ThreadDraftImage> =
    if (images.size >= THREAD_MAX_DRAFT_IMAGES) images else images + image

fun threadDraftImageRemove(images: List<ThreadDraftImage>, index: Int): List<ThreadDraftImage> =
    if (index !in images.indices) images else images.filterIndexed { i, _ -> i != index }

fun threadDraftImageNextId(images: List<ThreadDraftImage>, nowMillis: Long): String {
    var counter = 0
    var id = "draft-image-$nowMillis-0"
    val used = images.map { it.id }.toSet()
    while (id in used) {
        counter += 1
        id = "draft-image-$nowMillis-$counter"
    }
    return id
}

// ---------------------------------------------------------------------------
// Image collage (RN `chat_message_image_collage.tsx` + `feed_post_images.tsx`)
// ---------------------------------------------------------------------------

const val THREAD_COLLAGE_MAX_ITEMS: Int = 10
const val THREAD_COLLAGE_ROW_HEIGHT_DP: Float = 75f
const val THREAD_COLLAGE_GAP_DP: Float = 5f

data class ThreadCollageCell(
    val xDp: Float,
    val yDp: Float,
    val widthDp: Float,
    val heightDp: Float,
)

/** RN `messageCollageHeight`. */
fun threadCollageHeightDp(
    count: Int,
    rowHeightDp: Float = THREAD_COLLAGE_ROW_HEIGHT_DP,
    gapDp: Float = THREAD_COLLAGE_GAP_DP,
): Float {
    val clamped = min(count, THREAD_COLLAGE_MAX_ITEMS)
    if (clamped <= 1) return 0f
    if (clamped == 2 || clamped == 3) return rowHeightDp * 2f
    if (clamped == 4) return rowHeightDp * 2f + gapDp
    val restRows = ceil((clamped - 2) / 2.0).toInt()
    return rowHeightDp * 2f + gapDp + restRows * rowHeightDp + (restRows - 1) * gapDp
}

/** RN `FeedPostImages` collage cell boxes for message mode at [widthDp]. */
fun threadCollageCells(
    widthDp: Float,
    count: Int,
    rowHeightDp: Float = THREAD_COLLAGE_ROW_HEIGHT_DP,
    gapDp: Float = THREAD_COLLAGE_GAP_DP,
): List<ThreadCollageCell> {
    val clamped = min(count, THREAD_COLLAGE_MAX_ITEMS)
    if (clamped <= 0) return emptyList()
    if (clamped == 1) {
        return listOf(ThreadCollageCell(0f, 0f, widthDp, rowHeightDp * 2f))
    }
    if (clamped == 2) {
        val cellWidth = floor((widthDp - gapDp) / 2f)
        val cellHeight = rowHeightDp * 2f
        return listOf(
            ThreadCollageCell(0f, 0f, cellWidth, cellHeight),
            ThreadCollageCell(cellWidth + gapDp, 0f, cellWidth, cellHeight),
        )
    }
    if (clamped == 3) {
        val leftWidth = floor((widthDp - gapDp) * 2f / 3f)
        val rightWidth = floor((widthDp - gapDp) / 3f)
        val totalHeight = rowHeightDp * 2f
        val rightHeight = floor((totalHeight - gapDp) / 2f)
        return listOf(
            ThreadCollageCell(0f, 0f, leftWidth, totalHeight),
            ThreadCollageCell(leftWidth + gapDp, 0f, rightWidth, rightHeight),
            ThreadCollageCell(leftWidth + gapDp, rightHeight + gapDp, rightWidth, rightHeight),
        )
    }
    if (clamped == 4) {
        val cellWidth = floor((widthDp - gapDp) / 2f)
        val cellHeight = rowHeightDp
        return List(4) { index ->
            val col = index % 2
            val row = index / 2
            ThreadCollageCell(
                xDp = col * (cellWidth + gapDp),
                yDp = row * (cellHeight + gapDp),
                widthDp = cellWidth,
                heightDp = cellHeight,
            )
        }
    }
    val cellWidth = floor((widthDp - gapDp) / 2f)
    val topHeight = rowHeightDp * 2f
    val cells = ArrayList<ThreadCollageCell>(clamped)
    cells += ThreadCollageCell(0f, 0f, cellWidth, topHeight)
    cells += ThreadCollageCell(cellWidth + gapDp, 0f, cellWidth, topHeight)
    for (index in 2 until clamped) {
        val restIndex = index - 2
        val col = restIndex % 2
        val row = restIndex / 2
        cells += ThreadCollageCell(
            xDp = col * (cellWidth + gapDp),
            yDp = topHeight + gapDp + row * (rowHeightDp + gapDp),
            widthDp = cellWidth,
            heightDp = rowHeightDp,
        )
    }
    return cells
}

// ---------------------------------------------------------------------------
// Group fixture defaults
// ---------------------------------------------------------------------------

object ThreadGroupFixture {
    const val Title: String = "Flora Дизайн"
    const val DraftTitle: String = "Flora Дизайн 2"
    const val MeUserUuid: String = "00000000-0000-4000-8000-000000000599"
    const val MemberKonstantin: String = ThreadFixture.KonstantinUserUuid
    const val MemberTest: String = MessagesFixture.TestUserUuid
    const val MemberMentos: String = MessagesFixture.MentosUserUuid
    const val CandidateDashulya: String = MessagesFixture.DashulyaUserUuid

    fun members(): List<ThreadGroupMember> = listOf(
        ThreadGroupMember(
            userUuid = MemberKonstantin,
            username = "konstantin",
            displayName = "Константин",
        ),
        ThreadGroupMember(
            userUuid = MemberTest,
            username = "test123",
            displayName = "test123",
        ),
        ThreadGroupMember(
            userUuid = MemberMentos,
            username = "mentos",
            displayName = "Mentos",
        ),
        ThreadGroupMember(
            userUuid = MeUserUuid,
            username = "egor",
            displayName = "Егор",
            isMe = true,
        ),
    )

    fun candidates(): List<ThreadGroupMember> = listOf(
        ThreadGroupMember(
            userUuid = CandidateDashulya,
            username = "dashulya",
            displayName = "Дашуля",
        ),
        ThreadGroupMember(
            userUuid = "00000000-0000-4000-8000-000000000598",
            username = "dina_ozerskih",
            displayName = "Дина Озерских",
        ),
    )

    fun info(): ThreadGroupInfo = ThreadGroupInfo(
        title = Title,
        members = members(),
        isCreator = true,
        addCandidates = candidates(),
    )
}

/** Local voice composer state (`useMessageComposeVoice` + `useVoiceRecorder` subset). */
@Immutable
data class ThreadVoiceState(
    val active: Boolean = false,
    val recording: Boolean = false,
    val elapsedMs: Long = 0L,
    val canSend: Boolean = false,
    val waveform: List<Float> = emptyList(),
)
