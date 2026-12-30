package social.flora.mobile.feature.messages

import social.flora.mobile.shell.FloraShellFixture

/**
 * Deterministic preview data for the `messages_thread` surface (chat with
 * Константин) and a helper used by the `messages` list fixtures to open a
 * thread without touching the network.
 *
 * Baseline `messages_thread/default/dark/ru/100` reproduces the RN capture:
 * a photo message with caption (D7 placeholder for the photo), «Установил
 * обновление через приложение» (wrapped at the bubble inner width),
 * «хорошо», «Как дела? 👋» и «😢» with the relative header status «3 недели
 * назад». `messages_thread_keyboard` renders the same thread with the
 * composer focused and a fixed IME inset.
 *
 * Overlay/state fixtures: `messages_thread_more_menu`,
 * `messages_thread_bubble_menu`, `messages_thread_report`,
 * `messages_thread_members`, `messages_thread_safety`,
 * `messages_thread_safety_verified`, `messages_thread_identity_warning`,
 * `messages_thread_unlock`, `messages_thread_voice`, `messages_thread_emoji`,
 * `messages_thread_reply`, `messages_thread_photo`, `messages_thread_states`.
 */
object ThreadFixture {
    const val KonstantinConversationUuid: String = MessagesFixture.KonstantinConversationUuid
    const val KonstantinUserUuid: String = MessagesFixture.KonstantinUserUuid
    const val KonstantinUsername: String = "konstantin"
    const val KonstantinDisplayName: String = "Константин"

    const val BubbleMenuTargetId: String = "fixture-cry"
    const val ReplyTargetId: String = "fixture-how"
    const val EditingMessageId: String = "fixture-fine"
    const val VoiceFixtureElapsedMs: Long = 7_000L

    private val THREAD_FIXTURES: Set<FloraShellFixture> = setOf(
        FloraShellFixture.MessagesThread,
        FloraShellFixture.MessagesThreadKeyboard,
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

    fun isThreadFixture(fixture: FloraShellFixture): Boolean =
        fixture in THREAD_FIXTURES || MessagesFixture.isFixtureMode(fixture)

    fun isKeyboardFixture(fixture: FloraShellFixture): Boolean =
        fixture == FloraShellFixture.MessagesThreadKeyboard

    /** Fixture with the focused composer + fixed IME inset (`messages_thread_keyboard`). */
    fun keyboard(fixture: FloraShellFixture): Boolean = isKeyboardFixture(fixture)

    // --- Overlay / state fixture entry points ---------------------------------

    fun initialMoreMenuOpen(fixture: FloraShellFixture): Boolean =
        fixture == FloraShellFixture.MessagesThreadMoreMenu

    fun initialBubbleMenuTarget(fixture: FloraShellFixture): String? =
        if (fixture == FloraShellFixture.MessagesThreadBubbleMenu) BubbleMenuTargetId else null

    fun initialReportOpen(fixture: FloraShellFixture): Boolean =
        fixture == FloraShellFixture.MessagesThreadReport

    fun initialMembersOpen(fixture: FloraShellFixture): Boolean =
        fixture == FloraShellFixture.MessagesThreadMembers

    fun initialSafetyOpen(fixture: FloraShellFixture): Boolean =
        fixture == FloraShellFixture.MessagesThreadSafety ||
            fixture == FloraShellFixture.MessagesThreadSafetyVerified

    fun initialUnlockOpen(fixture: FloraShellFixture): Boolean =
        fixture == FloraShellFixture.MessagesThreadUnlock

    fun initialEmojiOpen(fixture: FloraShellFixture): Boolean =
        fixture == FloraShellFixture.MessagesThreadEmoji

    fun initialReplyTargetId(fixture: FloraShellFixture): String? =
        if (fixture == FloraShellFixture.MessagesThreadReply) ReplyTargetId else null

    fun initialVoiceState(fixture: FloraShellFixture): ThreadVoiceState =
        if (fixture == FloraShellFixture.MessagesThreadVoice) {
            ThreadVoiceState(
                active = true,
                recording = true,
                elapsedMs = VoiceFixtureElapsedMs,
                canSend = false,
                waveform = threadFixtureVoiceWaveform(seed = 11),
            )
        } else {
            ThreadVoiceState()
        }

    fun initialDraftImages(fixture: FloraShellFixture): List<ThreadDraftImage> =
        if (fixture == FloraShellFixture.MessagesThreadPhoto) {
            listOf(
                ThreadDraftImage(id = "draft-photo-1"),
                ThreadDraftImage(id = "draft-photo-2"),
                ThreadDraftImage(id = "draft-photo-3", preparing = true),
            )
        } else {
            emptyList()
        }

    fun initialSafetyState(fixture: FloraShellFixture): ThreadSafetyViewState = when (fixture) {
        FloraShellFixture.MessagesThreadSafety -> {
            val groups = formatThreadSafetyNumber(threadFixtureSafetyHex())
                ?: threadFixtureSafetyHex()
            ThreadSafetyViewState.Ready(
                groups = groups,
                status = ThreadSafetyStatus.NEW,
                verified = false,
            )
        }
        FloraShellFixture.MessagesThreadSafetyVerified -> {
            val groups = formatThreadSafetyNumber(threadFixtureSafetyHex())
                ?: threadFixtureSafetyHex()
            ThreadSafetyViewState.Ready(
                groups = groups,
                status = ThreadSafetyStatus.UNCHANGED,
                verified = true,
            )
        }
        else -> ThreadSafetyViewState.Idle
    }

    fun initialReportCategory(fixture: FloraShellFixture): ThreadReportCategory =
        threadReportCategoryDefault()

    fun groupInfo(fixture: FloraShellFixture): ThreadGroupInfo = ThreadGroupFixture.info()

    fun membersDraftTitle(fixture: FloraShellFixture): String =
        if (fixture == FloraShellFixture.MessagesThreadMembers) {
            ThreadGroupFixture.DraftTitle
        } else {
            ThreadGroupFixture.Title
        }

    /** Peer of the thread; missing fixture conversations fall back to Константин. */
    fun peer(
        fixture: FloraShellFixture,
        conversationUuid: String = KonstantinConversationUuid,
        nowMillis: Long = System.currentTimeMillis(),
    ): ThreadPeer {
        val conversation = MessagesFixture.conversations(fixture)
            .firstOrNull { it.conversationUuid == conversationUuid }
        if (conversation != null && conversation.conversationUuid != KonstantinConversationUuid) {
            return ThreadPeer(
                conversationUuid = conversation.conversationUuid,
                userUuid = conversation.otherUserUuid,
                username = conversation.otherUsername,
                displayName = conversation.otherDisplayName,
                avatarUuid = conversation.otherAvatarUuid,
                isOnline = conversation.otherUserIsOnline,
                lastSeenAt = conversation.otherUserLastSeenAt,
                accountBlocked = conversation.otherAccountBlocked,
            )
        }
        return ThreadPeer(
            conversationUuid = KonstantinConversationUuid,
            userUuid = KonstantinUserUuid,
            username = KonstantinUsername,
            displayName = KonstantinDisplayName,
            avatarUuid = null,
            isOnline = false,
            lastSeenAt = formatThreadIsoUtc(nowMillis - THREAD_LAST_SEEN_DAYS * 86_400_000L),
            accountBlocked = false,
        )
    }

    /** Oldest-first thread messages for the fixture conversation. */
    fun messages(
        fixture: FloraShellFixture,
        conversationUuid: String = KonstantinConversationUuid,
        nowMillis: Long = System.currentTimeMillis(),
    ): List<ThreadMessage> {
        if (conversationUuid != KonstantinConversationUuid) {
            val known = MessagesFixture.conversations(fixture).any {
                it.conversationUuid == conversationUuid
            }
            if (known) return emptyList()
        }
        return when (fixture) {
            FloraShellFixture.MessagesThreadReply -> baselineMessages().map { message ->
                if (message.id == EditingMessageId) {
                    message.copy(
                        replyTo = ThreadReplyRef(
                            messageUuid = "fixture-update",
                            authorName = KonstantinDisplayName,
                            text = "Установил обновление через приложение",
                            isFromMe = false,
                        ),
                    )
                } else {
                    message
                }
            }

            FloraShellFixture.MessagesThreadPhoto ->
                baselineMessages() + collageMessage()

            FloraShellFixture.MessagesThreadVoice ->
                baselineMessages() + voiceMessages()

            FloraShellFixture.MessagesThreadStates ->
                baselineMessages().map { message ->
                    if (message.id == EditingMessageId) {
                        message.copy(text = "хорошо!", edited = true)
                    } else {
                        message
                    }
                } + stateMessages()

            else -> baselineMessages()
        }
    }

    /** Five visible messages of the RN baseline, oldest-first. */
    fun baselineMessages(): List<ThreadMessage> = listOf(
        ThreadMessage(
            id = "fixture-photo",
            isFromMe = false,
            text = "Первый атомный ледокол. Стоит в порту Мурманска.",
            createdAt = "2026-08-10T12:00:00Z",
            senderUserUuid = KonstantinUserUuid,
            kind = ThreadMessageKind.PHOTO,
            images = listOf(ThreadImageBlock(ratio = 0.75f)),
        ),
        ThreadMessage(
            id = "fixture-update",
            isFromMe = false,
            text = "Установил обновление через приложение",
            createdAt = "2026-08-16T12:00:00Z",
            senderUserUuid = KonstantinUserUuid,
            kind = ThreadMessageKind.TEXT,
        ),
        ThreadMessage(
            id = "fixture-fine",
            isFromMe = true,
            text = "хорошо",
            createdAt = "2026-08-17T12:00:00Z",
            isRead = true,
        ),
        ThreadMessage(
            id = "fixture-how",
            isFromMe = false,
            text = "Как дела? 👋",
            createdAt = "2026-11-09T12:00:00Z",
            senderUserUuid = KonstantinUserUuid,
            kind = ThreadMessageKind.TEXT,
        ),
        ThreadMessage(
            id = "fixture-cry",
            isFromMe = true,
            text = "😢",
            createdAt = "2026-11-09T13:00:00Z",
            isRead = true,
        ),
    )

    private fun collageMessage(): ThreadMessage = ThreadMessage(
        id = "fixture-collage",
        isFromMe = false,
        text = "Смотри, какие виды",
        createdAt = "2026-11-09T14:10:00Z",
        senderUserUuid = KonstantinUserUuid,
        kind = ThreadMessageKind.PHOTO,
        images = listOf(
            ThreadImageBlock(ratio = 0.75f),
            ThreadImageBlock(ratio = 1f),
            ThreadImageBlock(ratio = 1.5f),
        ),
    )

    private fun voiceMessages(): List<ThreadMessage> = listOf(
        ThreadMessage(
            id = "fixture-voice-peer",
            isFromMe = false,
            createdAt = "2026-11-09T14:00:00Z",
            senderUserUuid = KonstantinUserUuid,
            kind = ThreadMessageKind.VOICE,
            voiceDurationMs = 12_000L,
            voiceWaveform = threadFixtureVoiceWaveform(seed = 5),
        ),
        ThreadMessage(
            id = "fixture-voice-me",
            isFromMe = true,
            createdAt = "2026-11-09T14:05:00Z",
            kind = ThreadMessageKind.VOICE,
            voiceDurationMs = 7_000L,
            voiceWaveform = threadFixtureVoiceWaveform(seed = 9),
            isRead = true,
        ),
    )

    private fun stateMessages(): List<ThreadMessage> = listOf(
        ThreadMessage(
            id = "fixture-failed",
            isFromMe = true,
            text = "Не отправилось",
            createdAt = "2026-11-09T14:20:00Z",
            sendStatus = ThreadSendStatus.FAILED,
        ),
        ThreadMessage(
            id = "fixture-sending",
            isFromMe = true,
            text = "Отправляется…",
            createdAt = "2026-11-09T14:21:00Z",
            sendStatus = ThreadSendStatus.SENDING,
        ),
    )

    /** Mapping of a real API DTO to a thread message placeholder until FSCP decrypt lands. */
    fun messageFromDto(dto: ThreadMessageDto): ThreadMessage = ThreadMessage(
        id = dto.messageUuid,
        isFromMe = dto.isFromMe,
        text = "",
        createdAt = dto.createdAt,
        senderUserUuid = dto.senderUserUuid.takeIf { it.isNotBlank() },
        kind = ThreadMessageKind.TEXT,
        isRead = dto.isRead,
        decryptState = ThreadDecryptState.FAILED,
    )
}
