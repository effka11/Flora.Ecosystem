package social.flora.mobile.feature.messages

import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.file.Files
import java.util.TimeZone
import java.util.concurrent.CopyOnWriteArrayList
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.ApiDownloadSandbox
import social.flora.ffi.ApiError
import social.flora.ffi.ApiErrorKind
import social.flora.ffi.ApiResult
import social.flora.ffi.ApiUploadSandbox
import social.flora.ffi.FfiAbi
import social.flora.ffi.FfiClient
import social.flora.ffi.FfiTransport
import social.flora.ffi.FloraApiClient
import social.flora.ffi.FloraClientFfiNative
import social.flora.ffi.contracts.BridgeApiDownloadRequestDto
import social.flora.ffi.contracts.BridgeApiRequestDto
import social.flora.ffi.contracts.BridgeApiResponseDto
import social.flora.ffi.contracts.BridgeApiResponseHeadersDto
import social.flora.ffi.contracts.BridgeApiUploadRequestDto
import social.flora.ffi.contracts.BridgeCommandStatus
import social.flora.ffi.contracts.CommandResultDto
import social.flora.i18n.FloraI18nKeys
import social.flora.mobile.media.FscpMediaEncryption
import social.flora.mobile.shell.FloraShellFixture

class MessagesThreadLogicTest {

    private val utc: TimeZone = TimeZone.getTimeZone("UTC")
    private val nowUtc: Long = parseThreadIsoMillis("2026-12-26T12:00:00Z")!!

    private val copy = ThreadCopy(
        decrypting = "Расшифровка…",
        decryptFailed = "Не удалось расшифровать",
        decryptUnavailable = "Расшифровка недоступна",
        emptyFirstMessage = "Напишите первое сообщение",
        loadingMessages = "Загрузка сообщений…",
        loadError = "Не удалось загрузить сообщения.",
        jumpLatest = "Новые сообщения",
        yesterday = "вчера",
        placeholder = "Сообщение",
        sendUnavailable = "Отправка недоступна",
        send = "Отправить",
        attachPhoto = "Прикрепить фото",
        voice = "Голосовое сообщение",
        stickers = "Стикеры и эмодзи",
        keyboard = "Показать клавиатуру",
        backToChats = "Назад к списку чатов",
        menu = "Меню чата",
        closeMenu = "Закрыть меню чата",
        receiptRead = "Прочитано",
        receiptSent = "Отправлено",
        receiptSending = "Отправляется",
        peerFallback = "Собеседник",
        statusOnline = "В сети",
        statusOffline = "Не в сети",
        statusTyping = "Печатает…",
    )

    private fun iso(ms: Long): String = formatThreadIsoUtc(ms)

    private fun message(
        id: String,
        fromMe: Boolean,
        sender: String? = null,
        text: String = "",
        createdAt: String = "2026-08-10T12:00:00Z",
        read: Boolean = false,
        sendStatus: ThreadSendStatus? = null,
        decrypt: ThreadDecryptState = ThreadDecryptState.OK,
        kind: ThreadMessageKind = ThreadMessageKind.TEXT,
        images: List<ThreadImageBlock> = emptyList(),
        voiceDurationMs: Long? = null,
        voiceWaveform: List<Float> = emptyList(),
        replyTo: ThreadReplyRef? = null,
        edited: Boolean = false,
    ) = ThreadMessage(
        id = id,
        isFromMe = fromMe,
        text = text,
        createdAt = createdAt,
        senderUserUuid = sender,
        kind = kind,
        images = images,
        voiceDurationMs = voiceDurationMs,
        voiceWaveform = voiceWaveform,
        isRead = read,
        sendStatus = sendStatus,
        decryptState = decrypt,
        replyTo = replyTo,
        edited = edited,
    )

    @Test
    fun `bubble time formats ru day month, today, yesterday and errors`() {
        val now = parseThreadIsoMillis("2026-12-26T15:07:00Z")!!
        assertEquals("10 авг.", formatThreadBubbleTime("2026-08-10T12:00:00Z", now, "ru", "вчера", utc))
        assertEquals("16 авг.", formatThreadBubbleTime("2026-08-16T12:00:00Z", now, "ru", "вчера", utc))
        assertEquals("17 авг.", formatThreadBubbleTime("2026-08-17T12:00:00Z", now, "ru", "вчера", utc))
        assertEquals("9 нояб.", formatThreadBubbleTime("2026-11-09T12:00:00Z", now, "ru", "вчера", utc))
        assertEquals("15:07", formatThreadBubbleTime("2026-12-26T15:07:00Z", now, "ru", "вчера", utc))
        assertEquals("вчера", formatThreadBubbleTime("2026-12-25T23:59:00Z", now, "ru", "вчера", utc))
        assertEquals("…", formatThreadBubbleTime("not-a-date", now, "ru", "вчера", utc))
        assertEquals("", formatThreadBubbleTime("", now, "ru", "вчера", utc))
        assertEquals("", formatThreadBubbleTime(null, now, "ru", "вчера", utc))
        assertEquals("Aug 10", formatThreadBubbleTime("2026-08-10T12:00:00Z", now, "en", "yesterday", utc))
        assertTrue(formatThreadBubbleTime("2026-11-09T12:00:00Z", now, "ar", "أمس", utc).contains("نوفمبر"))
    }

    @Test
    fun `presence branches follow RN formatWasOnlineRu`() {
        fun at(diffMs: Long): ThreadPresence =
            threadPresence(false, iso(nowUtc - diffMs), nowUtc, zone = utc)

        val minute = 60_000L
        val hour = 60 * minute
        val day = 24 * hour
        assertEquals(ThreadPresence.Typing, threadPresence(false, null, nowUtc, isTyping = true))
        assertEquals(ThreadPresence.Online, threadPresence(true, null, nowUtc))
        assertEquals(ThreadPresence.Offline, threadPresence(false, null, nowUtc))
        assertEquals(ThreadPresence.Offline, threadPresence(false, "bad", nowUtc))

        assertEquals(ThreadPresence.Ago("mobile.time.just_now"), at(30_000L))
        assertEquals(ThreadPresence.Ago("mobile.time.minute_ago"), at(minute))
        assertEquals(ThreadPresence.Ago("mobile.time.minutes_ago", 2), at(2 * minute))
        assertEquals(ThreadPresence.Ago("mobile.time.minutes_ago", 59), at(59 * minute))
        assertEquals(ThreadPresence.Ago("mobile.time.hour_ago"), at(60 * minute))
        assertEquals(ThreadPresence.Ago("mobile.time.hour_ago"), at(119 * minute))
        assertEquals(ThreadPresence.Ago("mobile.time.hours_ago", 2), at(120 * minute))
        assertEquals(ThreadPresence.Ago("mobile.time.hours_ago", 23), at(23 * hour))
        assertEquals(ThreadPresence.Ago("mobile.time.day_ago"), at(day))
        assertEquals(ThreadPresence.Ago("mobile.time.days_ago", 2), at(2 * day))
        assertEquals(ThreadPresence.Ago("mobile.time.days_ago", 6), at(6 * day))
        assertEquals(ThreadPresence.Ago("mobile.time.week_ago"), at(7 * day))
        assertEquals(ThreadPresence.Ago("mobile.time.week_ago"), at(13 * day))
        assertEquals(ThreadPresence.Ago("mobile.time.weeks_ago", 2), at(14 * day))
        assertEquals(ThreadPresence.Ago("mobile.time.weeks_ago", 2), at(20 * day))
        assertEquals(ThreadPresence.Ago("mobile.time.weeks_ago", 3), at(21 * day))
        assertEquals(ThreadPresence.Ago("mobile.time.weeks_ago", 3), at(22 * day))
        assertEquals(ThreadPresence.Ago("mobile.time.weeks_ago", 3), at(27 * day))
        assertEquals(ThreadPresence.Ago("mobile.time.weeks_ago", 4), at(28 * day))
        assertEquals(ThreadPresence.Ago("mobile.time.weeks_ago", 4), at(34 * day))
    }

    @Test
    fun `presence month and year branches`() {
        fun seenAt(isoText: String): ThreadPresence =
            threadPresence(false, isoText, nowUtc, zone = utc)

        assertEquals(
            ThreadPresence.Ago("mobile.time.month_ago"),
            seenAt("2026-11-21T12:00:00Z"),
        )
        assertEquals(
            ThreadPresence.Ago("mobile.time.months_ago", 2),
            seenAt("2026-10-20T12:00:00Z"),
        )
        assertEquals(
            ThreadPresence.Ago("mobile.time.months_ago", 11),
            seenAt("2026-01-20T12:00:00Z"),
        )
        assertEquals(
            ThreadPresence.Ago("mobile.time.months_ago", 12),
            seenAt("2025-12-20T12:00:00Z"),
        )
        assertEquals(
            ThreadPresence.Ago("mobile.time.year_ago"),
            seenAt("2025-11-20T12:00:00Z"),
        )
        assertEquals(
            ThreadPresence.Ago("mobile.time.years_ago", 2),
            seenAt("2024-12-26T12:00:00Z"),
        )
        assertEquals(
            ThreadPresence.Ago("mobile.time.years_ago", 3),
            seenAt("2023-06-01T12:00:00Z"),
        )
    }

    @Test
    fun `buildThreadRows groups peer runs and marks only the newest avatar`() {
        val rows = buildThreadRows(ThreadFixture.baselineMessages())
        assertEquals(5, rows.size)
        val photo = rows[0] as ThreadRow.Peer
        assertEquals("fixture-photo", photo.message.id)
        assertEquals("fixture-photo", photo.groupKey)
        assertFalse(photo.isGroupTail)
        val update = rows[1] as ThreadRow.Peer
        assertEquals("fixture-update", update.message.id)
        assertEquals("fixture-photo", update.groupKey)
        assertTrue(update.isGroupTail)
        val fine = rows[2] as ThreadRow.Own
        assertEquals("fixture-fine", fine.message.id)
        val how = rows[3] as ThreadRow.Peer
        assertEquals("fixture-how", how.message.id)
        assertTrue(how.isGroupTail)
        val cry = rows[4] as ThreadRow.Own
        assertEquals("fixture-cry", cry.message.id)

        val newestFirst = buildThreadRowsNewestFirst(ThreadFixture.baselineMessages())
        assertEquals(
            listOf("own:fixture-cry", "peer:fixture-how", "own:fixture-fine", "peer:fixture-update", "peer:fixture-photo"),
            newestFirst.map { it.key },
        )
        val tailByKey = newestFirst.associate { it.key to ((it as? ThreadRow.Peer)?.isGroupTail) }
        assertEquals(true, tailByKey["peer:fixture-how"])
        assertEquals(true, tailByKey["peer:fixture-update"])
        assertEquals(false, tailByKey["peer:fixture-photo"])
    }

    @Test
    fun `peer runs split on sender change and empties stay separate`() {
        val messages = listOf(
            message("a", false, sender = "u1"),
            message("b", false, sender = "u2"),
            message("c", false, sender = "U2 "),
            message("me", true),
            message("hole", false, sender = null),
            message("trail", false, sender = "u1"),
        )
        val rows = buildThreadRows(messages)
        assertEquals(6, rows.size)
        assertEquals(
            listOf(
                "peer:a@a*", "peer:b@b", "peer:c@b*", "own:me", "peer:hole@hole*", "peer:trail@trail*",
            ),
            rows.map { row ->
                when (row) {
                    is ThreadRow.Own -> "own:${row.message.id}"
                    is ThreadRow.Peer -> "peer:${row.message.id}@${row.groupKey}" + if (row.isGroupTail) "*" else ""
                }
            },
        )
    }

    @Test
    fun `hidden peer decrypting hole keeps the run group key`() {
        val a = message("a", false, sender = "u1")
        val b = message("b", false, sender = "u1")
        val hidden = message("hidden", false, sender = "u1", decrypt = ThreadDecryptState.DECRYPTING)
        val holeRows = buildThreadRows(listOf(a, hidden, b))
        assertEquals(2, holeRows.size)
        val first = holeRows[0] as ThreadRow.Peer
        assertEquals("a", first.message.id)
        assertEquals("a", first.groupKey)
        assertFalse(first.isGroupTail)
        val second = holeRows[1] as ThreadRow.Peer
        assertEquals("b", second.message.id)
        assertEquals("a", second.groupKey)
        assertTrue(second.isGroupTail)

        val ownHole = message("own-hole", true, decrypt = ThreadDecryptState.DECRYPTING)
        val splitRows = buildThreadRows(listOf(a, ownHole, b))
        assertEquals(3, splitRows.size)
        assertTrue((splitRows[0] as ThreadRow.Peer).isGroupTail)
        assertEquals("own-hole", (splitRows[1] as ThreadRow.Own).message.id)
        val afterOwn = splitRows[2] as ThreadRow.Peer
        assertEquals("b", afterOwn.groupKey)
        assertTrue(afterOwn.isGroupTail)
        assertTrue(threadMessageVisible(ownHole))
        assertFalse(threadMessageVisible(hidden))
    }

    @Test
    fun `bubble width context mirrors RN layout ratios`() {
        val peer = ThreadBubbleContext(screenWidthDp = 360f, isFromMe = false, isPeerIndented = true)
        assertEquals(270f, peer.maxTextBubbleWidthDp)
        assertEquals(240f, peer.maxTextBubbleInnerWidthDp)
        assertEquals(270f, peer.maxPhotoBubbleWidthDp)
        assertEquals(240f, peer.maxPhotoCaptionInnerDp)
        assertEquals(270f, peer.maxVoiceBubbleWidthDp)

        val own = ThreadBubbleContext(screenWidthDp = 360f, isFromMe = true)
        assertEquals(280f, own.maxTextBubbleWidthDp)
        assertEquals(250f, own.maxTextBubbleInnerWidthDp)
        assertEquals(280f, own.maxPhotoBubbleWidthDp)
        assertEquals(280f, own.maxVoiceBubbleWidthDp)

        assertEquals(60f, peer.peerInsetDp)
        assertEquals(0f, own.peerInsetDp)
        val noIndent = ThreadBubbleContext(screenWidthDp = 360f, isFromMe = false, isPeerIndented = false)
        assertEquals(0f, noIndent.peerInsetDp)
        assertEquals(280f, noIndent.maxTextBubbleWidthDp)
        assertEquals(0f, ThreadBubbleContext(0f, false).maxTextBubbleWidthDp)
    }

    @Test
    fun `single line inline bubbles match baseline pixel widths`() {
        assertEquals(81.33333f, bubbleMetaWidthDp(115f / 3f, true), 0.001f)
        assertEquals(53.33333f, bubbleMetaWidthDp(115f / 3f, false), 0.001f)

        val peer = ThreadBubbleContext(360f, isFromMe = false, isPeerIndented = true)
        val own = ThreadBubbleContext(360f, isFromMe = true)

        // «хорошо» own: line 165 px, time 115 px, read receipt → 499 px bubble.
        val fine = layoutThreadTextBubble(
            ctx = own,
            lines = listOf(ThreadMeasuredLine("хорошо", 165f / 3f)),
            timeLabelWidthDp = 115f / 3f,
            hasReceipt = true,
        )
        assertEquals(ThreadTimePlacement.INLINE, fine.placement)
        assertEquals(499f / 3f, fine.widthDp, 0.002f)
        assertEquals(45f, fine.heightDp, 0.001f)

        // «Как дела? 👋» peer: line 283 px, time 121 px, no receipt → 539 px.
        val how = layoutThreadTextBubble(
            ctx = peer,
            lines = listOf(ThreadMeasuredLine("Как дела? 👋", 283f / 3f)),
            timeLabelWidthDp = 121f / 3f,
            hasReceipt = false,
        )
        assertEquals(539f / 3f, how.widthDp, 0.002f)
        assertEquals(45f, how.heightDp, 0.001f)

        // «😢» own: emoji 53 px, time 121 px, receipt → 393 px.
        val cry = layoutThreadTextBubble(
            ctx = own,
            lines = listOf(ThreadMeasuredLine("😢", 53f / 3f)),
            timeLabelWidthDp = 121f / 3f,
            hasReceipt = true,
        )
        assertEquals(393f / 3f, cry.widthDp, 0.002f)
        assertEquals(45f, cry.heightDp, 0.001f)
    }

    @Test
    fun `multiline inline bubble keeps inline block and meta position`() {
        val peer = ThreadBubbleContext(360f, isFromMe = false, isPeerIndented = true)
        val update = layoutThreadTextBubble(
            ctx = peer,
            lines = listOf(
                ThreadMeasuredLine("Установил обновление через", 651f / 3f),
                ThreadMeasuredLine("приложение", 268f / 3f),
            ),
            timeLabelWidthDp = 115f / 3f,
            hasReceipt = false,
        )
        assertEquals(ThreadTimePlacement.INLINE, update.placement)
        assertEquals(217f, update.inlineBlockWidthDp, 0.01f)
        assertEquals(247f, update.widthDp, 0.01f)
        assertEquals(70f, update.heightDp, 0.001f)

        val placements = resolveThreadBubblePlacements(update)
        assertEquals(15f, placements.lines[0].xDp, 0f)
        assertEquals(10f, placements.lines[0].yDp, 0f)
        assertEquals(35f, placements.lines[1].yDp, 0f)
        assertEquals(42f, placements.metaRowTopDp, 0f)
        // bubble left 225 px + timeX 581 px = 806 px baseline time box.
        assertEquals(806f, 225f + placements.timeXDp * 3f, 0.05f)
        assertNull(placements.receiptXDp)
    }

    @Test
    fun `single and multiline placements match baseline bubble coordinates`() {
        val own = ThreadBubbleContext(360f, isFromMe = true)
        val fine = layoutThreadTextBubble(
            ctx = own,
            lines = listOf(ThreadMeasuredLine("хорошо", 165f / 3f)),
            timeLabelWidthDp = 115f / 3f,
            hasReceipt = true,
        )
        val p = resolveThreadBubblePlacements(fine)
        assertEquals(85f, p.timeXDp, 0.002f)
        assertEquals(936f, 536f + (p.receiptXDp ?: 0f) * 3f, 0.05f)
        assertEquals(17f, p.metaRowTopDp, 0f)
        assertEquals(1f, p.timeShiftYDp, 0f)
        // bubble left 536 px + 255 px = 791 px time box; + 1 dp = 1482 px top.
        assertEquals(791f, 536f + p.timeXDp * 3f, 0.05f)
        assertEquals(1482f, 1428f + (p.metaRowTopDp + p.timeShiftYDp) * 3f, 0.05f)
    }

    @Test
    fun `photo caption resolves below placement with exact card geometry`() {
        val peer = ThreadBubbleContext(360f, isFromMe = false, isPeerIndented = true)
        val caption = layoutThreadPhotoBubble(
            ctx = peer,
            imageRatio = 0.75f,
            captionLines = listOf(
                ThreadMeasuredLine("Первый атомный ледокол.", 190f),
                ThreadMeasuredLine("Стоит в порту Мурманска.", 188f),
            ),
            timeLabelWidthDp = 115f / 3f,
            hasReceipt = false,
        )
        assertEquals(ThreadTimePlacement.BELOW, caption.placement)
        assertEquals(270f, caption.widthDp, 0.001f)
        assertEquals(360f, caption.imageHeightDp, 0.001f)
        assertEquals(90f, caption.captionHeightDp, 0.001f)
        assertEquals(450f, caption.heightDp, 0.001f)
        val p = resolveThreadBubblePlacements(caption)
        // card top -222 px + (360 + 10) dp = 888 px for caption line 1.
        assertEquals(888f, -222f + p.lines[0].yDp * 3f, 0.05f)
        // meta row 1044 px, time right edge 990 px.
        assertEquals(1044f, -222f + p.metaRowTopDp * 3f, 0.05f)
        assertEquals(990f, 225f + (p.timeXDp + caption.timeLabelWidthDp) * 3f, 0.05f)
        assertEquals(875f, 225f + p.timeXDp * 3f, 0.2f)
    }

    @Test
    fun `single image size caps height and keeps ratio`() {
        assertEquals(ThreadSizeDp(270f, 360f), messageSingleImageSizeDp(270f, 0.75f, 360f))
        val wide = messageSingleImageSizeDp(270f, 4f / 3f, 360f)
        assertEquals(270f, wide.widthDp, 0.001f)
        assertEquals(202.5f, wide.heightDp, 0.001f)
        val tall = messageSingleImageSizeDp(270f, 0.5f, 360f)
        assertEquals(180f, tall.widthDp, 0.001f)
        assertEquals(360f, tall.heightDp, 0.001f)
    }

    @Test
    fun `composer state mirrors RN showSendChrome and canStartVoice`() {
        val empty = resolveThreadComposer("")
        assertTrue(empty.isEmpty)
        assertFalse(empty.hasDraft)
        assertFalse(empty.canSendText)
        assertFalse(empty.showSendChrome)
        assertTrue(empty.canStartVoice)

        val spaces = resolveThreadComposer("   ")
        assertFalse(spaces.isEmpty)
        assertFalse(spaces.hasDraft)
        assertFalse(spaces.showSendChrome)
        assertTrue(spaces.canStartVoice)

        val text = resolveThreadComposer("привет")
        assertFalse(text.isEmpty)
        assertTrue(text.hasDraft)
        assertTrue(text.canSendText)
        assertTrue(text.showSendChrome)
        assertFalse(text.canStartVoice)

        val sending = resolveThreadComposer("привет", sending = true)
        assertTrue(sending.showSendChrome)
        assertFalse(sending.canSendText)
        assertFalse(sending.canStartVoice)

        val sendingEmpty = resolveThreadComposer("", sending = true)
        assertTrue(sendingEmpty.showSendChrome)
        assertFalse(sendingEmpty.canSendText)
        assertFalse(sendingEmpty.canStartVoice)

        val disabled = resolveThreadComposer("привет", disabled = true)
        assertFalse(disabled.canSendText)
        assertFalse(disabled.canStartVoice)

        val pending = resolveThreadComposer("привет", hasPendingImages = true)
        assertFalse(pending.canSendText)
        assertTrue(pending.showSendChrome)

        val photoOnly = resolveThreadComposer("", imagesCount = 1)
        assertTrue(photoOnly.hasDraft)
        assertTrue(photoOnly.canSendText)
        assertTrue(photoOnly.showSendChrome)
        assertFalse(photoOnly.canStartVoice)

        val noVoice = resolveThreadComposer("", canStartVoiceAvailable = false)
        assertFalse(noVoice.canStartVoice)

        val voiceMode = resolveThreadComposer("", voiceMode = true)
        assertFalse(voiceMode.canStartVoice)
    }

    @Test
    fun `composer draft clamp and metrics`() {
        assertEquals(THREAD_COMPOSE_MAX_LENGTH, 4000)
        assertEquals("abc", clampThreadDraft("abc"))
        val exact = "я".repeat(THREAD_COMPOSE_MAX_LENGTH)
        assertEquals(exact, clampThreadDraft(exact))
        val longer = "я".repeat(THREAD_COMPOSE_MAX_LENGTH + 20)
        assertEquals(THREAD_COMPOSE_MAX_LENGTH, clampThreadDraft(longer).length)
        assertEquals(43f, threadComposerInputHeightDp(1), 0.001f)
        assertEquals(65f, threadComposerInputHeightDp(2), 0.001f)
        assertEquals(153f, threadComposerInputHeightDp(6), 0.001f)
        assertEquals(153f, threadComposerInputHeightDp(9), 0.001f)
        assertEquals(43f, threadComposerInputHeightDp(0), 0.001f)
        assertEquals(7.5f, threadComposerChromeInsetDp(), 0.001f)
    }

    @Test
    fun `delivery state follows own read, sent and sending`() {
        assertNull(threadDeliveryState(message("p", fromMe = false, read = true)))
        assertEquals(ThreadDeliveryState.READ, threadDeliveryState(message("a", true, read = true)))
        assertEquals(ThreadDeliveryState.SENT, threadDeliveryState(message("b", true, read = false)))
        assertEquals(
            ThreadDeliveryState.SENDING,
            threadDeliveryState(message("c", true, sendStatus = ThreadSendStatus.SENDING)),
        )
        assertEquals(
            ThreadDeliveryState.FAILED,
            threadDeliveryState(message("d", true, sendStatus = ThreadSendStatus.FAILED)),
        )
    }

    @Test
    fun `bubble body resolves decrypt placeholders`() {
        val ok = message("a", false, text = "текст")
        val decrypting = message("b", true, decrypt = ThreadDecryptState.DECRYPTING)
        val failed = message("c", true, decrypt = ThreadDecryptState.FAILED)
        assertEquals("текст", threadBubbleBody(ok, copy))
        assertEquals("Расшифровка…", threadBubbleBody(decrypting, copy))
        assertEquals("Не удалось расшифровать", threadBubbleBody(failed, copy))
        assertTrue(threadBubbleHasCaption(decrypting, copy))
        assertFalse(threadBubbleHasCaption(message("d", true, text = "   "), copy))
        assertEquals("текст", message("e", true, kind = ThreadMessageKind.PHOTO, text = "текст").caption)
        assertEquals("", ok.caption)
    }

    @Test
    fun `thread api path builders mirror messaging client`() {
        val conv = "00000000-0000-4000-8000-000000000501"
        assertEquals("/api/messaging/conversations/$conv/messages", messagesThreadPath(conv))
        assertEquals(
            "/api/messaging/conversations/$conv/messages?cursor=abc&otherUserUuid=user-1",
            messagesThreadPath(conv, cursor = "abc", otherUserUuid = " user-1 "),
        )
        assertEquals(
            "/api/messaging/conversations/$conv/messages?otherUserUuid=user-1",
            messagesThreadPath(conv, cursor = "", otherUserUuid = "user-1"),
        )
        assertEquals(
            "/api/messaging/conversations/$conv/messages?take=4",
            messagesThreadPath(conv, take = 4),
        )
        assertEquals(
            "/api/messaging/conversations/$conv/messages?cursor=abc&take=4&otherUserUuid=user-1",
            messagesThreadPath(conv, cursor = "abc", otherUserUuid = "user-1", take = 4),
        )
        assertEquals(
            "/api/messaging/conversations/$conv/messages",
            messagesThreadPath(conv, take = 0),
        )
        assertEquals(
            "/api/messaging/conversations/$conv/messages?cursor=a%20b",
            messagesThreadPath(conv, cursor = "a b"),
        )
        assertEquals(
            "/api/messaging/conversations/$conv/read",
            messagesConversationReadPath(conv),
        )
        assertEquals(
            "/api/messaging/conversations/$conv/messages/msg%201",
            messagesDeleteMessagePath(conv, "msg 1"),
        )
    }

    @Test
    fun `parseThreadMessagesPage reverses newest-first wire and parses both casings`() {
        val body = Json.parseToJsonElement(
            """
            {
              "items": [
                {
                  "messageUuid": "m2",
                  "conversationUuid": "c1",
                  "senderUserUuid": "u1",
                  "encryptedForMe": "cipher-2",
                  "createdAt": "2026-08-16T12:00:00Z",
                  "isFromMe": false,
                  "isRead": false
                },
                {
                  "MessageUuid": "m1",
                  "ConversationUuid": "c1",
                  "SenderUserUuid": "u1",
                  "EncryptedPayload": "cipher-1",
                  "CreatedAt": "2026-08-10T12:00:00Z",
                  "IsFromMe": true,
                  "IsRead": true
                },
                { "conversationUuid": "c1" }
              ],
              "nextCursor": "next-1"
            }
            """.trimIndent(),
        )
        val page = parseThreadMessagesPage(body)
        assertEquals("next-1", page.nextCursor)
        assertEquals(listOf("m1", "m2"), page.items.map { it.messageUuid })
        val first = page.items[0]
        assertEquals("cipher-1", first.encryptedPayload)
        assertEquals("2026-08-10T12:00:00Z", first.createdAt)
        assertTrue(first.isFromMe)
        assertTrue(first.isRead)
        assertEquals("cipher-2", page.items[1].encryptedPayload)
        assertFalse(page.items[1].isFromMe)

        val empty = parseThreadMessagesPage(null)
        assertTrue(empty.items.isEmpty())
        assertNull(empty.nextCursor)
        assertEquals(empty, parseThreadMessagesPage(Json.parseToJsonElement("\"nope\"")))
    }

    @Test
    fun `adaptive page loader halves take on oversized and merges newest-first pages`() = runBlocking {
        val calls = mutableListOf<Pair<String?, Int>>()
        val loaded = loadMessagesNewestFirst(
            limit = 4,
            id = { it },
            fetch = { cursor, take ->
                calls += cursor to take
                when {
                    take > 2 -> MessagesPageFetch.Oversized
                    cursor == null -> MessagesPageFetch.Page(listOf("m1", "m2"), "c2")
                    else -> MessagesPageFetch.Page(listOf("m2", "m3", "m4"), null)
                }
            },
        )
        assertNotNull(loaded)
        assertEquals(listOf("m1", "m2", "m3", "m4"), loaded?.items)
        assertNull(loaded?.nextCursor)
        assertEquals(
            listOf(null to 4, null to 2, "c2" to 2),
            calls,
        )
    }

    @Test
    fun `adaptive page loader stops on repeated cursor empty page failure and single oversize`() = runBlocking {
        val repeatedCalls = mutableListOf<String?>()
        val repeated = loadMessagesNewestFirst(
            limit = 5,
            id = { it },
            fetch = { cursor, _ ->
                repeatedCalls += cursor
                if (cursor == null) {
                    MessagesPageFetch.Page(listOf("m1"), "same")
                } else {
                    MessagesPageFetch.Page(listOf("m2"), "same")
                }
            },
        )
        assertEquals(listOf("m1", "m2"), repeated?.items)
        assertNull(repeated?.nextCursor)
        assertEquals(listOf(null, "same"), repeatedCalls)

        val emptyCalls = mutableListOf<String?>()
        val empty = loadMessagesNewestFirst(
            limit = 5,
            id = { it },
            fetch = { cursor, _ ->
                emptyCalls += cursor
                if (cursor == null) {
                    MessagesPageFetch.Page(listOf("m1"), "c2")
                } else {
                    MessagesPageFetch.Page(emptyList(), "c3")
                }
            },
        )
        assertEquals(listOf("m1"), empty?.items)
        assertNull(empty?.nextCursor)
        assertEquals(listOf(null, "c2"), emptyCalls)

        val failed = loadMessagesNewestFirst<String>(
            limit = 5,
            id = { it },
        ) { _, _ -> MessagesPageFetch.Failed }
        assertNull(failed)

        var singleTake = 0
        val oversizedSingle = loadMessagesNewestFirst<String>(
            limit = 5,
            id = { it },
            fetch = { _, take ->
                singleTake = take
                MessagesPageFetch.Oversized
            },
        )
        assertNull(oversizedSingle)
        assertEquals(1, singleTake)
    }

    @Test
    fun `adaptive page loader keeps the older cursor when the limit cuts a page short`() = runBlocking {
        val loaded = loadMessagesNewestFirst(
            limit = 2,
            id = { it },
            fetch = { _, _ -> MessagesPageFetch.Page(listOf("m1", "m2"), "older") },
        )
        assertEquals(listOf("m1", "m2"), loaded?.items)
        assertEquals("older", loaded?.nextCursor)
        assertTrue(loadMessagesNewestFirst<String>(
            limit = 0,
            id = { it },
            fetch = { _, _ -> error("must not fetch") },
        )?.items?.isEmpty() == true)
    }

    @Test
    fun `loadMessages merges two newest-first wire pages dedupes and returns oldest first`() = runBlocking {
        val conv = "00000000-0000-4000-8000-000000000501"
        val transport = FakeMessagesTransport { path ->
            when (path) {
                "/api/messaging/conversations/$conv/messages?take=4&otherUserUuid=user-1" ->
                    messagesJsonResponse(
                        """{"items":[{"messageUuid":"m4"},{"messageUuid":"m3"}],"nextCursor":"older-1"}""",
                    )
                "/api/messaging/conversations/$conv/messages?cursor=older-1&take=2&otherUserUuid=user-1" ->
                    messagesJsonResponse(
                        """{"items":[{"messageUuid":"m3"},{"messageUuid":"m2"},{"messageUuid":"m1"}]}""",
                    )
                else -> error("unexpected path $path")
            }
        }

        val page = MessagesApi(transport).loadMessages(
            conversationUuid = conv,
            otherUserUuid = "user-1",
            limit = 4,
        )

        assertNotNull(page)
        assertEquals(listOf("m1", "m2", "m3", "m4"), page?.items?.map { it.messageUuid })
        assertNull(page?.nextCursor)
        assertEquals(
            listOf(
                "/api/messaging/conversations/$conv/messages?take=4&otherUserUuid=user-1",
                "/api/messaging/conversations/$conv/messages?cursor=older-1&take=2&otherUserUuid=user-1",
            ),
            transport.paths,
        )
    }

    @Test
    fun `mapMessagesPageResult classifies oversized separately from other failures`() {
        val oversized = mapMessagesPageResult<String>(
            ApiResult.Failure(ApiError(ApiErrorKind.OVERSIZED)),
        ) { error("oversized body must not reach the parser") }
        assertEquals(MessagesPageFetch.Oversized, oversized)

        val http = mapMessagesPageResult<String>(
            ApiResult.Failure(ApiError(ApiErrorKind.HTTP, status = 500)),
        ) { error("failed body must not reach the parser") }
        assertEquals(MessagesPageFetch.Failed, http)

        val response = ApiResult.Response(
            status = 200,
            headers = BridgeApiResponseHeadersDto(
                cacheControl = null,
                contentType = null,
                etag = null,
                requestId = null,
                retryAfter = null,
            ),
            rawBody = """{"nextCursor":"n"}""",
            body = Json.parseToJsonElement("""{"nextCursor":"n"}"""),
        )
        val parsed = mapMessagesPageResult(response) { listOf("m1") to "n" }
        assertEquals(MessagesPageFetch.Page(listOf("m1"), "n"), parsed)
    }

    @Test
    fun `parseThreadMessageItem prefers encryptedForMe and falls back to content`() {
        val withForMe = parseThreadMessageItem(
            Json.parseToJsonElement(
                """{"messageUuid":"m","encryptedForMe":"","encryptedPayload":"payload","Content":"content"}""",
            ),
        )
        assertEquals("payload", withForMe?.encryptedPayload)
        val withContent = parseThreadMessageItem(
            Json.parseToJsonElement(
                """{"messageUuid":"m","Content":"content"}""",
            ),
        )
        assertEquals("content", withContent?.encryptedPayload)
        assertNull(parseThreadMessageItem(Json.parseToJsonElement("""{"messageUuid":"  "}""")))
        assertNull(parseThreadMessageItem(Json.parseToJsonElement("[]")))
    }

    @Test
    fun `parseThreadSentMessage requires uuid and falls back to now`() {
        val parsed = parseThreadSentMessage(
            Json.parseToJsonElement(
                """{"MessageUuid":"sent-1","CreatedAt":"2026-08-17T12:00:00Z","EncryptedForMe":"cipher"}""",
            ),
            nowIso = "2026-12-26T12:00:00Z",
        )
        assertNotNull(parsed)
        assertEquals("sent-1", parsed?.messageUuid)
        assertEquals("2026-08-17T12:00:00Z", parsed?.createdAt)
        assertEquals("cipher", parsed?.encryptedForMe)

        val fallback = parseThreadSentMessage(
            Json.parseToJsonElement("""{"messageUuid":"sent-2"}"""),
            nowIso = "2026-12-26T12:00:00Z",
        )
        assertEquals("2026-12-26T12:00:00Z", fallback?.createdAt)
        assertEquals("", fallback?.encryptedForMe)
        assertNull(parseThreadSentMessage(Json.parseToJsonElement("""{"createdAt":"x"}""")))
        assertNull(parseThreadSentMessage(null))
    }

    @Test
    fun `formatThreadIsoUtc emits the exact FSCP v2 seconds-and-millis UTC form`() {
        val formatted = formatThreadIsoUtc(1_786_363_200_123L)
        assertEquals("2026-08-10T12:00:00.123Z", formatted)
        assertEquals(24, formatted.length)
        assertEquals(1_786_363_200_123L, parseThreadIsoMillis(formatted))
        assertTrue(FSCP_V2_CREATED_AT_REGEX.matches(formatted))
    }

    private companion object {
        val FSCP_V2_CREATED_AT_REGEX =
            Regex("^\\d{4}-\\d{2}-\\d{2}T\\d{2}:\\d{2}:\\d{2}\\.\\d{3}Z$")
    }

    @Test
    fun `thread fixture stays local and matches baseline data`() {
        assertTrue(ThreadFixture.isThreadFixture(FloraShellFixture.MessagesThread))
        assertTrue(ThreadFixture.isThreadFixture(FloraShellFixture.MessagesThreadKeyboard))
        assertTrue(ThreadFixture.isThreadFixture(FloraShellFixture.Messages))
        assertFalse(ThreadFixture.isThreadFixture(FloraShellFixture.None))
        assertTrue(ThreadFixture.keyboard(FloraShellFixture.MessagesThreadKeyboard))
        assertFalse(ThreadFixture.keyboard(FloraShellFixture.MessagesThread))

        val peer = ThreadFixture.peer(FloraShellFixture.MessagesThread, nowMillis = nowUtc)
        assertEquals("Константин", peer.displayName)
        assertEquals("konstantin", peer.username)
        assertEquals(
            ThreadPresence.Ago("mobile.time.weeks_ago", 3),
            threadPresence(peer.isOnline, peer.lastSeenAt, nowUtc),
        )
        val messages = ThreadFixture.messages(FloraShellFixture.MessagesThread, nowMillis = nowUtc)
        assertEquals(5, messages.size)
        assertEquals(ThreadMessageKind.PHOTO, messages[0].kind)
        assertEquals("Первый атомный ледокол. Стоит в порту Мурманска.", messages[0].text)
        assertEquals(0.75f, messages[0].photoRatio, 0.001f)
        assertEquals("Установил обновление через приложение", messages[1].text)
        assertEquals("хорошо", messages[2].text)
        assertTrue(messages[2].isRead)
        assertEquals("Как дела? 👋", messages[3].text)
        assertEquals("😢", messages[4].text)
        assertEquals(
            listOf("10 авг.", "16 авг.", "17 авг.", "9 нояб.", "9 нояб."),
            messages.map { formatThreadBubbleTime(it.createdAt, nowUtc, "ru", "вчера", utc) },
        )
        assertEquals(
            emptyList<ThreadMessage>(),
            ThreadFixture.messages(
                FloraShellFixture.Messages,
                MessagesFixture.TestConversationUuid,
                nowUtc,
            ),
        )
    }

    @Test
    fun `new thread i18n keys are generated`() {
        assertTrue(FloraI18nKeys.ALL_KEYS.contains("mobile.chat.loading_messages"))
        assertTrue(FloraI18nKeys.ALL_KEYS.contains("mobile.chat.jump_latest"))
        assertTrue(FloraI18nKeys.ALL_KEYS.contains("mobile.chat.composer.stickers"))
        assertTrue(FloraI18nKeys.ALL_KEYS.contains("mobile.time.weeks_ago"))
        assertTrue(FloraI18nKeys.ALL_KEYS.contains("mobile.time.months_ago"))
        assertTrue(FloraI18nKeys.ALL_KEYS.contains("mobile.time.years_ago"))
        assertTrue(FloraI18nKeys.ALL_KEYS.contains("mobile.chat.menu.safety"))
        assertTrue(FloraI18nKeys.ALL_KEYS.contains("mobile.chat.message.menu.copy"))
        assertTrue(FloraI18nKeys.ALL_KEYS.contains("mobile.chat.message.edited"))
        assertTrue(FloraI18nKeys.ALL_KEYS.contains("mobile.chat.report.category.abuse"))
        assertTrue(FloraI18nKeys.ALL_KEYS.contains("mobile.chat.safety.verify"))
        assertTrue(FloraI18nKeys.ALL_KEYS.contains("mobile.chat.voice.send"))
        assertEquals(1184, FloraI18nKeys.ALL_KEYS.size)
    }

    @Test
    fun `chat more menu rows follow dm and group variants`() {
        assertEquals(
            listOf(
                ThreadChatMenuId.SEARCH,
                ThreadChatMenuId.MEDIA,
                ThreadChatMenuId.PINNED,
                ThreadChatMenuId.MUTE,
                ThreadChatMenuId.SAFETY,
                ThreadChatMenuId.DELETE_CHAT,
            ),
            threadChatMenuItems(isGroup = false),
        )
        assertEquals(
            listOf(ThreadChatMenuId.ARCHIVE, ThreadChatMenuId.EXIT_GROUP),
            threadChatMenuItems(isGroup = true),
        )
        assertEquals(
            listOf(
                ThreadMuteMenuId.FOREVER,
                ThreadMuteMenuId.TEMPORARY,
                ThreadMuteMenuId.UNMUTE,
                ThreadMuteMenuId.SETTINGS,
            ),
            threadMuteMenuItems(),
        )
        assertFalse(threadMuteUnmuteEnabled(isMuted = false))
        assertTrue(threadMuteUnmuteEnabled(isMuted = true))
    }

    @Test
    fun `bubble menu rows, height and placement match rn`() {
        assertEquals(15f, threadBubbleMenuHeightDp(0), 0.001f)
        assertEquals(54f, threadBubbleMenuHeightDp(1), 0.001f)
        assertEquals(132f, threadBubbleMenuHeightDp(3), 0.001f)

        val own = threadBubbleMenuEntries(
            isFromMe = true,
            canReplyCopy = true,
            canReply = true,
            canDelete = true,
            canReport = false,
        )
        assertEquals(
            listOf(
                ThreadBubbleMenuId.REPLY,
                ThreadBubbleMenuId.COPY,
                ThreadBubbleMenuId.FORWARD,
                ThreadBubbleMenuId.PIN,
                ThreadBubbleMenuId.EDIT,
                ThreadBubbleMenuId.DELETE,
            ),
            own.map { it.id },
        )
        assertTrue(own.all { it.enabled })

        val peer = threadBubbleMenuEntries(
            isFromMe = false,
            canReplyCopy = false,
            canReply = false,
            canDelete = false,
            canReport = true,
        )
        assertEquals(
            listOf(
                ThreadBubbleMenuId.REPLY,
                ThreadBubbleMenuId.COPY,
                ThreadBubbleMenuId.FORWARD,
                ThreadBubbleMenuId.PIN,
                ThreadBubbleMenuId.REPORT,
            ),
            peer.map { it.id },
        )
        assertFalse(peer.first { it.id == ThreadBubbleMenuId.REPLY }.enabled)
        assertFalse(peer.first { it.id == ThreadBubbleMenuId.COPY }.enabled)
        assertTrue(peer.first { it.id == ThreadBubbleMenuId.REPORT }.enabled)
        assertFalse(own.any { it.id == ThreadBubbleMenuId.REPORT })
        assertFalse(
            peer.any { it.id == ThreadBubbleMenuId.EDIT || it.id == ThreadBubbleMenuId.DELETE },
        )

        assertEquals(ThreadMenuPlacement.BELOW, threadBubbleMenuPlacement(200f, 100f, 600f))
        assertEquals(ThreadMenuPlacement.ABOVE, threadBubbleMenuPlacement(400f, 100f, 600f))

        val below = threadBubbleMenuOffset(
            bubbleLeftDp = 300f,
            bubbleRightDp = 350f,
            bubbleTopDp = 150f,
            bubbleBottomDp = 190f,
            isFromMe = true,
            panelHeightDp = threadBubbleMenuHeightDp(6),
            feedTopDp = 100f,
            feedBottomDp = 600f,
            screenWidthDp = 360f,
        )
        assertEquals(150f, below.xDp, 0.001f)
        assertEquals(195f, below.topDp, 0.001f)

        val above = threadBubbleMenuOffset(
            bubbleLeftDp = 15f,
            bubbleRightDp = 130f,
            bubbleTopDp = 500f,
            bubbleBottomDp = 540f,
            isFromMe = false,
            panelHeightDp = 132f,
            feedTopDp = 100f,
            feedBottomDp = 600f,
            screenWidthDp = 360f,
        )
        assertEquals(15f, above.xDp, 0.001f)
        assertEquals(363f, above.topDp, 0.001f)

        val clampX = threadBubbleMenuOffset(
            bubbleLeftDp = 250f,
            bubbleRightDp = 390f,
            bubbleTopDp = 500f,
            bubbleBottomDp = 540f,
            isFromMe = true,
            panelHeightDp = 132f,
            feedTopDp = 100f,
            feedBottomDp = 600f,
            screenWidthDp = 360f,
        )
        assertEquals(160f, clampX.xDp, 0.001f)

        val clampLeft = threadBubbleMenuOffset(
            bubbleLeftDp = -12f,
            bubbleRightDp = 80f,
            bubbleTopDp = 150f,
            bubbleBottomDp = 190f,
            isFromMe = false,
            panelHeightDp = 132f,
            feedTopDp = 100f,
            feedBottomDp = 600f,
            screenWidthDp = 360f,
        )
        assertEquals(0f, clampLeft.xDp, 0.001f)

        val clampTop = threadBubbleMenuOffset(
            bubbleLeftDp = 15f,
            bubbleRightDp = 130f,
            bubbleTopDp = 150f,
            bubbleBottomDp = 190f,
            isFromMe = false,
            panelHeightDp = 249f,
            feedTopDp = 100f,
            feedBottomDp = 250f,
            screenWidthDp = 360f,
        )
        assertEquals(120f, clampTop.topDp, 0.001f)
    }

    @Test
    fun `message preview, reply and copy follow message state`() {
        val text = message("t", false, text = "  Привет  ")
        assertEquals("Привет", threadMessagePreview(text, copy))
        val photo = message(
            "p",
            false,
            kind = ThreadMessageKind.PHOTO,
            images = listOf(ThreadImageBlock()),
        )
        assertEquals("Фото", threadMessagePreview(photo, copy))
        val voice = message(
            "v",
            true,
            kind = ThreadMessageKind.VOICE,
            voiceDurationMs = 7000L,
            voiceWaveform = threadFixtureVoiceWaveform(),
        )
        assertEquals("Голосовое сообщение", threadMessagePreview(voice, copy))

        val decrypting = message("d", false, decrypt = ThreadDecryptState.DECRYPTING)
        assertFalse(threadCanReply(decrypting, copy))
        assertFalse(threadCanCopy(decrypting, copy))
        val sending = message("s", true, text = "a", sendStatus = ThreadSendStatus.SENDING)
        assertFalse(threadCanReply(sending, copy))
        assertTrue(threadCanCopy(sending, copy))
        val blank = message("e", false, text = "   ")
        assertFalse(threadCanReply(blank, copy))
        assertFalse(threadCanCopy(blank, copy))
        val failed = message("f", true, text = "a", sendStatus = ThreadSendStatus.FAILED)
        assertTrue(threadCanReply(failed, copy))
        assertTrue(threadCanCopy(failed, copy))

        assertTrue(threadCanDelete(message("own", true)))
        assertFalse(threadCanDelete(message("own-sending", true, sendStatus = ThreadSendStatus.SENDING)))
        assertFalse(threadCanDelete(message("peer", false)))
        assertTrue(threadCanReport(message("peer-ok", false, text = "a")))
        assertFalse(threadCanReport(message("peer-fail", false, decrypt = ThreadDecryptState.FAILED)))
        assertFalse(threadCanReport(message("own-report", true, text = "a")))
        assertFalse(threadCanReport(message("peer-sending", false, sendStatus = ThreadSendStatus.SENDING)))

        val draft = threadReplyDraftFromMessage(text, "Константин", "Вы", copy)!!
        assertEquals("t", draft.messageUuid)
        assertEquals("Константин", draft.authorName)
        assertEquals("Привет", draft.text)
        assertFalse(draft.isFromMe)
        assertFalse(draft.hasPhoto)
        assertFalse(draft.hasVoice)

        val own = threadReplyDraftFromMessage(voice, "Константин", "Вы", copy)!!
        assertEquals("Вы", own.authorName)
        assertTrue(own.isFromMe)
        assertTrue(own.hasVoice)
        assertFalse(own.hasPhoto)
        val photoReply = threadReplyDraftFromMessage(photo, "Константин", "Вы", copy)!!
        assertTrue(photoReply.hasPhoto)
        assertEquals("Фото", photoReply.text)
        assertNull(threadReplyDraftFromMessage(decrypting, "Константин", "Вы", copy))
        assertNull(threadReplyDraftFromMessage(blank, "Константин", "Вы", copy))

        assertEquals("Привет", sanitizeThreadCopyText("  Привет\u200B\uFEFF  "))
        assertEquals("a\nb\nc", sanitizeThreadCopyText("a\r\nb\rc\u0007\u0000"))
        assertEquals("a\tb", sanitizeThreadCopyText("a\tb"))
        assertEquals("Привет", threadMessageCopyText(message("t2", false, text = " Привет\u200B "), copy))
        assertEquals("Фото", threadMessageCopyText(photo, copy))
        assertEquals("", threadMessageCopyText(blank, copy))
    }

    @Test
    fun `message edit, delete and send state helpers mutate locally`() {
        val original = message("m", true, text = "было")
        assertNull(threadApplyEdit(original, "   "))
        val edited = threadApplyEdit(original, "  стало  ")!!
        assertEquals("стало", edited.text)
        assertTrue(edited.edited)
        val bounded = threadApplyEdit(original, "я".repeat(20), maxLength = 10)!!
        assertEquals(10, bounded.text.length)

        val sent = threadMessageSent(
            original.copy(sendStatus = ThreadSendStatus.SENDING, isRead = true),
        )
        assertNull(sent.sendStatus)
        assertFalse(sent.isRead)
        val failed = threadMessageFailed(original)
        assertEquals(ThreadSendStatus.FAILED, failed.sendStatus)

        val list = listOf(original, message("n", false, text = "другое"))
        assertEquals(edited, threadReplaceMessage(list, edited).first { it.id == "m" })
        assertEquals(listOf("m", "n"), threadRemoveMessage(list, "missing").map { it.id })
        assertEquals(listOf("n"), threadRemoveMessage(list, "m").map { it.id })
    }

    @Test
    fun `report categories list and default follow rn order`() {
        assertEquals(5, THREAD_REPORT_CATEGORIES.size)
        assertEquals(
            listOf("abuse", "threats", "spam", "csam", "other"),
            THREAD_REPORT_CATEGORIES.map { it.value },
        )
        assertEquals(ThreadReportCategory.ABUSE, threadReportCategoryDefault())
        for (category in THREAD_REPORT_CATEGORIES) {
            assertTrue(FloraI18nKeys.ALL_KEYS.contains(category.labelKey))
        }
    }

    @Test
    fun `group title validation and dirty flag mirror rn`() {
        assertEquals(
            ThreadGroupTitleResult.Error("mobile.chat.group.members_title_empty"),
            normalizeThreadGroupTitlePatch("   "),
        )
        assertEquals(
            ThreadGroupTitleResult.Error("mobile.chat.group.title_multiline"),
            normalizeThreadGroupTitlePatch("a\nb"),
        )
        assertEquals(
            ThreadGroupTitleResult.Error("mobile.chat.group.title_too_long"),
            normalizeThreadGroupTitlePatch("я".repeat(41)),
        )
        assertEquals(
            ThreadGroupTitleResult.Ok("я".repeat(40)),
            normalizeThreadGroupTitlePatch("я".repeat(40)),
        )
        assertEquals(
            ThreadGroupTitleResult.Ok("Flora Дизайн 2"),
            normalizeThreadGroupTitlePatch("  Flora Дизайн 2 "),
        )
        assertTrue(threadGroupTitleDirty("Flora Дизайн 2", "Flora Дизайн"))
        assertFalse(threadGroupTitleDirty(" Flora Дизайн ", "Flora Дизайн"))
    }

    @Test
    fun `group add candidates, kick rule and member labels`() {
        val info = ThreadGroupFixture.info()
        assertEquals("Flora Дизайн", info.title)
        assertEquals(4, info.members.size)
        assertEquals(2, info.addCandidates.size)
        assertTrue(info.isCreator)
        assertTrue(threadMemberCanKick(isCreator = true, isMe = false))
        assertFalse(threadMemberCanKick(isCreator = true, isMe = true))
        assertFalse(threadMemberCanKick(isCreator = false, isMe = false))

        val me = info.members.first { it.isMe }
        val test = info.members.first { it.userUuid == ThreadGroupFixture.MemberTest }
        val konstantin = info.members.first { it.userUuid == ThreadGroupFixture.MemberKonstantin }
        assertEquals("Егор", threadMemberDisplayName(me))
        assertEquals("test123", threadMemberDisplayName(test))
        assertEquals("@konstantin", threadMemberHandle(konstantin))
        assertEquals("@dashulya", threadMemberHandle(ThreadGroupMember("u", "@dashulya", "")))
        assertEquals("@…", threadMemberHandle(ThreadGroupMember("u", "  ", "Name")))
        assertEquals("Name", threadMemberDisplayName(ThreadGroupMember("u", " ", "Name")))

        val existing = listOf(ThreadGroupFixture.MemberKonstantin, ThreadGroupFixture.CandidateDashulya)
        assertEquals(
            listOf("dina_ozerskih"),
            threadFilterAddCandidates(info.addCandidates, existing, "").map { it.username },
        )
        assertEquals(
            listOf("dina_ozerskih"),
            threadFilterAddCandidates(info.addCandidates, existing, "ДИНА").map { it.username },
        )
        assertEquals(
            listOf("dashulya", "dina_ozerskih"),
            threadFilterAddCandidates(info.addCandidates, emptyList(), "").map { it.username },
        )
        assertEquals(
            emptyList<ThreadGroupMember>(),
            threadFilterAddCandidates(info.addCandidates, existing, "нет такого"),
        )
        assertEquals(
            emptyList<ThreadGroupMember>(),
            threadFilterAddCandidates(
                listOf(ThreadGroupMember(userUuid = " ", username = "x", displayName = "X")),
                emptyList(),
                "",
            ),
        )
    }

    @Test
    fun `safety number formats 128 hex and status keys`() {
        val hex = threadFixtureSafetyHex()
        assertEquals(128, hex.length)
        assertEquals(THREAD_SAFETY_NUMBER_HEX_LENGTH, hex.length)
        val formatted = formatThreadSafetyNumber(hex)!!
        val groups = formatted.split(" ")
        assertEquals(16, groups.size)
        assertTrue(groups.all { it.length == 8 })
        assertEquals(143, formatted.length)
        assertNull(formatThreadSafetyNumber("abc"))
        assertNull(formatThreadSafetyNumber("A".repeat(128)))
        assertNull(formatThreadSafetyNumber("g".repeat(128)))
        assertEquals("mobile.chat.safety.code_changed", threadSafetyStatusKey(ThreadSafetyStatus.CHANGED, false))
        assertEquals(
            "mobile.chat.safety.status_unchanged",
            threadSafetyStatusKey(ThreadSafetyStatus.UNCHANGED, false),
        )
        assertEquals(
            "mobile.chat.safety.status_verified",
            threadSafetyStatusKey(ThreadSafetyStatus.UNCHANGED, true),
        )
        assertEquals("mobile.chat.safety.status_new", threadSafetyStatusKey(ThreadSafetyStatus.NEW, false))

        val ready = ThreadSafetyViewState.Ready(groups = formatted)
        val verified = threadSafetyVerifyLocal(ready) as ThreadSafetyViewState.Ready
        assertEquals(ThreadSafetyStatus.UNCHANGED, verified.status)
        assertTrue(verified.verified)
        assertEquals(formatted, verified.groups)
        assertEquals(ThreadSafetyViewState.Loading, threadSafetyVerifyLocal(ThreadSafetyViewState.Loading))
        assertEquals(ThreadSafetyViewState.Idle, threadSafetyVerifyLocal(ThreadSafetyViewState.Idle))
        for (reason in ThreadSafetyUnavailableReason.entries) {
            assertTrue(FloraI18nKeys.ALL_KEYS.contains(reason.messageKey))
        }
    }

    @Test
    fun `voice duration, bar height and waveform bucketing`() {
        assertEquals("0:00", formatThreadVoiceDuration(0L))
        assertEquals("0:00", formatThreadVoiceDuration(-500L))
        assertEquals("0:01", formatThreadVoiceDuration(500L))
        assertEquals("0:07", formatThreadVoiceDuration(7000L))
        assertEquals("0:59", formatThreadVoiceDuration(58_500L))
        assertEquals("1:00", formatThreadVoiceDuration(59_600L))
        assertEquals("1:00", formatThreadVoiceDuration(60_000L))
        assertEquals("2:05", formatThreadVoiceDuration(125_000L))

        assertEquals(6f, threadVoiceBarHeightDp(0f), 0.001f)
        assertEquals(6f, threadVoiceBarHeightDp(-1f), 0.001f)
        assertEquals(28f, threadVoiceBarHeightDp(1f), 0.001f)
        assertEquals(28f, threadVoiceBarHeightDp(2f), 0.001f)
        assertEquals(17f, threadVoiceBarHeightDp(0.5f), 0.001f)

        assertEquals(emptyList<Float>(), bucketThreadVoiceWaveform(listOf(1f), 0))
        assertEquals(
            List(THREAD_VOICE_WAVE_BAR_COUNT) { THREAD_VOICE_WAVE_MIN_LEVEL },
            bucketThreadVoiceWaveform(emptyList(), THREAD_VOICE_WAVE_BAR_COUNT),
        )
        assertEquals(List(4) { 1f }, bucketThreadVoiceWaveform(List(16) { 1f }, 4))
        assertEquals(
            List(3) { THREAD_VOICE_WAVE_MIN_LEVEL },
            bucketThreadVoiceWaveform(List(9) { 0.01f }, 3),
        )
        assertEquals(
            listOf(0.9f, 0.5f),
            bucketThreadVoiceWaveform(listOf(0.2f, 0.9f, 0.1f, 0.5f), 2),
        )

        val fixture = threadFixtureVoiceWaveform()
        assertEquals(THREAD_VOICE_WAVE_BAR_COUNT, fixture.size)
        assertTrue(fixture.all { it >= THREAD_VOICE_WAVE_MIN_LEVEL && it <= 1f })
        assertEquals(fixture, threadFixtureVoiceWaveform(seed = 7))
        assertTrue(fixture != threadFixtureVoiceWaveform(seed = 8))
        assertEquals(THREAD_VOICE_WAVE_BAR_COUNT, threadVoiceBars(emptyList()).size)
        assertEquals(
            List(THREAD_VOICE_WAVE_BAR_COUNT) { THREAD_VOICE_WAVE_MIN_LEVEL },
            threadVoiceBars(emptyList()),
        )
        val bars = threadVoiceBars(fixture)
        assertEquals(THREAD_VOICE_WAVE_BAR_COUNT, bars.size)
        assertTrue(bars.all { it >= THREAD_VOICE_WAVE_MIN_LEVEL && it <= 1f })
    }

    @Test
    fun `emoji insertion clamps the draft`() {
        assertEquals("Привет😀", insertThreadEmoji("Привет", "😀"))
        assertEquals("😀", insertThreadEmoji("", "😀"))
        val full = "a".repeat(THREAD_COMPOSE_MAX_LENGTH)
        assertEquals(THREAD_COMPOSE_MAX_LENGTH, insertThreadEmoji(full, "😀").length)
        val almost = "a".repeat(THREAD_COMPOSE_MAX_LENGTH - 2)
        assertEquals(THREAD_COMPOSE_MAX_LENGTH, insertThreadEmoji(almost, "😀").length)
    }

    @Test
    fun `composer photo strip enforces limits and unique ids`() {
        assertTrue(threadCanAddDraftImage(emptyList()))
        val ten = List(THREAD_MAX_DRAFT_IMAGES) { ThreadDraftImage("img-$it") }
        assertFalse(threadCanAddDraftImage(ten))
        assertEquals(
            THREAD_MAX_DRAFT_IMAGES,
            threadDraftImageAdd(ten.dropLast(1), ThreadDraftImage("img-9")).size,
        )
        assertEquals(ten, threadDraftImageAdd(ten, ThreadDraftImage("img-x")))
        assertEquals(listOf("img-0", "img-2"), threadDraftImageRemove(ten.take(3), 1).map { it.id })
        assertEquals(ten.take(3), threadDraftImageRemove(ten.take(3), 5))
        assertEquals(ten.take(3), threadDraftImageRemove(ten.take(3), -1))
        assertEquals(emptyList<ThreadDraftImage>(), threadDraftImageRemove(emptyList(), 0))
        assertEquals("draft-image-100-0", threadDraftImageNextId(emptyList(), 100L))
        assertEquals(
            "draft-image-100-1",
            threadDraftImageNextId(listOf(ThreadDraftImage("draft-image-100-0")), 100L),
        )
        assertEquals(
            "draft-image-100-2",
            threadDraftImageNextId(
                listOf(
                    ThreadDraftImage("draft-image-100-0"),
                    ThreadDraftImage("draft-image-100-1"),
                ),
                100L,
            ),
        )
    }

    @Test
    fun `collage height and cells match rn geometry`() {
        assertEquals(0f, threadCollageHeightDp(0), 0.001f)
        assertEquals(0f, threadCollageHeightDp(1), 0.001f)
        assertEquals(150f, threadCollageHeightDp(2), 0.001f)
        assertEquals(150f, threadCollageHeightDp(3), 0.001f)
        assertEquals(155f, threadCollageHeightDp(4), 0.001f)
        assertEquals(310f, threadCollageHeightDp(5), 0.001f)
        assertEquals(310f, threadCollageHeightDp(6), 0.001f)
        assertEquals(390f, threadCollageHeightDp(7), 0.001f)
        assertEquals(470f, threadCollageHeightDp(10), 0.001f)
        assertEquals(470f, threadCollageHeightDp(12), 0.001f)

        assertEquals(emptyList<ThreadCollageCell>(), threadCollageCells(300f, 0))
        assertEquals(listOf(ThreadCollageCell(0f, 0f, 300f, 150f)), threadCollageCells(300f, 1))
        assertEquals(
            listOf(
                ThreadCollageCell(0f, 0f, 147f, 150f),
                ThreadCollageCell(152f, 0f, 147f, 150f),
            ),
            threadCollageCells(300f, 2),
        )
        assertEquals(
            listOf(
                ThreadCollageCell(0f, 0f, 196f, 150f),
                ThreadCollageCell(201f, 0f, 98f, 72f),
                ThreadCollageCell(201f, 77f, 98f, 72f),
            ),
            threadCollageCells(300f, 3),
        )
        val four = threadCollageCells(300f, 4)
        assertEquals(4, four.size)
        assertEquals(ThreadCollageCell(0f, 0f, 147f, 75f), four[0])
        assertEquals(ThreadCollageCell(152f, 0f, 147f, 75f), four[1])
        assertEquals(ThreadCollageCell(0f, 80f, 147f, 75f), four[2])
        assertEquals(ThreadCollageCell(152f, 80f, 147f, 75f), four[3])

        val tenCells = threadCollageCells(300f, 10)
        assertEquals(10, tenCells.size)
        assertEquals(ThreadCollageCell(0f, 0f, 147f, 150f), tenCells[0])
        assertEquals(ThreadCollageCell(152f, 0f, 147f, 150f), tenCells[1])
        assertEquals(ThreadCollageCell(0f, 155f, 147f, 75f), tenCells[2])
        assertEquals(ThreadCollageCell(0f, 235f, 147f, 75f), tenCells[4])
        assertEquals(ThreadCollageCell(152f, 395f, 147f, 75f), tenCells[9])
        assertEquals(
            threadCollageHeightDp(10),
            tenCells.maxOf { it.yDp + it.heightDp },
            0.001f,
        )
        assertTrue(tenCells.all { it.widthDp > 0f && it.heightDp > 0f })
        assertTrue(tenCells.all { it.xDp + it.widthDp <= 300f })
    }

    @Test
    fun `reply quote and media layouts extend heights`() {
        val ctx = ThreadBubbleContext(screenWidthDp = 360f, isFromMe = false)
        val line = ThreadMeasuredLine("хорошо", 50f)
        val plain = layoutThreadTextBubble(ctx, listOf(line), timeLabelWidthDp = 40f, hasReceipt = false)
        val quoted = layoutThreadTextBubble(
            ctx,
            listOf(line),
            timeLabelWidthDp = 40f,
            hasReceipt = false,
            hasReplyQuote = true,
        )
        assertEquals(plain.heightDp + THREAD_REPLY_QUOTE_HEIGHT_DP, quoted.heightDp, 0.001f)
        assertEquals(plain.widthDp, quoted.widthDp, 0.001f)
        assertEquals(THREAD_REPLY_QUOTE_HEIGHT_DP, quoted.replyQuoteHeightDp, 0.001f)
        assertEquals(0f, plain.replyQuoteHeightDp, 0.001f)
        val plainPlacement = resolveThreadBubblePlacements(plain)
        val quotedPlacement = resolveThreadBubblePlacements(quoted)
        assertEquals(
            THREAD_REPLY_QUOTE_HEIGHT_DP,
            quotedPlacement.lines.first().yDp - plainPlacement.lines.first().yDp,
            0.001f,
        )
        assertEquals(
            THREAD_REPLY_QUOTE_HEIGHT_DP,
            quotedPlacement.metaRowTopDp - plainPlacement.metaRowTopDp,
            0.001f,
        )

        val single = layoutThreadPhotoBubble(
            ctx,
            imageRatio = 0.75f,
            captionLines = null,
            timeLabelWidthDp = 40f,
            hasReceipt = false,
        )
        assertEquals(270f, single.widthDp, 0.001f)
        assertEquals(360f, single.heightDp, 0.001f)
        assertEquals(360f, single.imageHeightDp, 0.001f)
        val singleQuoted = layoutThreadPhotoBubble(
            ctx,
            imageRatio = 0.75f,
            captionLines = null,
            timeLabelWidthDp = 40f,
            hasReceipt = false,
            hasReplyQuote = true,
        )
        assertEquals(single.heightDp + THREAD_REPLY_QUOTE_HEIGHT_DP, singleQuoted.heightDp, 0.001f)

        val collage = layoutThreadCollageBubble(
            ctx,
            imageCount = 4,
            captionLines = null,
            timeLabelWidthDp = 40f,
            hasReceipt = false,
        )
        assertEquals(270f, collage.widthDp, 0.001f)
        assertEquals(155f, collage.heightDp, 0.001f)
        assertEquals(155f, collage.imageHeightDp, 0.001f)
        assertTrue(collage.isCollage)
        assertTrue(collage.isPhotoCard)
        assertFalse(collage.isVoiceOnly)

        val caption = listOf(ThreadMeasuredLine("Смотри, какие виды", 150f))
        val collageCaptioned = layoutThreadCollageBubble(
            ctx,
            imageCount = 4,
            captionLines = caption,
            timeLabelWidthDp = 40f,
            hasReceipt = false,
        )
        assertEquals(155f + 45f, collageCaptioned.heightDp, 0.001f)
        assertEquals(155f, collageCaptioned.imageHeightDp, 0.001f)
        assertEquals(45f, collageCaptioned.captionHeightDp, 0.001f)
        val collagePlacement = resolveThreadBubblePlacements(collageCaptioned)
        assertEquals(165f, collagePlacement.lines.first().yDp, 0.001f)
        val collageQuoted = layoutThreadCollageBubble(
            ctx,
            imageCount = 4,
            captionLines = caption,
            timeLabelWidthDp = 40f,
            hasReceipt = false,
            hasReplyQuote = true,
        )
        assertEquals(collageCaptioned.heightDp + THREAD_REPLY_QUOTE_HEIGHT_DP, collageQuoted.heightDp, 0.001f)
        assertEquals(
            230f,
            resolveThreadBubblePlacements(collageQuoted).lines.first().yDp,
            0.001f,
        )

        val voiceOnly = layoutThreadVoiceBubble(
            ctx,
            captionLines = null,
            timeLabelWidthDp = 40f,
            hasReceipt = true,
        )
        assertEquals(72f, voiceOnly.heightDp, 0.001f)
        assertEquals(270f, voiceOnly.widthDp, 0.001f)
        assertTrue(voiceOnly.isVoiceOnly)
        val voiceQuoted = layoutThreadVoiceBubble(
            ctx,
            captionLines = null,
            timeLabelWidthDp = 40f,
            hasReceipt = true,
            hasReplyQuote = true,
        )
        assertEquals(72f + THREAD_REPLY_QUOTE_HEIGHT_DP, voiceQuoted.heightDp, 0.001f)
        val voiceCaptioned = layoutThreadVoiceBubble(
            ctx,
            captionLines = caption,
            timeLabelWidthDp = 40f,
            hasReceipt = false,
        )
        assertEquals(270f, voiceCaptioned.widthDp, 0.001f)
        assertFalse(voiceCaptioned.isVoiceOnly)
        val expectedTop = THREAD_VOICE_CAPTION_PADDING_V_DP * 2f + THREAD_VOICE_CARD_HEIGHT_DP +
            THREAD_VOICE_CAPTION_INNER_GAP_DP + THREAD_VOICE_CAPTION_TOP_GAP_DP
        assertEquals(67f, expectedTop, 0.001f)
        assertEquals(expectedTop, voiceCaptioned.contentTopOverrideDp!!, 0.001f)
        assertEquals(expectedTop + 45f, voiceCaptioned.heightDp, 0.001f)
        assertEquals(
            expectedTop,
            resolveThreadBubblePlacements(voiceCaptioned).lines.first().yDp,
            0.001f,
        )
    }

    @Test
    fun `thread overlay fixtures expose deterministic state`() {
        val fixtures = listOf(
            FloraShellFixture.MessagesThreadMoreMenu,
            FloraShellFixture.MessagesThreadBubbleMenu,
            FloraShellFixture.MessagesThreadReport,
            FloraShellFixture.MessagesThreadMembers,
            FloraShellFixture.MessagesThreadSafety,
            FloraShellFixture.MessagesThreadSafetyVerified,
            FloraShellFixture.MessagesThreadIdentityWarning,
            FloraShellFixture.MessagesThreadUnlock,
            FloraShellFixture.MessagesThreadVoice,
            FloraShellFixture.MessagesThreadEmoji,
            FloraShellFixture.MessagesThreadReply,
            FloraShellFixture.MessagesThreadPhoto,
            FloraShellFixture.MessagesThreadStates,
        )
        for (fixture in fixtures) {
            assertTrue(ThreadFixture.isThreadFixture(fixture))
            assertFalse(ThreadFixture.keyboard(fixture))
        }
        assertTrue(ThreadFixture.initialMoreMenuOpen(FloraShellFixture.MessagesThreadMoreMenu))
        assertFalse(ThreadFixture.initialMoreMenuOpen(FloraShellFixture.MessagesThread))
        assertEquals(
            ThreadFixture.BubbleMenuTargetId,
            ThreadFixture.initialBubbleMenuTarget(FloraShellFixture.MessagesThreadBubbleMenu),
        )
        assertNull(ThreadFixture.initialBubbleMenuTarget(FloraShellFixture.MessagesThread))
        assertTrue(ThreadFixture.initialReportOpen(FloraShellFixture.MessagesThreadReport))
        assertTrue(ThreadFixture.initialMembersOpen(FloraShellFixture.MessagesThreadMembers))
        assertTrue(ThreadFixture.initialSafetyOpen(FloraShellFixture.MessagesThreadSafety))
        assertTrue(ThreadFixture.initialSafetyOpen(FloraShellFixture.MessagesThreadSafetyVerified))
        assertFalse(ThreadFixture.initialSafetyOpen(FloraShellFixture.MessagesThreadIdentityWarning))
        assertTrue(ThreadFixture.initialUnlockOpen(FloraShellFixture.MessagesThreadUnlock))
        assertTrue(ThreadFixture.initialEmojiOpen(FloraShellFixture.MessagesThreadEmoji))
        assertEquals(
            ThreadFixture.ReplyTargetId,
            ThreadFixture.initialReplyTargetId(FloraShellFixture.MessagesThreadReply),
        )
        assertNull(ThreadFixture.initialReplyTargetId(FloraShellFixture.MessagesThread))
        assertFalse(ThreadFixture.initialEmojiOpen(FloraShellFixture.MessagesThreadMoreMenu))
        assertFalse(ThreadFixture.initialReportOpen(FloraShellFixture.MessagesThreadMembers))

        val voiceState = ThreadFixture.initialVoiceState(FloraShellFixture.MessagesThreadVoice)
        assertTrue(voiceState.active)
        assertTrue(voiceState.recording)
        assertEquals(ThreadFixture.VoiceFixtureElapsedMs, voiceState.elapsedMs)
        assertEquals(THREAD_VOICE_WAVE_BAR_COUNT, voiceState.waveform.size)
        assertFalse(ThreadFixture.initialVoiceState(FloraShellFixture.MessagesThread).active)

        val drafts = ThreadFixture.initialDraftImages(FloraShellFixture.MessagesThreadPhoto)
        assertEquals(3, drafts.size)
        assertTrue(drafts.last().preparing)
        assertFalse(drafts.first().preparing)
        assertTrue(ThreadFixture.initialDraftImages(FloraShellFixture.MessagesThread).isEmpty())

        val safety = ThreadFixture.initialSafetyState(FloraShellFixture.MessagesThreadSafety)
                as ThreadSafetyViewState.Ready
        assertEquals(16, safety.groups.split(" ").size)
        assertEquals(ThreadSafetyStatus.NEW, safety.status)
        assertFalse(safety.verified)
        val verifiedSafety = ThreadFixture.initialSafetyState(
            FloraShellFixture.MessagesThreadSafetyVerified,
        ) as ThreadSafetyViewState.Ready
        assertEquals(safety.groups, verifiedSafety.groups)
        assertEquals(ThreadSafetyStatus.UNCHANGED, verifiedSafety.status)
        assertTrue(verifiedSafety.verified)
        assertEquals(
            ThreadSafetyViewState.Idle,
            ThreadFixture.initialSafetyState(FloraShellFixture.MessagesThreadIdentityWarning),
        )
        assertEquals(
            ThreadSafetyViewState.Idle,
            ThreadFixture.initialSafetyState(FloraShellFixture.MessagesThread),
        )
        assertEquals(
            ThreadReportCategory.ABUSE,
            ThreadFixture.initialReportCategory(FloraShellFixture.MessagesThreadReport),
        )
        assertEquals("Flora Дизайн", ThreadFixture.groupInfo(FloraShellFixture.MessagesThreadMembers).title)
        assertEquals(
            "Flora Дизайн 2",
            ThreadFixture.membersDraftTitle(FloraShellFixture.MessagesThreadMembers),
        )
        assertEquals("Flora Дизайн", ThreadFixture.membersDraftTitle(FloraShellFixture.MessagesThread))

        val reply = ThreadFixture.messages(FloraShellFixture.MessagesThreadReply, nowMillis = nowUtc)
        assertEquals(5, reply.size)
        val quoting = reply.first { it.id == ThreadFixture.EditingMessageId }
        assertEquals("Константин", quoting.replyTo!!.authorName)
        assertEquals("Установил обновление через приложение", quoting.replyTo!!.text)
        assertFalse(quoting.replyTo!!.isFromMe)
        assertTrue(reply.first().replyTo == null)
        val replyTarget = reply.first { it.id == ThreadFixture.ReplyTargetId }
        val draft = threadReplyDraftFromMessage(replyTarget, "Константин", "Вы", copy)!!
        assertEquals(ThreadFixture.ReplyTargetId, draft.messageUuid)
        assertEquals("Константин", draft.authorName)
        assertEquals("Как дела? 👋", draft.text)

        val photo = ThreadFixture.messages(FloraShellFixture.MessagesThreadPhoto, nowMillis = nowUtc)
        assertEquals(6, photo.size)
        assertEquals("fixture-collage", photo.last().id)
        assertTrue(photo.last().hasCollage)
        assertEquals(3, photo.last().images.size)
        assertEquals("Смотри, какие виды", photo.last().text)

        val voice = ThreadFixture.messages(FloraShellFixture.MessagesThreadVoice, nowMillis = nowUtc)
        assertEquals(7, voice.size)
        assertEquals(ThreadMessageKind.VOICE, voice[5].kind)
        assertEquals(12_000L, voice[5].voiceDurationMs)
        assertEquals(THREAD_VOICE_WAVE_BAR_COUNT, voice[5].voiceWaveform.size)
        assertFalse(voice[5].isFromMe)
        assertEquals(ThreadMessageKind.VOICE, voice[6].kind)
        assertEquals(7_000L, voice[6].voiceDurationMs)
        assertTrue(voice[6].isFromMe)

        val states = ThreadFixture.messages(FloraShellFixture.MessagesThreadStates, nowMillis = nowUtc)
        assertEquals(7, states.size)
        val edited = states.first { it.id == ThreadFixture.EditingMessageId }
        assertEquals("хорошо!", edited.text)
        assertTrue(edited.edited)
        assertEquals(
            ThreadSendStatus.FAILED,
            states.first { it.id == "fixture-failed" }.sendStatus,
        )
        assertEquals(
            ThreadSendStatus.SENDING,
            states.first { it.id == "fixture-sending" }.sendStatus,
        )
        assertEquals(
            ThreadFixture.baselineMessages(),
            ThreadFixture.messages(FloraShellFixture.MessagesThreadKeyboard, nowMillis = nowUtc),
        )
    }

    @Test
    fun `loadMessages downloads a single wire above FFI_MAX_PAYLOAD through api download`() =
        runBlocking {
            val conv = "00000000-0000-4000-8000-000000000777"
            val wire = "fscp2:" + "A".repeat(299_994)
            val body =
                """{"items":[{"messageUuid":"big-1","encryptedPayload":"$wire"}],"nextCursor":null}"""
            val dir = Files.createTempDirectory("flora-messages-download-test").toFile()
            try {
                val sandbox = DownloadsSandbox(dir)
                val transport = OversizedMessagesTransport(sandbox, body)
                val client = FfiClient(transport)
                assertEquals(77L, client.subscribe(FfiAbi.ALL_EVENTS_MASK))
                try {
                    val page = MessagesApi(FloraApiClient(client, downloadSandbox = sandbox))
                        .loadMessages(conversationUuid = conv, limit = 1)
                    assertNotNull(page)
                    assertEquals(listOf("big-1"), page?.items?.map { it.messageUuid })
                    assertEquals(wire, page?.items?.single()?.encryptedPayload)
                    assertEquals(
                        listOf(FfiAbi.COMMAND_API_REQUEST, FfiAbi.COMMAND_API_DOWNLOAD),
                        transport.kinds,
                    )
                    assertEquals(
                        "/api/messaging/conversations/$conv/messages?take=1",
                        transport.downloadedPath,
                    )
                    assertFalse(requireNotNull(sandbox.lastFile).exists())
                } finally {
                    client.unsubscribe()
                }
            } finally {
                dir.deleteRecursively()
            }
        }

    @Test
    fun `sendMessage streams an oversized body through api upload and recovers the sent message`() =
        runBlocking {
            val conv = "00000000-0000-4000-8000-000000000778"
            val wire = "fscp2:" + "B".repeat(140_000)
            val pageBody = "{\"items\":[{\"messageUuid\":\"sent-big-1\"," +
                "\"encryptedForMe\":\"$wire\"," +
                "\"createdAt\":\"2026-12-26T12:00:00Z\",\"isFromMe\":true}]," +
                "\"nextCursor\":null}"
            val dir = Files.createTempDirectory("flora-messages-upload-test").toFile()
            try {
                val sandbox = DownloadsSandbox(dir)
                val transport = OversizedMessagesTransport(
                    sandbox,
                    pageBody,
                    rejectRequests = false,
                )
                val client = FfiClient(transport)
                assertEquals(77L, client.subscribe(FfiAbi.ALL_EVENTS_MASK))
                try {
                    val api = MessagesApi(
                        FloraApiClient(
                            client,
                            downloadSandbox = sandbox,
                            uploadSandbox = sandbox,
                        ),
                    )
                    val sent = api.sendMessage(conv, wire)
                    assertNotNull(sent)
                    assertEquals("sent-big-1", sent?.messageUuid)
                    assertEquals("2026-12-26T12:00:00Z", sent?.createdAt)
                    assertEquals(wire, sent?.encryptedForMe)
                    assertEquals(
                        listOf(FfiAbi.COMMAND_API_UPLOAD, FfiAbi.COMMAND_API_REQUEST),
                        transport.kinds,
                    )
                    assertEquals(
                        "/api/messaging/conversations/$conv/messages",
                        transport.uploadedPath,
                    )
                    assertEquals(
                        "/api/messaging/conversations/$conv/messages?take=5",
                        transport.lookedUpPath,
                    )
                    val uploaded = Json.parseToJsonElement(requireNotNull(transport.uploadedBody))
                    val obj = uploaded.jsonObject
                    assertEquals(wire, obj["encryptedForReceiver"]?.jsonPrimitive?.content)
                    assertEquals(wire, obj["encryptedForSender"]?.jsonPrimitive?.content)
                    assertFalse(requireNotNull(sandbox.lastFile).exists())
                } finally {
                    client.unsubscribe()
                }
            } finally {
                dir.deleteRecursively()
            }
        }

    private class DownloadsSandbox(private val root: File) : ApiDownloadSandbox, ApiUploadSandbox {
        val files = LinkedHashMap<String, File>()
        var lastFile: File? = null

        override fun register(name: String): String? {
            val handle = "handle:$name"
            val file = File(root, name)
            files[handle] = file
            lastFile = file
            return handle
        }

        override fun resolve(handle: String): File? = files[handle]

        override fun unregister(handle: String) {
            files.remove(handle)
        }
    }

    private class OversizedMessagesTransport(
        private val sandbox: DownloadsSandbox,
        private val body: String,
        private val rejectRequests: Boolean = true,
    ) : FfiTransport {
        val kinds = ArrayList<Int>()
        var downloadedPath: String? = null
        var uploadedPath: String? = null
        var uploadedBody: String? = null
        var lookedUpPath: String? = null
        private val pending = ArrayDeque<ByteArray>()

        override fun available(): Boolean = true

        override fun abiVersion(): Int = FfiAbi.FFI_ABI_VERSION

        override fun subscribe(mask: Int): Long = 77L

        override fun unsubscribe(id: Long): Int = FfiAbi.OK

        override fun pollEvents(capacity: Int, report: LongArray): ByteArray? =
            synchronized(pending) {
                val bytes = pending.removeFirstOrNull()
                if (bytes == null) {
                    report[0] = FfiAbi.OK.toLong()
                    report[1] = 0L
                    null
                } else {
                    report[0] = FfiAbi.OK.toLong()
                    report[1] = bytes.size.toLong()
                    bytes
                }
            }

        override fun command(kind: Int, requestId: Long, payload: ByteArray?): Int {
            kinds += kind
            when (kind) {
                FfiAbi.COMMAND_API_REQUEST -> {
                    val dto = Json.decodeFromString(
                        BridgeApiRequestDto.serializer(),
                        String(requireNotNull(payload), Charsets.UTF_8),
                    )
                    if (rejectRequests) {
                        enqueue(
                            frame(
                                FfiAbi.EVENT_COMMAND_COMPLETED,
                                Json.encodeToString(
                                    CommandResultDto.serializer(),
                                    CommandResultDto(
                                        requestId = requestId,
                                        status = BridgeCommandStatus.Rejected,
                                        errorCode = FfiAbi.PAYLOAD_TOO_LARGE,
                                        error = "api.response body exceeds FFI_MAX_PAYLOAD",
                                    ),
                                ),
                            ),
                        )
                    } else {
                        lookedUpPath = dto.pathAndQuery
                        enqueue(
                            apiResponseFrame(requestId, 200, body),
                            frame(
                                FfiAbi.EVENT_COMMAND_COMPLETED,
                                Json.encodeToString(
                                    CommandResultDto.serializer(),
                                    CommandResultDto(
                                        requestId = requestId,
                                        status = BridgeCommandStatus.Ok,
                                        errorCode = null,
                                        error = null,
                                    ),
                                ),
                            ),
                        )
                    }
                }
                FfiAbi.COMMAND_API_UPLOAD -> {
                    val dto = Json.decodeFromString(
                        BridgeApiUploadRequestDto.serializer(),
                        String(requireNotNull(payload), Charsets.UTF_8),
                    )
                    uploadedPath = dto.pathAndQuery
                    uploadedBody = requireNotNull(sandbox.files[dto.fileHandle]).readText()
                    enqueue(
                        apiResponseFrame(requestId, 201, null),
                        frame(
                            FfiAbi.EVENT_COMMAND_COMPLETED,
                            Json.encodeToString(
                                CommandResultDto.serializer(),
                                CommandResultDto(
                                    requestId = requestId,
                                    status = BridgeCommandStatus.Ok,
                                    errorCode = null,
                                    error = null,
                                ),
                            ),
                        ),
                    )
                }
                FfiAbi.COMMAND_API_DOWNLOAD -> {
                    val dto = Json.decodeFromString(
                        BridgeApiDownloadRequestDto.serializer(),
                        String(requireNotNull(payload), Charsets.UTF_8),
                    )
                    downloadedPath = dto.pathAndQuery
                    requireNotNull(sandbox.files[dto.fileHandle]).writeText(body)
                    enqueue(
                        frame(
                            FfiAbi.EVENT_API_RESPONSE,
                            Json.encodeToString(
                                BridgeApiResponseDto.serializer(),
                                BridgeApiResponseDto(
                                    body = null,
                                    headers = BridgeApiResponseHeadersDto(
                                        cacheControl = null,
                                        contentType = "application/json",
                                        etag = null,
                                        requestId = "req-$requestId",
                                        retryAfter = null,
                                    ),
                                    requestId = requestId,
                                    status = 200,
                                ),
                            ),
                        ),
                        frame(
                            FfiAbi.EVENT_COMMAND_COMPLETED,
                            Json.encodeToString(
                                CommandResultDto.serializer(),
                                CommandResultDto(
                                    requestId = requestId,
                                    status = BridgeCommandStatus.Ok,
                                    errorCode = null,
                                    error = null,
                                ),
                            ),
                        ),
                    )
                }
                else -> error("unexpected command kind $kind")
            }
            FloraClientFfiNative.wakeHandler?.invoke()
            return FfiAbi.OK
        }

        override fun cancel(requestId: Long): Int = FfiAbi.OK

        override fun configureStateStore(path: String): Int = FfiAbi.OK

        private fun enqueue(vararg frames: ByteArray) {
            val combined = frames.reduce { acc, bytes -> acc + bytes }
            synchronized(pending) { pending.addLast(combined) }
        }

        private fun apiResponseFrame(requestId: Long, status: Int, body: String?): ByteArray =
            frame(
                FfiAbi.EVENT_API_RESPONSE,
                Json.encodeToString(
                    BridgeApiResponseDto.serializer(),
                    BridgeApiResponseDto(
                        body = body,
                        headers = BridgeApiResponseHeadersDto(
                            cacheControl = null,
                            contentType = "application/json",
                            etag = null,
                            requestId = "req-$requestId",
                            retryAfter = null,
                        ),
                        requestId = requestId,
                        status = status,
                    ),
                ),
            )

        private fun frame(kind: Int, payload: String): ByteArray {
            val bytes = payload.toByteArray(Charsets.UTF_8)
            return ByteBuffer.allocate(FfiAbi.ENVELOPE_SIZE + bytes.size)
                .order(ByteOrder.nativeOrder())
                .putInt(FfiAbi.ENVELOPE_VERSION)
                .putInt(kind)
                .putLong(0L)
                .putInt(1)
                .putInt(bytes.size)
                .put(bytes)
                .array()
        }
    }

    private fun messagesJsonResponse(body: String): ApiResult = ApiResult.Response(
        status = 200,
        headers = BridgeApiResponseHeadersDto(
            cacheControl = null,
            contentType = "application/json",
            etag = null,
            requestId = null,
            retryAfter = null,
        ),
        rawBody = body,
        body = Json.parseToJsonElement(body),
    )

    private class FakeMessagesTransport(
        private val respond: (String) -> ApiResult,
    ) : MessagesTransport {
        val paths = mutableListOf<String>()

        override suspend fun get(pathAndQuery: String): ApiResult {
            paths += pathAndQuery
            return respond(pathAndQuery)
        }

        override suspend fun post(pathAndQuery: String, body: JsonElement): ApiResult =
            error("loaders only issue GET")

        override suspend fun delete(pathAndQuery: String): ApiResult =
            error("loaders only issue GET")
    }

    private fun dto(
        id: String,
        wire: String = "",
        fromMe: Boolean = false,
        sender: String = "peer-1",
        createdAt: String = "2026-12-26T12:00:00Z",
        read: Boolean = false,
    ): ThreadMessageDto = ThreadMessageDto(
        messageUuid = id,
        senderUserUuid = sender,
        encryptedPayload = wire,
        createdAt = createdAt,
        isFromMe = fromMe,
        isRead = read,
    )

    private fun pageOf(
        vararg items: ThreadMessageDto,
        nextCursor: String? = null,
    ): ThreadMessagesPage = ThreadMessagesPage(items = items.toList(), nextCursor = nextCursor)

    @Test
    fun `mergeThreadPages dedupes by message id keeps fresh values and preserves order`() {
        val cached = pageOf(
            dto("m1", wire = "old-1"),
            dto("m2", wire = "old-2", read = false),
            dto("m3", wire = "same-3"),
            nextCursor = "cached-cursor",
        )
        val fresh = pageOf(
            dto("m2", wire = "fresh-2", read = true),
            dto("m3", wire = "same-3"),
            dto("m4", wire = "fresh-4"),
            nextCursor = "fresh-cursor",
        )

        val merged = requireNotNull(mergeThreadPages(cached, fresh))

        assertEquals(listOf("m1", "m2", "m3", "m4"), merged.items.map { it.messageUuid })
        assertEquals("old-1", merged.items[0].encryptedPayload)
        assertEquals("fresh-2", merged.items[1].encryptedPayload)
        assertTrue(merged.items[1].isRead)
        assertEquals("fresh-4", merged.items[3].encryptedPayload)
        assertEquals("fresh-cursor", merged.nextCursor)

        assertEquals(fresh, mergeThreadPages(null, fresh))
        assertEquals(cached, mergeThreadPages(cached, null))
        assertNull(mergeThreadPages(null, null))
    }

    @Test
    fun `threadDecryptTargets excludes decrypted ids wires and plaintext rows`() {
        val page = pageOf(
            dto("m1", wire = "fscp2:wire-1"),
            dto("m2", wire = " fscp2:wire-2 "),
            dto("m3", wire = "fscp2:wire-3"),
            dto("m4", wire = "plain text"),
            dto("m5", wire = "fscp1:legacy-wire"),
            dto("m6", wire = "   "),
        )

        val targets = threadDecryptTargets(
            page = page,
            decryptedMessageUuids = setOf("m1"),
            decryptedWires = setOf("fscp2:wire-2"),
        )

        assertEquals(listOf("m3", "m5"), targets.map { it.messageUuid })
    }

    @Test
    fun `threadMessageFromOutcome maps text images voices and failed placeholders`() {
        val text = threadMessageFromOutcome(
            dto("m1", wire = "fscp2:w1"),
            FscpReceiveUiOutcome.Opened(
                text = "hello",
                senderUserUuid = null,
                senderDeviceUuid = null,
            ),
        )
        assertEquals(ThreadDecryptState.OK, text.decryptState)
        assertEquals("hello", text.text)
        assertEquals(ThreadMessageKind.TEXT, text.kind)

        val encryption = FscpMediaEncryption.AesGcm("key", "nonce")
        val photo = threadMessageFromOutcome(
            dto("m2", wire = "fscp2:w2"),
            FscpReceiveUiOutcome.Opened(
                text = "caption",
                senderUserUuid = null,
                senderDeviceUuid = null,
                images = listOf(
                    FscpPlaintextImage(
                        assetUuid = "asset-1",
                        contentType = "image/jpeg",
                        encryption = encryption,
                    ),
                ),
            ),
        )
        assertEquals(ThreadDecryptState.OK, photo.decryptState)
        assertEquals(ThreadMessageKind.PHOTO, photo.kind)
        assertEquals("asset-1", photo.images.single().assetUuid)
        assertEquals(THREAD_DEFAULT_IMAGE_RATIO, photo.images.single().ratio, 0.0001f)

        val voiceBlock = FscpPlaintextVoice(
            assetUuid = "voice-1",
            contentType = "audio/ogg",
            encryption = encryption,
            durationMs = 4_200L,
            waveform = listOf(0.5f),
        )
        val voice = threadMessageFromOutcome(
            dto("m3", wire = "fscp2:w3"),
            FscpReceiveUiOutcome.Opened(
                text = null,
                senderUserUuid = null,
                senderDeviceUuid = null,
                voices = listOf(voiceBlock),
            ),
        )
        assertEquals(ThreadDecryptState.OK, voice.decryptState)
        assertEquals(ThreadMessageKind.VOICE, voice.kind)
        assertEquals(4_200L, voice.voiceDurationMs)
        assertEquals(voiceBlock, voice.voice)

        val empty = threadMessageFromOutcome(
            dto("m4", wire = "fscp2:w4"),
            FscpReceiveUiOutcome.Opened(
                text = null,
                senderUserUuid = null,
                senderDeviceUuid = null,
            ),
        )
        assertEquals(ThreadDecryptState.FAILED, empty.decryptState)
        assertEquals("", empty.text)

        val failed = threadMessageFromOutcome(
            dto("m5", wire = "fscp2:w5"),
            FscpReceiveUiOutcome.Failed,
        )
        assertEquals(ThreadDecryptState.FAILED, failed.decryptState)
        assertEquals("", failed.text)
    }

    @Test
    fun `thread message merge keeps decrypted rows and local echoes while replacing placeholders`() {
        val decrypted = ThreadMessage(
            id = "m1",
            isFromMe = false,
            text = "hello",
            decryptState = ThreadDecryptState.OK,
        )
        val freshPlaceholder = ThreadFixture.messageFromDto(dto("m1", wire = "fscp2:w1", read = true))
        val local = ThreadMessage(
            id = "local-1",
            isFromMe = true,
            text = "optimistic",
            sendStatus = ThreadSendStatus.SENDING,
        )
        val placeholder2 = ThreadFixture.messageFromDto(dto("m2", wire = "fscp2:w2"))

        val merged = mergeThreadMessages(
            current = listOf(decrypted, local),
            pageMessages = listOf(freshPlaceholder, placeholder2),
        )

        assertEquals(listOf("m1", "m2", "local-1"), merged.map { it.id })
        assertEquals("hello", merged[0].text)
        assertEquals(ThreadDecryptState.OK, merged[0].decryptState)
        assertTrue(merged[0].isRead)
        assertEquals(ThreadSendStatus.SENDING, merged[2].sendStatus)

        val updated = applyThreadMessage(
            merged,
            decrypted.copy(id = "m2", text = "two", decryptState = ThreadDecryptState.OK),
        )
        assertEquals(listOf("m1", "m2", "local-1"), updated.map { it.id })
        assertEquals("two", updated[1].text)
        assertEquals(ThreadDecryptState.OK, updated[1].decryptState)
        assertSame(updated, applyThreadMessage(updated, updated[1].copy()))
        assertSame(merged, applyThreadMessage(merged, decrypted.copy(id = "missing")))
    }

    @Test
    fun `progressive thread decrypt publishes the first message before the second finishes`() =
        runBlocking {
            val page = pageOf(
                dto("m1", wire = "fscp2:wire-1"),
                dto("m2", wire = "fscp2:wire-2"),
            )
            val firstPublished = CompletableDeferred<Unit>()
            val secondGate = CompletableDeferred<Unit>()
            val published = CopyOnWriteArrayList<String>()
            val rows = CopyOnWriteArrayList<ThreadMessage>()
            val started = CopyOnWriteArrayList<String>()
            val decryptedIds = mutableSetOf<String>()
            val decryptedWires = mutableSetOf<String>()
            var idsWhenSecondStarted: Set<String> = emptySet()
            val job = launch {
                decryptThreadPage(
                    page = page,
                    fscpChecking = false,
                    decryptedMessageUuids = decryptedIds,
                    decryptedWires = decryptedWires,
                    receiveWire = { dto ->
                        started += dto.messageUuid
                        if (dto.messageUuid == "m1") {
                            FscpReceiveUiOutcome.Opened(
                                text = "one",
                                senderUserUuid = null,
                                senderDeviceUuid = null,
                            )
                        } else {
                            idsWhenSecondStarted = decryptedIds.toSet()
                            secondGate.await()
                            FscpReceiveUiOutcome.Opened(
                                text = "two",
                                senderUserUuid = null,
                                senderDeviceUuid = null,
                            )
                        }
                    },
                    onMessage = { message ->
                        published += message.id
                        rows += message
                        if (message.id == "m1") firstPublished.complete(Unit)
                    },
                )
            }

            withTimeout(5_000) { firstPublished.await() }
            assertEquals(listOf("m1"), published.toList())
            assertEquals("one", rows.single().text)
            assertFalse(job.isCompleted)

            secondGate.complete(Unit)
            withTimeout(5_000) { job.join() }

            assertEquals(listOf("m1", "m2"), published.toList())
            assertEquals(listOf("m1", "m2"), started.toList())
            assertEquals(listOf("one", "two"), rows.map { it.text })
            assertEquals(setOf("m1"), idsWhenSecondStarted)
            assertEquals(setOf("m1", "m2"), decryptedIds)
            assertEquals(setOf("fscp2:wire-1", "fscp2:wire-2"), decryptedWires)
        }

    @Test
    fun `thread decrypt waits for the settled fscp check and skips already decrypted rows`() =
        runBlocking {
            val page = pageOf(
                dto("m1", wire = "fscp2:wire-1"),
                dto("m2", wire = "fscp2:wire-2"),
            )
            val decryptedIds = mutableSetOf<String>()
            val decryptedWires = mutableSetOf<String>()
            val calls = CopyOnWriteArrayList<String>()
            val messages = CopyOnWriteArrayList<ThreadMessage>()
            val receive: suspend (ThreadMessageDto) -> FscpReceiveUiOutcome = { dto ->
                calls += dto.messageUuid
                FscpReceiveUiOutcome.Opened(
                    text = "text-${dto.messageUuid}",
                    senderUserUuid = null,
                    senderDeviceUuid = null,
                )
            }

            val whileChecking = decryptThreadPage(
                page = page,
                fscpChecking = true,
                decryptedMessageUuids = decryptedIds,
                decryptedWires = decryptedWires,
                receiveWire = receive,
                onMessage = { messages += it },
            )
            assertTrue(whileChecking.isEmpty())
            assertTrue(calls.isEmpty())
            assertTrue(messages.isEmpty())

            val decrypted = decryptThreadPage(
                page = page,
                fscpChecking = false,
                decryptedMessageUuids = decryptedIds,
                decryptedWires = decryptedWires,
                receiveWire = receive,
                onMessage = { messages += it },
            )
            assertEquals(listOf("m1", "m2"), decrypted.map { it.id })
            assertEquals(listOf("m1", "m2"), calls.toList())
            assertEquals(listOf("m1", "m2"), messages.map { it.id })
            assertEquals(
                listOf(ThreadDecryptState.OK, ThreadDecryptState.OK),
                messages.map { it.decryptState },
            )

            val repeat = decryptThreadPage(
                page = page,
                fscpChecking = false,
                decryptedMessageUuids = decryptedIds,
                decryptedWires = decryptedWires,
                receiveWire = receive,
                onMessage = { messages += it },
            )
            assertTrue(repeat.isEmpty())
            assertEquals(listOf("m1", "m2"), calls.toList())
            assertEquals(2, messages.size)
        }

    @Test
    fun `thread fetch publishes cached and fresh pages before fscp and conversations settle`() =
        runBlocking {
            val cached = pageOf(dto("m1", wire = "fscp2:wire-1"))
            val fresh = pageOf(
                dto("m1", wire = "fscp2:wire-1"),
                dto("m2", wire = "fscp2:wire-2"),
            )
            val freshGate = CompletableDeferred<ThreadMessagesPage?>()
            val conversationsGate = CompletableDeferred<MessagesConversationsPage?>()
            val fetchStarted = CompletableDeferred<String?>()
            val pages = CopyOnWriteArrayList<ThreadMessagesPage>()
            val loadings = CopyOnWriteArrayList<Boolean>()
            val errors = CopyOnWriteArrayList<Boolean>()
            val peerUpdates = CopyOnWriteArrayList<ThreadPeer>()
            val peerUpdated = CompletableDeferred<ThreadPeer>()
            val requestedOther = CopyOnWriteArrayList<String?>()
            val childScope = this
            var result: ThreadMessagesPage? = null
            val job = launch {
                result = loadThreadPage(
                    conversationUuid = "conv-1",
                    knownPeer = ThreadPeer(conversationUuid = "conv-1", userUuid = "peer-1"),
                    cachedPage = cached,
                    fetchConversations = { conversationsGate.await() },
                    fetchMessages = { otherUserUuid ->
                        requestedOther += otherUserUuid
                        fetchStarted.complete(otherUserUuid)
                        freshGate.await()
                    },
                    markRead = { false },
                    scope = childScope,
                    onPeer = { peer ->
                        peerUpdates += peer
                        peerUpdated.complete(peer)
                    },
                    onPage = { page -> pages += page },
                    onLoading = { value -> loadings += value },
                    onError = { value -> errors += value },
                    onReadMarked = {},
                )
            }

            assertEquals("peer-1", withTimeout(5_000) { fetchStarted.await() })
            assertEquals(listOf(cached), pages.toList())
            assertEquals(listOf(true, false), loadings.toList())
            assertTrue(errors.none { it })
            assertTrue(peerUpdates.isEmpty())

            freshGate.complete(fresh)
            withTimeout(5_000) { job.join() }
            val expectedMerged = requireNotNull(mergeThreadPages(cached, fresh))
            assertEquals(expectedMerged, result)
            assertEquals(listOf(cached, expectedMerged), pages.toList())
            assertEquals(listOf(true, false), loadings.toList())
            assertEquals(listOf("peer-1"), requestedOther.toList())
            assertTrue(peerUpdates.isEmpty())

            conversationsGate.complete(
                MessagesConversationsPage(
                    items = listOf(
                        MessagesConversation(
                            conversationUuid = "conv-1",
                            otherUserUuid = "peer-1",
                            otherUsername = "peer",
                            otherDisplayName = "Server Peer",
                            otherUserIsOnline = true,
                        ),
                    ),
                    nextCursor = null,
                ),
            )
            val peer = withTimeout(5_000) { peerUpdated.await() }
            assertEquals("peer-1", peer.userUuid)
            assertEquals("Server Peer", peer.displayName)
            assertTrue(peer.isOnline)
            assertEquals(listOf(peer), peerUpdates.toList())
        }

    @Test
    fun `thread fetch allows deep link without peer and keeps cached page on error`() =
        runBlocking {
            val cached = pageOf(dto("m1", wire = "fscp2:wire-1"))
            val cachedPages = CopyOnWriteArrayList<ThreadMessagesPage>()
            val cachedErrors = CopyOnWriteArrayList<Boolean>()
            val cachedLoadings = CopyOnWriteArrayList<Boolean>()
            val requestedWithCache = CopyOnWriteArrayList<String?>()
            val cachedResult = loadThreadPage(
                conversationUuid = "conv-2",
                knownPeer = ThreadPeer(conversationUuid = "conv-2", userUuid = ""),
                cachedPage = cached,
                fetchConversations = { null },
                fetchMessages = { otherUserUuid ->
                    requestedWithCache += otherUserUuid
                    null
                },
                markRead = { false },
                scope = this,
                onPeer = {},
                onPage = { page -> cachedPages += page },
                onLoading = { value -> cachedLoadings += value },
                onError = { value -> cachedErrors += value },
                onReadMarked = {},
            )

            assertEquals(cached, cachedResult)
            assertEquals(listOf(cached), cachedPages.toList())
            assertEquals(1, requestedWithCache.size)
            assertNull(requestedWithCache.single())
            assertEquals(listOf(false), cachedErrors.toList())
            assertEquals(listOf(true, false), cachedLoadings.toList())

            val pages = CopyOnWriteArrayList<ThreadMessagesPage>()
            val errors = CopyOnWriteArrayList<Boolean>()
            val loadings = CopyOnWriteArrayList<Boolean>()
            val requestedWithoutCache = CopyOnWriteArrayList<String?>()
            val failed = loadThreadPage(
                conversationUuid = "conv-3",
                knownPeer = ThreadPeer(conversationUuid = "conv-3", userUuid = ""),
                cachedPage = null,
                fetchConversations = { null },
                fetchMessages = { otherUserUuid ->
                    requestedWithoutCache += otherUserUuid
                    null
                },
                markRead = { false },
                scope = this,
                onPeer = {},
                onPage = { page -> pages += page },
                onLoading = { value -> loadings += value },
                onError = { value -> errors += value },
                onReadMarked = {},
            )

            assertNull(failed)
            assertTrue(pages.isEmpty())
            assertEquals(1, requestedWithoutCache.size)
            assertNull(requestedWithoutCache.single())
            assertEquals(listOf(false, true), errors.toList())
            assertEquals(listOf(true, false), loadings.toList())
        }

    @Test
    fun `markConversationRead starts after page publication and never holds loading false`() =
        runBlocking {
            val page = pageOf(dto("m1", wire = "fscp2:wire-1"))
            val events = CopyOnWriteArrayList<String>()
            val markStarted = CompletableDeferred<Unit>()
            val markGate = CompletableDeferred<Boolean>()
            val invalidated = CompletableDeferred<Unit>()
            val result = loadThreadPage(
                conversationUuid = "conv-4",
                knownPeer = ThreadPeer(conversationUuid = "conv-4", userUuid = "peer-4"),
                cachedPage = page,
                fetchConversations = { null },
                fetchMessages = { page },
                markRead = {
                    events += "markRead"
                    markStarted.complete(Unit)
                    markGate.await()
                },
                scope = this,
                onPeer = {},
                onPage = { published -> events += "page:${published.items.size}" },
                onLoading = { value -> events += "loading:$value" },
                onError = { value -> events += "error:$value" },
                onReadMarked = {
                    events += "invalidate"
                    invalidated.complete(Unit)
                },
            )
            events += "loaded"

            assertEquals(page, result)
            assertTrue("loading:false" in events)
            assertFalse("invalidate" in events)
            assertTrue(events.indexOf("page:1") in 0 until events.indexOf("loaded"))

            withTimeout(5_000) { markStarted.await() }
            assertTrue(events.indexOf("page:1") < events.indexOf("markRead"))
            assertTrue(events.indexOf("loading:false") in 0 until events.indexOf("markRead"))
            assertFalse("invalidate" in events)

            markGate.complete(true)
            withTimeout(5_000) { invalidated.await() }
            assertEquals("invalidate", events.last())
        }

    @Test
    fun `thread decrypt failure keeps placeholder and continues to next message`() = runBlocking {
        val page = pageOf(
            dto("m1", wire = "fscp2:wire-1"),
            dto("m2", wire = "fscp2:wire-2"),
        )
        val decryptedIds = mutableSetOf<String>()
        val decryptedWires = mutableSetOf<String>()
        val calls = CopyOnWriteArrayList<String>()
        val messages = CopyOnWriteArrayList<ThreadMessage>()
        val result = decryptThreadPage(
            page = page,
            fscpChecking = false,
            decryptedMessageUuids = decryptedIds,
            decryptedWires = decryptedWires,
            receiveWire = { dto ->
                calls += dto.messageUuid
                if (dto.messageUuid == "m1") {
                    FscpReceiveUiOutcome.Failed
                } else {
                    FscpReceiveUiOutcome.Opened(
                        text = "ok",
                        senderUserUuid = null,
                        senderDeviceUuid = null,
                    )
                }
            },
            onMessage = { messages += it },
        )

        assertEquals(listOf("m1", "m2"), calls.toList())
        assertEquals(listOf("m1", "m2"), result.map { it.id })
        assertEquals(ThreadDecryptState.FAILED, result[0].decryptState)
        assertEquals(ThreadDecryptState.OK, result[1].decryptState)
        assertEquals("ok", result[1].text)
        assertEquals(listOf("m1", "m2"), messages.map { it.id })
        assertEquals(setOf("m2"), decryptedIds)
        assertEquals(setOf("fscp2:wire-2"), decryptedWires)

        val retry = decryptThreadPage(
            page = page,
            fscpChecking = false,
            decryptedMessageUuids = decryptedIds,
            decryptedWires = decryptedWires,
            receiveWire = { dto ->
                calls += dto.messageUuid
                FscpReceiveUiOutcome.Opened(
                    text = "retry",
                    senderUserUuid = null,
                    senderDeviceUuid = null,
                )
            },
            onMessage = { messages += it },
        )
        assertEquals(listOf("m1", "m2", "m1"), calls.toList())
        assertEquals(listOf("m1"), retry.map { it.id })
        assertEquals("retry", retry.single().text)
    }

    @Test
    fun `unreadable legacy outcome stays terminal and renders the neutral placeholder`() = runBlocking {
        val page = pageOf(
            dto("m1", wire = "fscp1:legacy-wire-1"),
            dto("m2", wire = "fscp2:wire-2"),
        )
        val decryptedIds = mutableSetOf<String>()
        val decryptedWires = mutableSetOf<String>()
        val calls = CopyOnWriteArrayList<String>()
        val messages = CopyOnWriteArrayList<ThreadMessage>()
        val receive: suspend (ThreadMessageDto) -> FscpReceiveUiOutcome = { item ->
            calls += item.messageUuid
            if (item.messageUuid == "m1") {
                FscpReceiveUiOutcome.Unreadable
            } else {
                FscpReceiveUiOutcome.Opened(
                    text = "ok",
                    senderUserUuid = null,
                    senderDeviceUuid = null,
                )
            }
        }
        val result = decryptThreadPage(
            page = page,
            fscpChecking = false,
            decryptedMessageUuids = decryptedIds,
            decryptedWires = decryptedWires,
            receiveWire = receive,
            onMessage = { messages += it },
        )

        assertEquals(listOf("m1", "m2"), calls.toList())
        assertEquals(
            listOf(ThreadDecryptState.UNAVAILABLE, ThreadDecryptState.OK),
            result.map { it.decryptState },
        )
        val legacy = result[0]
        assertEquals("Расшифровка недоступна", threadBubbleBody(legacy, copy))
        assertTrue(threadMessageVisible(legacy))
        assertFalse(threadCanReply(legacy, copy))
        assertFalse(threadCanCopy(legacy, copy))
        assertFalse(threadCanReport(legacy))
        assertEquals(setOf("m1", "m2"), decryptedIds)
        assertEquals(setOf("fscp1:legacy-wire-1", "fscp2:wire-2"), decryptedWires)

        val repeated = decryptThreadPage(
            page = page,
            fscpChecking = false,
            decryptedMessageUuids = decryptedIds,
            decryptedWires = decryptedWires,
            receiveWire = receive,
            onMessage = { messages += it },
        )
        assertTrue(repeated.isEmpty())
        assertEquals(listOf("m1", "m2"), calls.toList())

        val merged = mergeThreadMessages(
            current = listOf(message("m1", false, decrypt = ThreadDecryptState.UNAVAILABLE)),
            pageMessages = listOf(ThreadFixture.messageFromDto(page.items[0])),
        )
        assertEquals(ThreadDecryptState.UNAVAILABLE, merged.single().decryptState)
    }
}
