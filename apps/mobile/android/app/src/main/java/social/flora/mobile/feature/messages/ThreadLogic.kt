package social.flora.mobile.feature.messages

import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.GregorianCalendar
import java.util.Locale
import java.util.TimeZone
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

const val THREAD_GRID_DP: Float = 15f
const val THREAD_GRID_FINE_DP: Float = 5f
const val THREAD_BUBBLE_RADIUS_DP: Float = 18f
const val THREAD_BUBBLE_TAIL_RADIUS_DP: Float = 6f
const val THREAD_BUBBLE_ROW_GAP_DP: Float = 15f
const val THREAD_BUBBLE_PADDING_H_DP: Float = 15f
const val THREAD_BUBBLE_PADDING_V_DP: Float = 10f
const val THREAD_BUBBLE_FONT_SIZE: Int = 15
const val THREAD_BUBBLE_LINE_HEIGHT_DP: Float = 25f
const val THREAD_BUBBLE_TIME_FONT_SIZE: Int = 12
const val THREAD_BUBBLE_TIME_LINE_HEIGHT_DP: Float = 18f
const val THREAD_BUBBLE_TIME_OPACITY: Float = 0.85f
const val THREAD_TIME_INLINE_GAP_DP: Float = 15f
const val THREAD_RECEIPT_WIDTH_DP: Float = 18f
const val THREAD_RECEIPT_HEIGHT_DP: Float = 15f
const val THREAD_RECEIPT_MARGIN_DP: Float = 10f
const val THREAD_RECEIPT_RESERVE_DP: Float = 28f
const val THREAD_RECEIPT_SENDING_SIZE_SP: Int = 13
const val THREAD_RECEIPT_CHECK_SIZE_SP: Int = 15
const val THREAD_RECEIPT_READ_OFFSET_DP: Float = 3f
const val THREAD_PEER_AVATAR_DP: Float = 45f
const val THREAD_PEER_INSET_DP: Float = 60f
const val THREAD_BUBBLE_MAX_WIDTH_RATIO: Double = 0.78
const val THREAD_PHOTO_BUBBLE_WIDTH_DP: Float = 300f
const val THREAD_SINGLE_IMAGE_MAX_HEIGHT_DP: Float = 360f
const val THREAD_VOICE_BUBBLE_WIDTH_DP: Float = 375f
const val THREAD_DEFAULT_IMAGE_RATIO: Float = 4f / 3f
const val THREAD_BELOW_META_GAP_DP: Float = 2f
const val THREAD_BELOW_RECEIPT_SHIFT_DP: Float = 5f
const val THREAD_META_MIN_HEIGHT_DP: Float = 18f
const val THREAD_MEASURE_ROUNDING_GUARD: Float = 2f
const val THREAD_HEADER_HEIGHT_DP: Float = 120f
const val THREAD_HEADER_AVATAR_DP: Float = 45f
const val THREAD_HEADER_SIDE_DP: Float = 15f
const val THREAD_HEADER_BACK_DP: Float = 30f
const val THREAD_HEADER_BACK_MARGIN_DP: Float = 5f
const val THREAD_HEADER_MORE_DP: Float = 45f
const val THREAD_HEADER_GLYPH_DP: Float = 24f
const val THREAD_COMPOSE_FIELD_MIN_HEIGHT_DP: Float = 45f
const val THREAD_COMPOSE_FIELD_BORDER_DP: Float = 1f
const val THREAD_COMPOSE_BTN_DP: Float = 28f
const val THREAD_COMPOSE_FIELD_PADDING_H_DP: Float = 14f
const val THREAD_COMPOSE_FIELD_GAP_DP: Float = 10f
const val THREAD_COMPOSE_RADIUS_DP: Float = 12f
const val THREAD_COMPOSE_SHELL_PADDING_DP: Float = 15f
const val THREAD_COMPOSE_INPUT_LINE_HEIGHT_DP: Float = 22f
const val THREAD_COMPOSE_INPUT_PADDING_V_DP: Float = 10.5f
const val THREAD_COMPOSE_MAX_LINES: Int = 6
const val THREAD_COMPOSE_ICON_EMOJI_SP: Int = 20
const val THREAD_COMPOSE_ICON_ATTACH_SP: Int = 24
const val THREAD_COMPOSE_ICON_MIC_SP: Int = 20
const val THREAD_COMPOSE_ICON_SEND_SP: Int = 18
const val THREAD_COMPOSE_MAX_LENGTH: Int = 4000
const val THREAD_NAV_INSET_DP: Float = 48f
const val THREAD_IME_FIXTURE_INSET_DP: Float = 342f
const val THREAD_CURSOR_WIDTH_DP: Float = 2f
const val THREAD_CURSOR_OFFSET_Y_DP: Float = 38f / 3f
const val THREAD_CURSOR_HEIGHT_DP: Float = 53f / 3f
const val THREAD_BODY_TEXT_SHIFT_DP: Float = 11f / 3f
const val THREAD_TIME_TEXT_SHIFT_DP: Float = 2f
const val THREAD_PLACEHOLDER_SHIFT_DP: Float = 2f
const val THREAD_COMPOSER_ICON_SHIFT_X_DP: Float = 0f
const val THREAD_COMPOSER_EMOJI_SHIFT_Y_DP: Float = -1f / 3f
const val THREAD_COMPOSER_ATTACH_SHIFT_Y_DP: Float = 0f
const val THREAD_COMPOSER_SEND_SHIFT_Y_DP: Float = 0f
const val THREAD_COMPOSER_MIC_SHIFT_Y_DP: Float = -1f / 3f
const val THREAD_LAST_SEEN_DAYS: Long = 22L

// Reply quote (`chat_message_reply_quote.tsx`): paddingV 10×2 + two 17 dp lines
// + 1 dp gap = 55 dp, plus 10 dp bottom margin = 65 dp total.
const val THREAD_REPLY_QUOTE_HEIGHT_DP: Float = 65f
const val THREAD_REPLY_QUOTE_INNER_HEIGHT_DP: Float = 55f
const val THREAD_REPLY_QUOTE_MARGIN_DP: Float = 10f

// Voice message card (`chat_voice_message_card.tsx` / `chat_message_bubble.tsx`).
const val THREAD_VOICE_ONLY_HEIGHT_DP: Float = 72f
const val THREAD_VOICE_ONLY_PADDING_V_DP: Float = 13.5f
const val THREAD_VOICE_CARD_HEIGHT_DP: Float = 45f
const val THREAD_VOICE_PLAY_DP: Float = 30f
const val THREAD_VOICE_WAVE_HEIGHT_DP: Float = 30f
const val THREAD_VOICE_ROW_HEIGHT_DP: Float = 15f
const val THREAD_VOICE_CAPTION_PADDING_V_DP: Float = 6f
const val THREAD_VOICE_CAPTION_INNER_GAP_DP: Float = 5f
const val THREAD_VOICE_CAPTION_TOP_GAP_DP: Float = 5f
const val THREAD_VOICE_CAPTION_TOP_DP: Float = 67f

private const val DAY_MS: Long = 86_400_000L
private const val MINUTE_MS: Long = 60_000L

/** Body text resolved like RN `ChatMessageBubble` (decrypt placeholders included). */
fun threadBubbleBody(message: ThreadMessage, copy: ThreadCopy): String = when (message.decryptState) {
    ThreadDecryptState.DECRYPTING -> copy.decrypting
    ThreadDecryptState.FAILED -> copy.decryptFailed
    ThreadDecryptState.UNAVAILABLE -> copy.decryptUnavailable
    ThreadDecryptState.OK -> message.text
}

/** Bubble states that are final for one row: decrypted content or a closed legacy-unreadable verdict. */
internal fun threadDecryptStateTerminal(state: ThreadDecryptState): Boolean =
    state == ThreadDecryptState.OK || state == ThreadDecryptState.UNAVAILABLE

fun threadBubbleHasCaption(message: ThreadMessage, copy: ThreadCopy): Boolean =
    threadBubbleBody(message, copy).trim().isNotEmpty()

/** RN `messageDeliveryState` + local failed echo. */
fun threadDeliveryState(message: ThreadMessage): ThreadDeliveryState? {
    if (!message.isFromMe) return null
    return when (message.sendStatus) {
        ThreadSendStatus.SENDING -> ThreadDeliveryState.SENDING
        ThreadSendStatus.FAILED -> ThreadDeliveryState.FAILED
        null -> if (message.isRead) ThreadDeliveryState.READ else ThreadDeliveryState.SENT
    }
}

/** Peer decrypting messages are cut from the feed (RN `isVisible`). */
fun threadMessageVisible(message: ThreadMessage): Boolean =
    message.isFromMe || message.decryptState != ThreadDecryptState.DECRYPTING

/** RN `peerSenderKey`: normalized author, empty bucket stays separate. */
fun threadPeerSenderKey(message: ThreadMessage): String =
    message.senderUserUuid?.trim()?.lowercase(Locale.ROOT).orEmpty()

/**
 * RN `buildThreadListItems` over chronological (oldest-first) messages: peer
 * runs split on author change, the newest visible message carries the avatar.
 * Returns rows in the same oldest-first order.
 */
fun buildThreadRows(
    messagesOldestFirst: List<ThreadMessage>,
    isVisible: (ThreadMessage) -> Boolean = ::threadMessageVisible,
): List<ThreadRow> {
    val rows = ArrayList<ThreadRow>(messagesOldestFirst.size)
    var i = 0
    while (i < messagesOldestFirst.size) {
        val head = messagesOldestFirst[i]
        if (head.isFromMe) {
            if (isVisible(head)) rows.add(ThreadRow.Own(head))
            i += 1
            continue
        }
        val groupKey = head.id
        val runSender = threadPeerSenderKey(head)
        val visibleInRun = ArrayList<ThreadMessage>()
        while (i < messagesOldestFirst.size && !messagesOldestFirst[i].isFromMe) {
            val current = messagesOldestFirst[i]
            if (threadPeerSenderKey(current) != runSender) break
            if (isVisible(current)) visibleInRun.add(current)
            i += 1
        }
        visibleInRun.forEachIndexed { index, message ->
            rows.add(
                ThreadRow.Peer(
                    message = message,
                    groupKey = groupKey,
                    isGroupTail = index == visibleInRun.lastIndex,
                ),
            )
        }
    }
    return rows
}

/** Newest-first rows for the inverted thread list. */
fun buildThreadRowsNewestFirst(
    messagesOldestFirst: List<ThreadMessage>,
    isVisible: (ThreadMessage) -> Boolean = ::threadMessageVisible,
): List<ThreadRow> = buildThreadRows(messagesOldestFirst, isVisible).asReversed()

/** RN `threadPeerDisplayName`: display name, handle, localized fallback. */
fun threadPeerDisplayName(peer: ThreadPeer, fallback: String): String =
    peer.resolvedName.ifEmpty { fallback }

/** Real-mode thread peer mapped from its `MessagesConversation` row. */
fun threadPeerFromConversation(conversation: MessagesConversation): ThreadPeer = ThreadPeer(
    conversationUuid = conversation.conversationUuid,
    userUuid = conversation.otherUserUuid,
    username = conversation.otherUsername,
    displayName = conversation.otherDisplayName,
    avatarUuid = conversation.otherAvatarUuid,
    isOnline = conversation.otherUserIsOnline,
    lastSeenAt = conversation.otherUserLastSeenAt,
    accountBlocked = conversation.otherAccountBlocked,
)

// ---------------------------------------------------------------------------
// Thread page merge, decryption targets and progressive apply
// ---------------------------------------------------------------------------

/**
 * Merges the cached and fresh oldest-first thread pages by `messageUuid`: the fresh DTO wins for
 * duplicates, cached-only rows stay in their original order and fresh-only rows keep the fresh
 * order. The fresh cursor is authoritative.
 */
fun mergeThreadPages(
    cached: ThreadMessagesPage?,
    fresh: ThreadMessagesPage?,
): ThreadMessagesPage? {
    if (cached == null) return fresh
    if (fresh == null) return cached
    if (cached === fresh) return fresh
    val freshById = HashMap<String, ThreadMessageDto>(fresh.items.size)
    for (dto in fresh.items) freshById[dto.messageUuid] = dto
    val seen = HashSet<String>(cached.items.size + fresh.items.size)
    val merged = ArrayList<ThreadMessageDto>(cached.items.size + fresh.items.size)
    for (dto in cached.items) {
        if (!seen.add(dto.messageUuid)) continue
        merged += freshById[dto.messageUuid] ?: dto
    }
    for (dto in fresh.items) {
        if (seen.add(dto.messageUuid)) merged += dto
    }
    return ThreadMessagesPage(items = merged, nextCursor = fresh.nextCursor)
}

/**
 * FSCP wire rows of [page] that still need a real receive call, in page order.
 *
 * Message ids already resolved by the screen (decrypted or permanently unreadable) and wires already
 * opened by the process received cache or an earlier pass stay out, so cached + fresh pages never
 * decrypt the same row twice; plaintext (non-FSCP) rows never enter the receive path.
 */
fun threadDecryptTargets(
    page: ThreadMessagesPage,
    decryptedMessageUuids: Set<String>,
    decryptedWires: Set<String>,
): List<ThreadMessageDto> {
    val targets = ArrayList<ThreadMessageDto>(page.items.size)
    for (dto in page.items) {
        val wire = dto.encryptedPayload.trim()
        if (!fscpIsWire(wire)) continue
        if (dto.messageUuid in decryptedMessageUuids) continue
        if (wire in decryptedWires) continue
        targets += dto
    }
    return targets
}

/** First peer sender UUID of [page], used when the route/cached peer was unknown. */
fun threadPagePeerUuid(page: ThreadMessagesPage): String =
    page.items.firstOrNull { !it.isFromMe && it.senderUserUuid.isNotBlank() }
        ?.senderUserUuid
        .orEmpty()

/** Maps one FSCP receive outcome to the rendered thread row, keeping the existing placeholders. */
fun threadMessageFromOutcome(
    dto: ThreadMessageDto,
    outcome: FscpReceiveUiOutcome,
): ThreadMessage {
    val base = ThreadFixture.messageFromDto(dto)
    if (outcome is FscpReceiveUiOutcome.Unreadable) {
        return base.copy(decryptState = ThreadDecryptState.UNAVAILABLE)
    }
    if (outcome !is FscpReceiveUiOutcome.Opened) {
        return base.copy(decryptState = ThreadDecryptState.FAILED)
    }
    val images = outcome.images.map { image ->
        ThreadImageBlock(
            ratio = THREAD_DEFAULT_IMAGE_RATIO,
            assetUuid = image.assetUuid,
            contentType = image.contentType,
            encryption = image.encryption,
        )
    }
    val voice = outcome.voices.firstOrNull()
    return if (outcome.text != null || images.isNotEmpty() || voice != null) {
        base.copy(
            text = outcome.text.orEmpty(),
            kind = when {
                images.isNotEmpty() -> ThreadMessageKind.PHOTO
                voice != null -> ThreadMessageKind.VOICE
                else -> ThreadMessageKind.TEXT
            },
            images = images,
            voiceDurationMs = voice?.durationMs,
            voiceWaveform = voice?.waveform.orEmpty(),
            voice = voice,
            decryptState = ThreadDecryptState.OK,
        )
    } else {
        base.copy(decryptState = ThreadDecryptState.FAILED)
    }
}

/** Replaces one row by `id` in place so the oldest-first order and newest-first rows stay stable. */
fun applyThreadMessage(
    messages: List<ThreadMessage>,
    updated: ThreadMessage,
): List<ThreadMessage> {
    val index = messages.indexOfFirst { it.id == updated.id }
    if (index < 0) return messages
    if (messages[index] == updated) return messages
    val next = ArrayList<ThreadMessage>(messages.size)
    next.addAll(messages)
    next[index] = updated
    return next
}

/**
 * Publishes [pageMessages] placeholders over [current]: rows already decrypted or optimistically
 * sent keep their content/local state while fresh metadata is applied, and rows missing from the
 * page (local sends) stay at the end. Page order is preserved.
 */
fun mergeThreadMessages(
    current: List<ThreadMessage>,
    pageMessages: List<ThreadMessage>,
): List<ThreadMessage> {
    if (pageMessages.isEmpty()) return current
    val existingById = HashMap<String, ThreadMessage>(current.size)
    for (message in current) existingById[message.id] = message
    val pageIds = HashSet<String>(pageMessages.size)
    val merged = ArrayList<ThreadMessage>(pageMessages.size + current.size)
    for (placeholder in pageMessages) {
        if (!pageIds.add(placeholder.id)) continue
        val existing = existingById[placeholder.id]
        merged += when {
            existing == null -> placeholder
            threadDecryptStateTerminal(existing.decryptState) || existing.sendStatus != null ->
                existing.copy(
                    isFromMe = placeholder.isFromMe,
                    createdAt = placeholder.createdAt,
                    senderUserUuid = placeholder.senderUserUuid,
                    isRead = placeholder.isRead,
                )
            else -> placeholder
        }
    }
    for (message in current) {
        if (message.id !in pageIds) merged += message
    }
    return merged
}

/**
 * Decrypts [targets] strictly in order off the caller's thread, reporting every ready row through
 * [onDecrypted] on the caller's context as soon as it is mapped. The sequential loop preserves the
 * FSCP receive (ratchet/replay) order; JSON/crypto/Keystore work stays off the caller's thread.
 */
internal suspend fun decryptThreadTargetsProgressively(
    targets: List<ThreadMessageDto>,
    receiveWire: suspend (ThreadMessageDto) -> FscpReceiveUiOutcome,
    onDecrypted: (ThreadMessageDto, ThreadMessage) -> Unit,
    dispatcher: CoroutineDispatcher = Dispatchers.Default,
): List<ThreadMessage> {
    if (targets.isEmpty()) return emptyList()
    val decrypted = ArrayList<ThreadMessage>(targets.size)
    for (dto in targets) {
        val message = withContext(dispatcher) {
            threadMessageFromOutcome(dto, receiveWire(dto))
        }
        decrypted += message
        onDecrypted(dto, message)
    }
    return decrypted
}

/**
 * One decrypt pass of the thread page: gated on the settled FSCP check, skips rows/wires already
 * resolved by earlier passes and publishes every row progressively. Decrypted and permanently
 * unreadable rows are recorded as resolved; transient failures stay retryable (their ids/wires
 * are not marked) and keep the failed placeholder.
 */
internal suspend fun decryptThreadPage(
    page: ThreadMessagesPage,
    fscpChecking: Boolean,
    decryptedMessageUuids: MutableSet<String>,
    decryptedWires: MutableSet<String>,
    receiveWire: suspend (ThreadMessageDto) -> FscpReceiveUiOutcome,
    onMessage: (ThreadMessage) -> Unit,
    dispatcher: CoroutineDispatcher = Dispatchers.Default,
): List<ThreadMessage> {
    if (fscpChecking) return emptyList()
    val targets = threadDecryptTargets(page, decryptedMessageUuids, decryptedWires)
    if (targets.isEmpty()) return emptyList()
    return decryptThreadTargetsProgressively(
        targets = targets,
        receiveWire = receiveWire,
        onDecrypted = { dto, message ->
            if (threadDecryptStateTerminal(message.decryptState)) {
                decryptedMessageUuids += message.id
                val wire = dto.encryptedPayload.trim()
                if (wire.isNotEmpty()) decryptedWires += wire
            }
            onMessage(message)
        },
        dispatcher = dispatcher,
    )
}

/**
 * Loads the thread page for the screen without gating on FSCP checks or the network conversations
 * refresh: the cached page (if any) is published first and clears `loading` immediately, the fresh
 * page is requested with the known peer and merged by [mergeThreadPages], while the conversations
 * refresh and `markConversationRead` run in [scope] after the first published page.
 */
internal suspend fun loadThreadPage(
    conversationUuid: String,
    knownPeer: ThreadPeer,
    cachedPage: ThreadMessagesPage?,
    fetchConversations: suspend () -> MessagesConversationsPage?,
    fetchMessages: suspend (otherUserUuid: String?) -> ThreadMessagesPage?,
    markRead: suspend () -> Boolean,
    scope: CoroutineScope,
    onPeer: (ThreadPeer) -> Unit,
    onPage: suspend (ThreadMessagesPage) -> Unit,
    onLoading: (Boolean) -> Unit,
    onError: (Boolean) -> Unit,
    onReadMarked: () -> Unit,
): ThreadMessagesPage? {
    onError(false)
    onLoading(true)
    scope.launch {
        val conversations = try {
            fetchConversations()
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            null
        }
        if (conversations == null) return@launch
        val conversation = conversations.items.firstOrNull {
            it.conversationUuid == conversationUuid
        } ?: return@launch
        val merged = threadPeerMergeSeeded(knownPeer, threadPeerFromConversation(conversation))
        if (merged != knownPeer) onPeer(merged)
    }
    var merged: ThreadMessagesPage? = null
    var readStarted = false
    suspend fun publish(page: ThreadMessagesPage) {
        onPage(page)
        if (!readStarted && page.items.isNotEmpty()) {
            readStarted = true
            scope.launch {
                val marked = try {
                    markRead()
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    false
                }
                if (marked) onReadMarked()
            }
        }
    }
    if (cachedPage != null) {
        merged = cachedPage
        publish(cachedPage)
        onLoading(false)
    }
    val fresh = try {
        fetchMessages(knownPeer.userUuid.trim().takeIf { it.isNotEmpty() })
    } catch (cancelled: CancellationException) {
        throw cancelled
    } catch (_: Exception) {
        null
    }
    if (fresh != null) {
        val next = mergeThreadPages(merged, fresh) ?: fresh
        if (next != merged) {
            merged = next
            publish(next)
        }
    } else if (merged == null) {
        onError(true)
    }
    if (cachedPage == null) onLoading(false)
    return merged
}

// ---------------------------------------------------------------------------
// Time and presence formatting
// ---------------------------------------------------------------------------

private val ISO_PATTERNS: List<String> = listOf(
    "yyyy-MM-dd'T'HH:mm:ss.SSSXXX",
    "yyyy-MM-dd'T'HH:mm:ssXXX",
    "yyyy-MM-dd'T'HH:mm:ss.SSS'Z'",
    "yyyy-MM-dd'T'HH:mm:ss'Z'",
    "yyyy-MM-dd'T'HH:mm:ss.SSS",
    "yyyy-MM-dd'T'HH:mm:ss",
)

/**
 * Formats epoch millis like JS `Date.prototype.toISOString()`: `YYYY-MM-DDTHH:MM:SS.sssZ`.
 *
 * The exact millisecond form is FSCP v2 §8 `createdAt` (envelope and plaintext) and the local
 * echo format the RN client writes into the wire (`new Date().toISOString()`).
 */
fun formatThreadIsoUtc(millis: Long): String =
    SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'", Locale.US).apply {
        timeZone = TimeZone.getTimeZone("UTC")
    }.format(Date(millis))

/** Parses ISO timestamps like JS `Date.parse`; returns null for invalid input. */
fun parseThreadIsoMillis(iso: String?): Long? {
    val raw = iso?.trim().orEmpty()
    if (raw.isEmpty()) return null
    for (pattern in ISO_PATTERNS) {
        val parsed = runCatching {
            SimpleDateFormat(pattern, Locale.US).apply {
                isLenient = false
                timeZone = TimeZone.getTimeZone("UTC")
            }.parse(raw)
        }.getOrNull()
        if (parsed != null) return parsed.time
    }
    return null
}

private fun sameLocalDay(aMs: Long, bMs: Long, zone: TimeZone): Boolean {
    val ca = GregorianCalendar(zone, Locale.US).apply { timeInMillis = aMs }
    val cb = GregorianCalendar(zone, Locale.US).apply { timeInMillis = bMs }
    return ca.get(Calendar.YEAR) == cb.get(Calendar.YEAR) &&
        ca.get(Calendar.DAY_OF_YEAR) == cb.get(Calendar.DAY_OF_YEAR)
}

private val RU_SHORT_MONTHS: List<String> = listOf(
    "янв.", "февр.", "мар.", "апр.", "мая", "июн.",
    "июл.", "авг.", "сент.", "окт.", "нояб.", "дек.",
)
private val EN_SHORT_MONTHS: List<String> = listOf(
    "Jan", "Feb", "Mar", "Apr", "May", "Jun",
    "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
)
private val AR_SHORT_MONTHS: List<String> = listOf(
    "يناير", "فبراير", "مارس", "أبريل", "مايو", "يونيو",
    "يوليو", "أغسطس", "سبتمبر", "أكتوبر", "نوفمبر", "ديسمبر",
)

private fun shortMonth(language: String, monthIndex: Int): String = when (language) {
    "en" -> EN_SHORT_MONTHS[monthIndex]
    "ar" -> AR_SHORT_MONTHS[monthIndex]
    else -> RU_SHORT_MONTHS[monthIndex]
}

/** RN `formatChatTime`: «HH:mm» today, «вчера» yesterday, short day+month otherwise. */
fun formatThreadBubbleTime(
    iso: String?,
    nowMillis: Long,
    language: String = "ru",
    yesterdayLabel: String = "вчера",
    zone: TimeZone = TimeZone.getDefault(),
): String {
    if (iso.isNullOrEmpty()) return ""
    val millis = parseThreadIsoMillis(iso) ?: return "…"
    if (sameLocalDay(millis, nowMillis, zone)) {
        val calendar = GregorianCalendar(zone, Locale.US).apply { timeInMillis = millis }
        val hour = calendar.get(Calendar.HOUR_OF_DAY)
        val minute = calendar.get(Calendar.MINUTE)
        return String.format(Locale.US, "%02d:%02d", hour, minute)
    }
    if (sameLocalDay(millis, nowMillis - DAY_MS, zone)) return yesterdayLabel
    val calendar = GregorianCalendar(zone, Locale.US).apply { timeInMillis = millis }
    val day = calendar.get(Calendar.DAY_OF_MONTH)
    val month = shortMonth(language, calendar.get(Calendar.MONTH))
    return if (language == "en") "$month $day" else "$day $month"
}

private fun calendarMonthDiff(fromMs: Long, toMs: Long, zone: TimeZone): Int {
    val from = GregorianCalendar(zone, Locale.US).apply { timeInMillis = fromMs }
    val to = GregorianCalendar(zone, Locale.US).apply { timeInMillis = toMs }
    var months = (to.get(Calendar.YEAR) - from.get(Calendar.YEAR)) * 12 +
        (to.get(Calendar.MONTH) - from.get(Calendar.MONTH))
    if (to.get(Calendar.DAY_OF_MONTH) < from.get(Calendar.DAY_OF_MONTH)) months -= 1
    return max(0, months)
}

private fun calendarYearDiff(fromMs: Long, toMs: Long, zone: TimeZone): Int {
    val from = GregorianCalendar(zone, Locale.US).apply { timeInMillis = fromMs }
    val to = GregorianCalendar(zone, Locale.US).apply { timeInMillis = toMs }
    var years = to.get(Calendar.YEAR) - from.get(Calendar.YEAR)
    val fromMonth = from.get(Calendar.MONTH)
    val toMonth = to.get(Calendar.MONTH)
    if (toMonth < fromMonth || (toMonth == fromMonth && to.get(Calendar.DAY_OF_MONTH) < from.get(Calendar.DAY_OF_MONTH))) {
        years -= 1
    }
    return max(0, years)
}

/** Relative presence label of the thread header (RN `formatWasOnlineRu` branches). */
sealed interface ThreadPresence {
    data object Typing : ThreadPresence
    data object Online : ThreadPresence
    data class Ago(val key: String, val count: Int? = null) : ThreadPresence
    data object Offline : ThreadPresence
}

fun threadPresence(
    isOnline: Boolean,
    lastSeenAt: String?,
    nowMillis: Long,
    isTyping: Boolean = false,
    zone: TimeZone = TimeZone.getDefault(),
): ThreadPresence {
    if (isTyping) return ThreadPresence.Typing
    if (isOnline) return ThreadPresence.Online
    val seenMs = parseThreadIsoMillis(lastSeenAt) ?: return ThreadPresence.Offline
    var diff = nowMillis - seenMs
    if (diff < 0) diff = 0
    val min = diff / MINUTE_MS
    val days = diff / DAY_MS

    if (min < 1) return ThreadPresence.Ago("mobile.time.just_now")
    if (min < 2) return ThreadPresence.Ago("mobile.time.minute_ago")
    if (min <= 59) return ThreadPresence.Ago("mobile.time.minutes_ago", min.toInt())

    if (min < 120) return ThreadPresence.Ago("mobile.time.hour_ago")

    val hours = min / 60
    if (hours <= 23) return ThreadPresence.Ago("mobile.time.hours_ago", hours.toInt())

    if (days == 1L) return ThreadPresence.Ago("mobile.time.day_ago")
    if (days in 2L..6L) return ThreadPresence.Ago("mobile.time.days_ago", days.toInt())
    if (days in 7L..13L) return ThreadPresence.Ago("mobile.time.week_ago")
    if (days in 14L..20L) return ThreadPresence.Ago("mobile.time.weeks_ago", 2)
    if (days in 21L..27L) return ThreadPresence.Ago("mobile.time.weeks_ago", 3)
    if (days in 28L..34L) return ThreadPresence.Ago("mobile.time.weeks_ago", 4)

    val monthDiff = calendarMonthDiff(seenMs, nowMillis, zone)
    val yearDiff = calendarYearDiff(seenMs, nowMillis, zone)
    if (yearDiff >= 2) return ThreadPresence.Ago("mobile.time.years_ago", yearDiff)
    if (yearDiff == 1 && monthDiff >= 13) return ThreadPresence.Ago("mobile.time.year_ago")
    if (monthDiff == 12) return ThreadPresence.Ago("mobile.time.months_ago", 12)
    if (monthDiff in 2..11) return ThreadPresence.Ago("mobile.time.months_ago", monthDiff)
    if (monthDiff == 1) return ThreadPresence.Ago("mobile.time.month_ago")
    if (yearDiff == 1) return ThreadPresence.Ago("mobile.time.year_ago")

    if (days >= 35L) return ThreadPresence.Ago("mobile.time.month_ago")
    return ThreadPresence.Ago("mobile.time.days_ago", days.toInt())
}

// ---------------------------------------------------------------------------
// Bubble layout (RN `message_bubble_layout.ts` + `message_media_geometry.ts`)
// ---------------------------------------------------------------------------

data class ThreadSizeDp(val widthDp: Float, val heightDp: Float)

data class ThreadMeasuredLine(val text: String, val widthDp: Float)

/** RN `ChatMessageBubble` layout context in dp units. */
data class ThreadBubbleContext(
    val screenWidthDp: Float,
    val isFromMe: Boolean,
    val showPeerAvatar: Boolean = false,
    val isPeerIndented: Boolean = true,
) {
    val peerInsetDp: Float
        get() = if (!isFromMe && (showPeerAvatar || isPeerIndented)) {
            THREAD_PEER_AVATAR_DP + THREAD_GRID_DP
        } else {
            0f
        }

    val rowContentWidthDp: Float
        get() = screenWidthDp - THREAD_GRID_DP * 2f - peerInsetDp

    val maxTextBubbleWidthDp: Float
        get() {
            if (screenWidthDp <= 0f) return 0f
            val maxByRatio = floor(screenWidthDp.toDouble() * THREAD_BUBBLE_MAX_WIDTH_RATIO).toFloat()
            return max(0f, min(maxByRatio, rowContentWidthDp))
        }

    val maxTextBubbleInnerWidthDp: Float
        get() = max(0f, maxTextBubbleWidthDp - THREAD_BUBBLE_PADDING_H_DP * 2f)

    val maxPhotoBubbleWidthDp: Float
        get() {
            if (screenWidthDp <= 0f) return THREAD_PHOTO_BUBBLE_WIDTH_DP
            val maxByRatio = floor(screenWidthDp.toDouble() * THREAD_BUBBLE_MAX_WIDTH_RATIO).toFloat()
            return max(0f, min(THREAD_PHOTO_BUBBLE_WIDTH_DP, min(maxByRatio, rowContentWidthDp)))
        }

    val maxPhotoCaptionInnerDp: Float
        get() = max(0f, maxPhotoBubbleWidthDp - THREAD_GRID_DP * 2f)

    val maxVoiceBubbleWidthDp: Float
        get() {
            if (screenWidthDp <= 0f) return THREAD_VOICE_BUBBLE_WIDTH_DP
            val maxByRatio = floor(screenWidthDp.toDouble() * THREAD_BUBBLE_MAX_WIDTH_RATIO).toFloat()
            return max(0f, min(THREAD_VOICE_BUBBLE_WIDTH_DP, min(maxByRatio, rowContentWidthDp)))
        }

    val maxVoiceCaptionInnerDp: Float
        get() = max(0f, maxVoiceBubbleWidthDp - THREAD_BUBBLE_PADDING_H_DP * 2f)
}

/** RN `bubbleMetaWidth`: time label + inline gap + receipt reserve. */
fun bubbleMetaWidthDp(timeLabelWidthDp: Float, hasReceipt: Boolean): Float =
    timeLabelWidthDp + THREAD_TIME_INLINE_GAP_DP + if (hasReceipt) THREAD_RECEIPT_RESERVE_DP else 0f

/** RN `resolveBubbleTimePlacementFromLineWidths`. */
fun resolveBubbleTimePlacementFromLineWidths(
    lineWidthsDp: List<Float>,
    metaWidthDp: Float,
    maxBubbleInnerWidthDp: Float,
): ThreadTimePlacement {
    if (lineWidthsDp.isEmpty()) return ThreadTimePlacement.INLINE
    val lastLineWidth = lineWidthsDp.last()
    val maxOtherWidth = if (lineWidthsDp.size > 1) lineWidthsDp.dropLast(1).max() else 0f
    val widthWithInlineTime = max(maxOtherWidth, lastLineWidth + metaWidthDp)
    val limit = if (maxBubbleInnerWidthDp > 0f) maxBubbleInnerWidthDp else Float.POSITIVE_INFINITY
    return if (widthWithInlineTime <= limit) ThreadTimePlacement.INLINE else ThreadTimePlacement.BELOW
}

data class ThreadMetaLayout(
    val placement: ThreadTimePlacement,
    val inlineBlockWidthDp: Float,
    val metaWidthDp: Float,
)

/** RN `resolveBubbleMetaLayout`. */
fun resolveBubbleMetaLayout(
    lineWidthsDp: List<Float>,
    timeLabelWidthDp: Float,
    hasReceipt: Boolean,
    maxInnerWidthDp: Float,
): ThreadMetaLayout {
    val metaWidth = bubbleMetaWidthDp(timeLabelWidthDp, hasReceipt)
    val lastLineWidth = lineWidthsDp.lastOrNull() ?: 0f
    val maxOtherWidth = if (lineWidthsDp.size > 1) lineWidthsDp.dropLast(1).max() else 0f
    val limit = if (maxInnerWidthDp > 0f) {
        max(1f, maxInnerWidthDp - THREAD_MEASURE_ROUNDING_GUARD)
    } else {
        0f
    }
    val rawBlock = max(
        ceil(maxOtherWidth.toDouble()).toFloat(),
        ceil((lastLineWidth + metaWidth).toDouble()).toFloat() + THREAD_MEASURE_ROUNDING_GUARD,
    )
    return ThreadMetaLayout(
        placement = resolveBubbleTimePlacementFromLineWidths(lineWidthsDp, metaWidth, limit),
        inlineBlockWidthDp = if (maxInnerWidthDp > 0f) min(rawBlock, maxInnerWidthDp) else rawBlock,
        metaWidthDp = metaWidth,
    )
}

/** RN `messageSingleImageSize` (no rounding: sizes stay dp floats). */
fun messageSingleImageSizeDp(
    containerWidthDp: Float,
    ratio: Float,
    maxHeightDp: Float,
): ThreadSizeDp {
    val safeRatio = if (ratio > 0f) ratio else THREAD_DEFAULT_IMAGE_RATIO
    var width = containerWidthDp
    var height = width / safeRatio
    if (height > maxHeightDp) {
        height = maxHeightDp
        width = height * safeRatio
    }
    if (width > containerWidthDp) {
        width = containerWidthDp
        height = width / safeRatio
    }
    return ThreadSizeDp(width, height)
}

data class ThreadBubbleLayout(
    val widthDp: Float,
    val heightDp: Float,
    val isPhotoCard: Boolean = false,
    val isCollage: Boolean = false,
    val isVoiceOnly: Boolean = false,
    val imageHeightDp: Float = 0f,
    val captionHeightDp: Float = 0f,
    val replyQuoteHeightDp: Float = 0f,
    val contentTopOverrideDp: Float? = null,
    val lines: List<ThreadMeasuredLine> = emptyList(),
    val placement: ThreadTimePlacement = ThreadTimePlacement.INLINE,
    val inlineBlockWidthDp: Float = 0f,
    val metaWidthDp: Float = 0f,
    val metaInnerWidthDp: Float = 0f,
    val belowMetaInnerWidthDp: Float = 0f,
    val inlineWrapWidthDp: Float = 0f,
    val timeLabelWidthDp: Float = 0f,
    val hasReceipt: Boolean = false,
)

/** Applies the resolved meta placement and widths shared by every bubble layout. */
private fun ThreadBubbleLayout.withMeta(
    meta: ThreadMetaLayout,
    metaInnerWidthDp: Float,
    belowMetaInnerWidthDp: Float,
    inlineWrapWidthDp: Float,
): ThreadBubbleLayout = copy(
    placement = meta.placement,
    inlineBlockWidthDp = meta.inlineBlockWidthDp,
    metaWidthDp = meta.metaWidthDp,
    metaInnerWidthDp = metaInnerWidthDp,
    belowMetaInnerWidthDp = belowMetaInnerWidthDp,
    inlineWrapWidthDp = inlineWrapWidthDp,
)

/** Text/emoji bubble layout from measured body lines. */
fun layoutThreadTextBubble(
    ctx: ThreadBubbleContext,
    lines: List<ThreadMeasuredLine>,
    timeLabelWidthDp: Float,
    hasReceipt: Boolean,
    hasReplyQuote: Boolean = false,
): ThreadBubbleLayout {
    val maxInner = ctx.maxTextBubbleInnerWidthDp
    val lineWidths = lines.map { it.widthDp }
    val meta = resolveBubbleMetaLayout(lineWidths, timeLabelWidthDp, hasReceipt, maxInner)
    val metaInner = timeLabelWidthDp + if (hasReceipt) THREAD_RECEIPT_RESERVE_DP else 0f
    val belowMetaInner = timeLabelWidthDp + if (hasReceipt) THREAD_RECEIPT_WIDTH_DP else 0f
    val lineCount = max(1, lines.size)
    val padH = THREAD_BUBBLE_PADDING_H_DP * 2f
    val padV = THREAD_BUBBLE_PADDING_V_DP * 2f
    val quoteHeight = if (hasReplyQuote) THREAD_REPLY_QUOTE_HEIGHT_DP else 0f
    return when (meta.placement) {
        ThreadTimePlacement.INLINE -> {
            val contentWidth = if (lineCount <= 1) {
                (lineWidths.firstOrNull() ?: 0f) + meta.metaWidthDp
            } else {
                meta.inlineBlockWidthDp
            }
            ThreadBubbleLayout(
                widthDp = contentWidth + padH,
                heightDp = lineCount * THREAD_BUBBLE_LINE_HEIGHT_DP + padV + quoteHeight,
                replyQuoteHeightDp = quoteHeight,
                lines = lines,
                timeLabelWidthDp = timeLabelWidthDp,
                hasReceipt = hasReceipt,
            ).withMeta(meta, metaInner, belowMetaInner, contentWidth)
        }

        ThreadTimePlacement.BELOW -> {
            val wrapWidth = if (lines.size > 1) {
                maxInner
            } else {
                val natural = max(lineWidths.firstOrNull() ?: 0f, belowMetaInner)
                min(maxInner, max(natural, 0f))
            }
            ThreadBubbleLayout(
                widthDp = wrapWidth + padH,
                heightDp = lineCount * THREAD_BUBBLE_LINE_HEIGHT_DP + THREAD_BELOW_META_GAP_DP +
                    THREAD_META_MIN_HEIGHT_DP + padV + quoteHeight,
                replyQuoteHeightDp = quoteHeight,
                lines = lines,
                timeLabelWidthDp = timeLabelWidthDp,
                hasReceipt = hasReceipt,
            ).withMeta(meta, metaInner, belowMetaInner, wrapWidth)
        }
    }
}

/** Photo bubble layout: single image (with optional caption) sized like RN. */
fun layoutThreadPhotoBubble(
    ctx: ThreadBubbleContext,
    imageRatio: Float,
    captionLines: List<ThreadMeasuredLine>?,
    timeLabelWidthDp: Float,
    hasReceipt: Boolean,
    hasReplyQuote: Boolean = false,
): ThreadBubbleLayout {
    val cardWidth = ctx.maxPhotoBubbleWidthDp
    val imageSize = messageSingleImageSizeDp(cardWidth, imageRatio, THREAD_SINGLE_IMAGE_MAX_HEIGHT_DP)
    return layoutThreadMediaBubble(
        ctx = ctx,
        cardWidth = cardWidth,
        imageHeightDp = imageSize.heightDp,
        captionLines = captionLines,
        timeLabelWidthDp = timeLabelWidthDp,
        hasReceipt = hasReceipt,
        hasReplyQuote = hasReplyQuote,
        isCollage = false,
    )
}

/** Photo collage bubble: fixed photo width, RN `messageCollageHeight` media height. */
fun layoutThreadCollageBubble(
    ctx: ThreadBubbleContext,
    imageCount: Int,
    captionLines: List<ThreadMeasuredLine>?,
    timeLabelWidthDp: Float,
    hasReceipt: Boolean,
    hasReplyQuote: Boolean = false,
): ThreadBubbleLayout {
    val cardWidth = ctx.maxPhotoBubbleWidthDp
    return layoutThreadMediaBubble(
        ctx = ctx,
        cardWidth = cardWidth,
        imageHeightDp = threadCollageHeightDp(imageCount),
        captionLines = captionLines,
        timeLabelWidthDp = timeLabelWidthDp,
        hasReceipt = hasReceipt,
        hasReplyQuote = hasReplyQuote,
        isCollage = true,
    )
}

private fun layoutThreadMediaBubble(
    ctx: ThreadBubbleContext,
    cardWidth: Float,
    imageHeightDp: Float,
    captionLines: List<ThreadMeasuredLine>?,
    timeLabelWidthDp: Float,
    hasReceipt: Boolean,
    hasReplyQuote: Boolean,
    isCollage: Boolean,
): ThreadBubbleLayout {
    val quoteHeight = if (hasReplyQuote) THREAD_REPLY_QUOTE_HEIGHT_DP else 0f
    if (captionLines.isNullOrEmpty()) {
        val metaInner = timeLabelWidthDp + if (hasReceipt) THREAD_RECEIPT_RESERVE_DP else 0f
        return ThreadBubbleLayout(
            widthDp = cardWidth,
            heightDp = imageHeightDp + quoteHeight,
            isPhotoCard = true,
            isCollage = isCollage,
            imageHeightDp = imageHeightDp,
            replyQuoteHeightDp = quoteHeight,
            timeLabelWidthDp = timeLabelWidthDp,
            hasReceipt = hasReceipt,
            metaInnerWidthDp = metaInner,
            belowMetaInnerWidthDp = timeLabelWidthDp + if (hasReceipt) THREAD_RECEIPT_WIDTH_DP else 0f,
        )
    }
    val captionInner = ctx.maxPhotoCaptionInnerDp
    val lineWidths = captionLines.map { it.widthDp }
    val meta = resolveBubbleMetaLayout(lineWidths, timeLabelWidthDp, hasReceipt, captionInner)
    val metaInner = timeLabelWidthDp + if (hasReceipt) THREAD_RECEIPT_RESERVE_DP else 0f
    val belowMetaInner = timeLabelWidthDp + if (hasReceipt) THREAD_RECEIPT_WIDTH_DP else 0f
    val padV = THREAD_BUBBLE_PADDING_V_DP * 2f
    val captionHeight: Float
    val wrapWidth: Float
    when (meta.placement) {
        ThreadTimePlacement.INLINE -> {
            captionHeight = captionLines.size * THREAD_BUBBLE_LINE_HEIGHT_DP + padV
            wrapWidth = if (captionLines.size <= 1) {
                val content = lineWidths.firstOrNull() ?: 0f
                content + meta.metaWidthDp
            } else {
                meta.inlineBlockWidthDp
            }
        }

        ThreadTimePlacement.BELOW -> {
            captionHeight = captionLines.size * THREAD_BUBBLE_LINE_HEIGHT_DP +
                THREAD_BELOW_META_GAP_DP + THREAD_META_MIN_HEIGHT_DP + padV
            wrapWidth = if (captionLines.size > 1) {
                captionInner
            } else {
                min(captionInner, max(lineWidths.firstOrNull() ?: 0f, belowMetaInner))
            }
        }
    }
    return ThreadBubbleLayout(
        widthDp = cardWidth,
        heightDp = imageHeightDp + quoteHeight + captionHeight,
        isPhotoCard = true,
        isCollage = isCollage,
        imageHeightDp = imageHeightDp,
        captionHeightDp = captionHeight,
        replyQuoteHeightDp = quoteHeight,
        lines = captionLines,
        timeLabelWidthDp = timeLabelWidthDp,
        hasReceipt = hasReceipt,
    ).withMeta(meta, metaInner, belowMetaInner, wrapWidth)
}

/** Voice bubble: fixed RN height over a 45 dp voice card and optional caption. */
fun layoutThreadVoiceBubble(
    ctx: ThreadBubbleContext,
    captionLines: List<ThreadMeasuredLine>?,
    timeLabelWidthDp: Float,
    hasReceipt: Boolean,
    hasReplyQuote: Boolean = false,
): ThreadBubbleLayout {
    val quoteHeight = if (hasReplyQuote) THREAD_REPLY_QUOTE_HEIGHT_DP else 0f
    if (captionLines.isNullOrEmpty()) {
        val width = ctx.maxVoiceBubbleWidthDp
        return ThreadBubbleLayout(
            widthDp = width,
            heightDp = THREAD_VOICE_ONLY_HEIGHT_DP + quoteHeight,
            isVoiceOnly = true,
            replyQuoteHeightDp = quoteHeight,
            timeLabelWidthDp = timeLabelWidthDp,
            hasReceipt = hasReceipt,
            metaInnerWidthDp = timeLabelWidthDp + if (hasReceipt) THREAD_RECEIPT_RESERVE_DP else 0f,
        )
    }
    val width = ctx.maxPhotoBubbleWidthDp
    val innerWidth = max(0f, width - THREAD_BUBBLE_PADDING_H_DP * 2f)
    val meta = resolveBubbleMetaLayout(captionLines.map { it.widthDp }, timeLabelWidthDp, hasReceipt, innerWidth)
    val metaInner = timeLabelWidthDp + if (hasReceipt) THREAD_RECEIPT_RESERVE_DP else 0f
    val belowMetaInner = timeLabelWidthDp + if (hasReceipt) THREAD_RECEIPT_WIDTH_DP else 0f
    val padV = THREAD_BUBBLE_PADDING_V_DP * 2f
    val captionHeight: Float
    val wrapWidth: Float
    when (meta.placement) {
        ThreadTimePlacement.INLINE -> {
            captionHeight = captionLines.size * THREAD_BUBBLE_LINE_HEIGHT_DP + padV
            wrapWidth = if (captionLines.size <= 1) {
                (captionLines.firstOrNull()?.widthDp ?: 0f) + meta.metaWidthDp
            } else {
                meta.inlineBlockWidthDp
            }
        }

        ThreadTimePlacement.BELOW -> {
            captionHeight = captionLines.size * THREAD_BUBBLE_LINE_HEIGHT_DP +
                THREAD_BELOW_META_GAP_DP + THREAD_META_MIN_HEIGHT_DP + padV
            wrapWidth = if (captionLines.size > 1) {
                innerWidth
            } else {
                min(innerWidth, max(captionLines.firstOrNull()?.widthDp ?: 0f, belowMetaInner))
            }
        }
    }
    val contentTop = quoteHeight + THREAD_VOICE_CAPTION_PADDING_V_DP * 2f +
        THREAD_VOICE_CARD_HEIGHT_DP + THREAD_VOICE_CAPTION_INNER_GAP_DP +
        THREAD_VOICE_CAPTION_TOP_GAP_DP
    return ThreadBubbleLayout(
        widthDp = width,
        heightDp = contentTop + captionHeight,
        replyQuoteHeightDp = quoteHeight,
        contentTopOverrideDp = contentTop,
        lines = captionLines,
        timeLabelWidthDp = timeLabelWidthDp,
        hasReceipt = hasReceipt,
    ).withMeta(meta, metaInner, belowMetaInner, wrapWidth)
}

// ---------------------------------------------------------------------------
// Composer (RN `ChatComposeField`)
// ---------------------------------------------------------------------------

data class ThreadComposerState(
    val isEmpty: Boolean,
    val hasDraft: Boolean,
    val canSendText: Boolean,
    val showSendChrome: Boolean,
    val canStartVoice: Boolean,
)

fun clampThreadDraft(raw: String): String =
    if (raw.length <= THREAD_COMPOSE_MAX_LENGTH) raw else raw.substring(0, THREAD_COMPOSE_MAX_LENGTH)

fun resolveThreadComposer(
    draft: String,
    sending: Boolean = false,
    disabled: Boolean = false,
    hasPendingImages: Boolean = false,
    imagesCount: Int = 0,
    voiceMode: Boolean = false,
    canStartVoiceAvailable: Boolean = true,
): ThreadComposerState {
    val trimmedEmpty = draft.trim().isEmpty()
    val hasDraft = !trimmedEmpty || imagesCount > 0
    val canSendText = hasDraft && !sending && !disabled && !hasPendingImages
    val showSendChrome = hasDraft || sending
    val canStartVoice = canStartVoiceAvailable && !voiceMode && trimmedEmpty &&
        imagesCount == 0 && !sending && !disabled && !hasPendingImages
    return ThreadComposerState(
        isEmpty = draft.isEmpty(),
        hasDraft = hasDraft,
        canSendText = canSendText,
        showSendChrome = showSendChrome,
        canStartVoice = canStartVoice,
    )
}

data class ThreadLinePlacement(val text: String, val xDp: Float, val yDp: Float)

data class ThreadBubblePlacements(
    val lines: List<ThreadLinePlacement>,
    val metaRowTopDp: Float,
    val timeXDp: Float,
    val receiptXDp: Float?,
    val timeShiftYDp: Float,
)

/** Absolute dp offsets of body lines, time and receipt inside the bubble box. */
fun resolveThreadBubblePlacements(layout: ThreadBubbleLayout): ThreadBubblePlacements {
    val padH = THREAD_BUBBLE_PADDING_H_DP
    val padV = THREAD_BUBBLE_PADDING_V_DP
    val contentTop = layout.contentTopOverrideDp ?: (
        (if (layout.isPhotoCard) layout.imageHeightDp else 0f) +
            layout.replyQuoteHeightDp + padV
        )
    val lines = layout.lines.mapIndexed { index, line ->
        ThreadLinePlacement(
            text = line.text,
            xDp = padH,
            yDp = contentTop + index * THREAD_BUBBLE_LINE_HEIGHT_DP,
        )
    }
    val count = layout.lines.size
    if (count == 0) {
        return ThreadBubblePlacements(
            lines = lines,
            metaRowTopDp = contentTop,
            timeXDp = padH,
            receiptXDp = if (layout.hasReceipt) padH + layout.timeLabelWidthDp + THREAD_RECEIPT_MARGIN_DP else null,
            timeShiftYDp = if (layout.hasReceipt) 1f else 0f,
        )
    }
    val lineBlockBottom = contentTop + count * THREAD_BUBBLE_LINE_HEIGHT_DP
    val metaRowTop = when (layout.placement) {
        ThreadTimePlacement.INLINE -> lineBlockBottom - THREAD_META_MIN_HEIGHT_DP
        ThreadTimePlacement.BELOW -> lineBlockBottom + THREAD_BELOW_META_GAP_DP
    }
    val timeX: Float
    val receiptX: Float?
    when (layout.placement) {
        ThreadTimePlacement.INLINE -> {
            if (count == 1) {
                val textEnd = padH + (layout.lines.firstOrNull()?.widthDp ?: 0f)
                timeX = textEnd + THREAD_TIME_INLINE_GAP_DP
                receiptX = if (layout.hasReceipt) {
                    timeX + layout.timeLabelWidthDp + THREAD_RECEIPT_MARGIN_DP
                } else {
                    null
                }
            } else {
                val blockRight = padH + layout.inlineBlockWidthDp
                timeX = blockRight - layout.metaInnerWidthDp
                receiptX = if (layout.hasReceipt) {
                    timeX + layout.timeLabelWidthDp + THREAD_RECEIPT_MARGIN_DP
                } else {
                    null
                }
            }
        }

        ThreadTimePlacement.BELOW -> {
            val wrapRight = padH + layout.inlineWrapWidthDp
            timeX = wrapRight - layout.belowMetaInnerWidthDp
            receiptX = if (layout.hasReceipt) {
                timeX + layout.timeLabelWidthDp + THREAD_BELOW_RECEIPT_SHIFT_DP
            } else {
                null
            }
        }
    }
    return ThreadBubblePlacements(
        lines = lines,
        metaRowTopDp = metaRowTop,
        timeXDp = timeX,
        receiptXDp = receiptX,
        timeShiftYDp = if (layout.hasReceipt) 1f else 0f,
    )
}

/** Inner text area height in dp: rows × line height + vertical padding (2 × 10.5). */
fun threadComposerInputHeightDp(rows: Int): Float {
    val safeRows = rows.coerceIn(1, THREAD_COMPOSE_MAX_LINES)
    return safeRows * THREAD_COMPOSE_INPUT_LINE_HEIGHT_DP +
        THREAD_COMPOSE_INPUT_PADDING_V_DP * 2f
}

/** RN `composeChromeBtnBottomInset`: buttons sit above the pill bottom border. */
fun threadComposerChromeInsetDp(): Float =
    (THREAD_COMPOSE_FIELD_MIN_HEIGHT_DP - THREAD_COMPOSE_FIELD_BORDER_DP * 2f - THREAD_COMPOSE_BTN_DP) / 2f
