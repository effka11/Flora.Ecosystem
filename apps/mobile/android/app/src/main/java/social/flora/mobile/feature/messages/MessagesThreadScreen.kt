package social.flora.mobile.feature.messages

import android.content.ContentResolver
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.ffi.FloraSessionState
import social.flora.i18n.FloraStrings
import social.flora.i18n.LocalFloraStrings
import social.flora.i18n.format
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.feature.feed.ComposeEmojiPanel
import social.flora.mobile.feature.profile.ProfileApi
import social.flora.mobile.media.FSCP_MEDIA_IMAGE_CONTENT_TYPE
import social.flora.mobile.media.FSCP_MEDIA_IMAGE_STREAM_CAP
import social.flora.mobile.media.fscpMediaFitsStreamCapV2
import social.flora.mobile.preload.FloraPreloadKeys
import social.flora.mobile.preload.FloraPreloadTtl
import social.flora.mobile.preload.LocalFloraDataCache
import social.flora.mobile.preload.LocalFloraPreloadController
import social.flora.mobile.preload.loadFloraViewerUuid
import social.flora.mobile.push.FloraPushRuntime
import social.flora.mobile.shell.FloraShellFixture
import social.flora.mobile.shell.LocalFloraShellFixture
import social.flora.platform.audio.AudioLogic
import social.flora.platform.audio.AudioPlayer
import social.flora.platform.audio.AudioRecorder
import social.flora.platform.audio.RecordedAudio
import social.flora.platform.media.FrcI
import social.flora.platform.media.FrcIOutcome
import social.flora.platform.media.MediaLogic
import social.flora.platform.media.TranscodedVoice
import social.flora.platform.media.VoiceTranscodeOutcome
import social.flora.platform.media.VoiceTranscoder
import social.flora.platform.permissions.PlatformPermission
import social.flora.platform.permissions.PlatformPermissions
import social.flora.platform.system.clipboard.ClipboardKind
import social.flora.platform.system.clipboard.SystemClipboard
import social.flora.navigation.FloraDeepLinks
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraConfirmDialog
import social.flora.ui.FloraListScrollActivity
import social.flora.ui.FloraSurfaceScaffold
import social.flora.ui.floraClickable
import social.flora.ui.rnTextStyle

/**
 * RN `(tabs)/messages/[conversationUuid].tsx` replica: thread header, inverted
 * bubble list (peer runs/avatar, text/photo+collage/voice/emoji bubbles, inline
 * or below time with receipts, reply quotes), empty/loading/error placeholders
 * and the compose shell (reply/edit bar, photo strip, voice bar, emoji dock).
 *
 * Fixture mode renders deterministic local data without touching the network
 * and keeps every overlay interaction (chat menu, bubble menu, report, group
 * members, safety number, FSCP unlock, voice, emoji, reply, photo drafts,
 * delete/edit) local. The real path reads `/messages`, marks the conversation
 * read and deletes messages via [MessagesApi]; FSCP v2 encryption/decryption
 * and sending stay with P4-3 (bubbles show decrypt failure placeholders and
 * the composer stays disabled until encryption lands).
 */
@Composable
fun MessagesThreadScreen(runtime: FloraRuntime, route: FloraRoute) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val fixture = LocalFloraShellFixture.current
    val fixtureMode = ThreadFixture.isThreadFixture(fixture)
    val keyboardFixture = ThreadFixture.keyboard(fixture)
    val locale by runtime.locale.collectAsStateWithLifecycle()
    val sessionState by runtime.sessionStore.state.collectAsStateWithLifecycle()
    val sessionAuthenticated = sessionState is FloraSessionState.Authenticated
    val language = locale.lang
    val density = LocalDensity.current.density
    val measurer = rememberThreadTextMeasurer()
    val conversationUuid = route.param(FloraDeepLinks.PARAM_CONVERSATION_UUID)
        ?.takeIf { it.isNotBlank() }
        ?: if (fixtureMode) MessagesFixture.KonstantinConversationUuid else ""
    val nowMillis = remember(fixture, conversationUuid) { System.currentTimeMillis() }
    val api = remember(runtime) { MessagesApi(runtime.apiClient) }
    val profileApi = remember(runtime) { ProfileApi(runtime.apiClient) }
    val imageStore = if (fixtureMode) null else runtime.imageStore
    val dataCache = if (fixture == FloraShellFixture.None) LocalFloraDataCache.current else null
    val preloadController = LocalFloraPreloadController.current
    val copy = rememberThreadCopy(strings)
    val scope = rememberCoroutineScope()
    val controller = rememberFscpController(runtime, fixture, fixtureMode, scope)
    val fscpState by controller.state.collectAsStateWithLifecycle()
    val fscpReadiness = fscpReadinessKey(fscpState)
    val fscpChecking = fscpState.initialCheck == FscpInitialCheck.CHECKING
    DisposableEffect(conversationUuid) {
        FloraPushRuntime.setActiveConversation(conversationUuid)
        onDispose { FloraPushRuntime.clearActiveConversation(conversationUuid) }
    }
    DisposableEffect(conversationUuid, fixtureMode, preloadController) {
        val marked = !fixtureMode && conversationUuid.isNotEmpty()
        if (marked) preloadController?.setActiveThread(conversationUuid)
        onDispose {
            if (marked && preloadController?.activeThreadUuid() == conversationUuid) {
                preloadController?.setActiveThread(null)
            }
        }
    }
    val listState = rememberLazyListState()
    FloraListScrollActivity(listState, listState)
    val clipboard = LocalClipboardManager.current

    val fixturePeer = remember(fixture, conversationUuid, nowMillis) {
        if (fixtureMode) {
            ThreadFixture.peer(fixture, conversationUuid, nowMillis)
        } else {
            null
        }
    }
    // Internal route params of a profile-opened DM seed the peer, so the very first
    // `/messages` fetch and the first send already carry `otherUserUuid` even when the
    // inbox has no row for this conversation yet. Deep links carry no peer (null seed).
    val seededPeer = remember(route) { threadPeerFromRoute(route) }
    var loadedPeer by remember(route, conversationUuid) {
        mutableStateOf(
            seededPeer ?: ThreadPeer(conversationUuid = conversationUuid, userUuid = ""),
        )
    }
    val peer = fixturePeer ?: loadedPeer
    val peerDisplayName = threadPeerDisplayName(peer, copy.peerFallback)
    val selfName = strings.get("mobile.common.you")

    var messages by remember(fixture, conversationUuid) {
        mutableStateOf(
            if (fixtureMode) {
                ThreadFixture.messages(fixture, conversationUuid, nowMillis)
            } else {
                emptyList()
            },
        )
    }
    var loading by remember(fixture, conversationUuid) { mutableStateOf(!fixtureMode) }
    var loadError by remember(fixture, conversationUuid) { mutableStateOf(false) }
    var hadRawMessages by remember(fixture, conversationUuid) { mutableStateOf(false) }
    var latestPeerWire by remember(conversationUuid) { mutableStateOf<String?>(null) }
    var draft by remember(conversationUuid) { mutableStateOf("") }
    var draftImages by remember(fixture, conversationUuid) {
        mutableStateOf(ThreadFixture.initialDraftImages(fixture))
    }
    var editingMessageId by remember(fixture, conversationUuid) { mutableStateOf<String?>(null) }
    val initialReplyDraft = remember(fixture, conversationUuid, copy, peerDisplayName, selfName) {
        if (fixtureMode) {
            val targetId = ThreadFixture.initialReplyTargetId(fixture)
            val target = ThreadFixture.messages(fixture, conversationUuid, nowMillis)
                .firstOrNull { it.id == targetId }
            target?.let {
                threadReplyDraftFromMessage(it, peerDisplayName, selfName, copy)
            }
        } else {
            null
        }
    }
    var replyDraft by remember(fixture, conversationUuid) { mutableStateOf(initialReplyDraft) }

    var moreMenuOpen by remember(fixture) { mutableStateOf(ThreadFixture.initialMoreMenuOpen(fixture)) }
    var muted by remember(fixture) { mutableStateOf(false) }
    var bubbleTargetId by remember(fixture) {
        mutableStateOf(ThreadFixture.initialBubbleMenuTarget(fixture))
    }
    val bubbleRects = remember { mutableStateMapOf<String, Rect>() }
    var feedTopPx by remember { mutableFloatStateOf(0f) }
    var feedBottomPx by remember { mutableFloatStateOf(0f) }

    var reportOpen by remember(fixture) { mutableStateOf(ThreadFixture.initialReportOpen(fixture)) }
    var reportCategory by remember(fixture) {
        mutableStateOf(ThreadFixture.initialReportCategory(fixture))
    }
    var reportBusy by remember { mutableStateOf(false) }
    var reportError by remember { mutableStateOf<String?>(null) }

    var membersOpen by remember(fixture) { mutableStateOf(ThreadFixture.initialMembersOpen(fixture)) }
    val groupInfo = remember(fixture) { ThreadFixture.groupInfo(fixture) }
    var safetyOpen by remember(fixture) { mutableStateOf(ThreadFixture.initialSafetyOpen(fixture)) }
    var safetyState by remember(fixture) {
        mutableStateOf(ThreadFixture.initialSafetyState(fixture))
    }
    var unlockOpen by remember(fixture) { mutableStateOf(ThreadFixture.initialUnlockOpen(fixture)) }
    var emojiOpen by remember(fixture) { mutableStateOf(ThreadFixture.initialEmojiOpen(fixture)) }
    var voiceState by remember(fixture) { mutableStateOf(ThreadFixture.initialVoiceState(fixture)) }
    val hostContext = LocalContext.current
    val appContext = hostContext.applicationContext ?: hostContext
    val systemClipboard = remember(appContext) { SystemClipboard(appContext) }
    val audioPlayer = remember(fixtureMode, appContext) {
        if (fixtureMode) null else AudioPlayer(appContext)
    }
    val audioRecorder = remember(fixtureMode) {
        if (fixtureMode) null else AudioRecorder(appContext)
    }
    val voiceTranscoder = remember(fixtureMode, appContext) {
        if (fixtureMode) null else VoiceTranscoder(appContext.cacheDir)
    }
    var recordedVoice by remember { mutableStateOf<RecordedAudio?>(null) }
    var preparedVoice by remember { mutableStateOf<TranscodedVoice?>(null) }
    var voiceTranscodeJob by remember { mutableStateOf<Job?>(null) }
    var voicePollJob by remember { mutableStateOf<Job?>(null) }
    var voiceSending by remember { mutableStateOf(false) }
    var playingVoiceId by remember { mutableStateOf<String?>(null) }
    var voicePlayerId by remember { mutableStateOf<String?>(null) }
    var voicePlayerMessageId by remember { mutableStateOf<String?>(null) }
    var voicePlayPollJob by remember { mutableStateOf<Job?>(null) }
    var voicePlayRequest by remember { mutableIntStateOf(0) }
    var mediaNotice by remember { mutableStateOf<String?>(null) }
    var pendingDeleteMessageId by remember { mutableStateOf<String?>(null) }
    var pendingDeleteChat by remember { mutableStateOf(false) }

    fun deleteVoiceFile(voice: TranscodedVoice?) {
        val path = voice?.uri?.let { it.toUri().path } ?: return
        runCatching { File(path).delete() }
    }

    DisposableEffect(audioPlayer) {
        onDispose {
            voicePlayPollJob?.cancel()
            voicePlayPollJob = null
            audioPlayer?.releaseAll()
        }
    }

    val draftImagesForCleanup by rememberUpdatedState(draftImages)
    DisposableEffect(Unit) {
        onDispose {
            for (image in draftImagesForCleanup) {
                runCatching { image.previewPath?.let { File(it).delete() } }
                runCatching { image.preparedPath?.let { File(it).delete() } }
            }
        }
    }

    DisposableEffect(audioRecorder) {
        audioRecorder?.onBackgroundCancel = {
            voicePollJob?.cancel()
            voicePollJob = null
            voiceTranscodeJob?.cancel()
            voiceTranscodeJob = null
            recordedVoice = null
            preparedVoice?.let { deleteVoiceFile(it) }
            preparedVoice = null
            voiceState = ThreadVoiceState()
        }
        onDispose {
            audioRecorder?.onBackgroundCancel = null
            voicePollJob?.cancel()
            voicePollJob = null
            voiceTranscodeJob?.cancel()
            voiceTranscodeJob = null
            preparedVoice?.let { deleteVoiceFile(it) }
            preparedVoice = null
            recordedVoice?.let { audioRecorder?.deleteRecorded(it) }
            recordedVoice = null
            audioRecorder?.release()
        }
    }

    suspend fun applyThreadPage(page: ThreadMessagesPage, resolvedPeer: ThreadPeer) {
        hadRawMessages = page.items.isNotEmpty()
        val owner = loadFloraViewerUuid(dataCache, profileApi) { api.viewerUserUuid() }
        val pagePeerUuid = page.items.firstOrNull { !it.isFromMe && it.senderUserUuid.isNotBlank() }
            ?.senderUserUuid
            .orEmpty()
        val peerUuid = resolvedPeer.userUuid.ifBlank { pagePeerUuid }
        if (resolvedPeer.userUuid.isBlank() && pagePeerUuid.isNotBlank()) {
            loadedPeer = resolvedPeer.copy(userUuid = pagePeerUuid)
        }
        val mapped = ArrayList<ThreadMessage>(page.items.size)
        val wireRows = ArrayList<Pair<Boolean, String?>>(page.items.size)
        for (dto in page.items) {
            val base = ThreadFixture.messageFromDto(dto)
            val wire = dto.encryptedPayload.trim()
            wireRows += dto.isFromMe to wire
            if (fscpIsV2Wire(wire)) {
                val outcome = controller.receiveWire(
                    ownerUserUuid = owner,
                    wire = wire,
                    peerUserUuid = peerUuid.ifEmpty { null },
                    peerDisplayName = "",
                    messageUuid = dto.messageUuid,
                )
                mapped += when (outcome) {
                    is FscpReceiveUiOutcome.Opened -> {
                        val images = outcome.images.map { image ->
                            ThreadImageBlock(
                                ratio = THREAD_DEFAULT_IMAGE_RATIO,
                                assetUuid = image.assetUuid,
                                contentType = image.contentType,
                                encryption = image.encryption,
                            )
                        }
                        val voice = outcome.voices.firstOrNull()
                        if (outcome.text != null || images.isNotEmpty() || voice != null) {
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
                    else -> base.copy(decryptState = ThreadDecryptState.FAILED)
                }
            } else {
                mapped += base
            }
        }
        messages = mapped
        latestPeerWire = fscpSelectPeerWireOldestFirst(wireRows)
        if (owner != null && peerUuid.isNotEmpty()) {
            controller.refreshIdentityWarnings(owner, peerUuid)
        }
    }

    LaunchedEffect(fixtureMode, controller, sessionAuthenticated) {
        // The shell session gate already waits for authentication; skipping the check before an
        // authenticated session keeps a cold-start race from settling on a false "no user".
        if (!fixtureMode && sessionAuthenticated) controller.refreshBootstrapState()
    }

    LaunchedEffect(conversationUuid, fixtureMode, fscpReadiness, fscpChecking) {
        if (!fixtureMode) {
            // Hold the fetch and receive until the initial check lands; `fscpChecking` is a key so
            // a locked verdict (readiness stays locked) still loads once the check stops polling.
            if (fscpChecking) return@LaunchedEffect
            loading = true
            loadError = false
            if (conversationUuid.isEmpty()) {
                // Real traffic without a conversation id: no request, no preview fallback.
                loading = false
                loadError = true
                hadRawMessages = false
                messages = emptyList()
                return@LaunchedEffect
            }
            val threadKey = FloraPreloadKeys.threadFirst(conversationUuid)
            val cachedPage = dataCache?.peek<ThreadMessagesPage>(threadKey)
            val conversationsPage = if (dataCache == null) {
                api.loadConversations()
            } else {
                val loaded = dataCache.fetch(
                    FloraPreloadKeys.MESSAGES_CONVERSATIONS,
                    FloraPreloadTtl.DEFAULT_MS,
                ) { api.loadConversations() }
                if (loaded == null || loaded.items.any { it.conversationUuid == conversationUuid }) {
                    loaded
                } else {
                    dataCache.fetch(
                        FloraPreloadKeys.MESSAGES_CONVERSATIONS,
                        FloraPreloadTtl.DEFAULT_MS,
                        force = true,
                    ) { api.loadConversations() }
                }
            }
            val conversation = conversationsPage
                ?.items
                ?.firstOrNull { it.conversationUuid == conversationUuid }
            var resolvedPeer = threadPeerMergeSeeded(
                loadedPeer,
                conversation?.let(::threadPeerFromConversation),
            )
            if (resolvedPeer != loadedPeer) loadedPeer = resolvedPeer
            if (cachedPage != null) {
                applyThreadPage(cachedPage, resolvedPeer)
                resolvedPeer = threadPeerMergeSeeded(
                    loadedPeer,
                    conversation?.let(::threadPeerFromConversation),
                )
                if (resolvedPeer != loadedPeer) loadedPeer = resolvedPeer
            }
            val page = if (dataCache == null) {
                api.loadMessages(
                    conversationUuid,
                    otherUserUuid = resolvedPeer.userUuid.takeIf { it.isNotBlank() },
                )
            } else {
                dataCache.fetch(
                    threadKey,
                    FloraPreloadTtl.THREAD_SCREEN_MS,
                ) {
                    api.loadMessages(
                        conversationUuid,
                        otherUserUuid = resolvedPeer.userUuid.takeIf { it.isNotBlank() },
                    )
                }
            }
            if (page == null) {
                if (cachedPage == null) {
                    loadError = true
                    hadRawMessages = false
                    messages = emptyList()
                }
            } else if (page != cachedPage) {
                applyThreadPage(page, resolvedPeer)
            }
            val loadedPage = page ?: cachedPage
            if (loadedPage != null && loadedPage.items.isNotEmpty() &&
                api.markConversationRead(conversationUuid)
            ) {
                dataCache?.invalidate(FloraPreloadKeys.MESSAGES_CONVERSATIONS)
            }
            loading = false
        }
    }

    val rows = remember(messages) { buildThreadRowsNewestFirst(messages) }
    val presence = remember(peer.isOnline, peer.lastSeenAt, nowMillis) {
        threadPresence(
            isOnline = peer.isOnline,
            lastSeenAt = peer.lastSeenAt,
            nowMillis = nowMillis,
        )
    }
    val statusLabel = when (presence) {
        ThreadPresence.Typing -> copy.statusTyping
        ThreadPresence.Online -> copy.statusOnline
        ThreadPresence.Offline -> copy.statusOffline
        is ThreadPresence.Ago -> if (presence.count == null) {
            strings.get(presence.key)
        } else {
            strings.format(presence.key, "count" to presence.count.toString())
        }
    }

    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val imeBottom = WindowInsets.ime.asPaddingValues().calculateBottomPadding()
    val bottomInset = when {
        keyboardFixture -> THREAD_IME_FIXTURE_INSET_DP.dp
        else -> maxOf(navBottom, imeBottom)
    }

    fun appendOutgoing(message: ThreadMessage) {
        messages = messages + message
        scope.launch {
            delay(350)
            messages = messages.map { current ->
                if (current.id == message.id && current.sendStatus == ThreadSendStatus.SENDING) {
                    threadMessageSent(current)
                } else {
                    current
                }
            }
        }
        scope.launch { listState.animateScrollToItem(0) }
    }

    val composerDisabled = if (fixtureMode) {
        false
    } else {
        // Hold sends until the thread is loaded and its recipient is known, so an optimistic
        // message is never appended for a send the planner would drop.
        fscpThreadLocked(fscpState, isGroupChat = false) || loading || peer.userUuid.isBlank()
    }

    fun sendDraft() {
        val editingId = editingMessageId
        if (editingId != null) {
            val target = messages.firstOrNull { it.id == editingId } ?: return
            val edited = threadApplyEdit(target, draft) ?: return
            messages = threadReplaceMessage(messages, edited)
            draft = ""
            editingMessageId = null
            return
        }
        val now = System.currentTimeMillis()
        val state = resolveThreadComposer(
            draft = draft,
            disabled = composerDisabled,
            hasPendingImages = draftImages.any { it.preparing },
            imagesCount = draftImages.size,
            voiceMode = voiceState.active,
        )
        if (!state.canSendText) return
        val trimmed = draft.trim()
        val hasImages = draftImages.isNotEmpty()
        if (!fixtureMode) {
            if (hasImages) {
                val draftSnapshot = draftImages
                if (draftSnapshot.any { it.preparing || it.preparedPath == null }) return
                val messageId = newFscpV2UuidV7()
                val messageKeyId = newFscpV2UuidV7()
                val createdAt = formatThreadIsoUtc(now)
                val message = ThreadMessage(
                    id = messageId,
                    isFromMe = true,
                    text = trimmed,
                    createdAt = createdAt,
                    kind = ThreadMessageKind.PHOTO,
                    images = draftSnapshot.map { draftImage ->
                        ThreadImageBlock(
                            ratio = draftImage.ratio ?: THREAD_DEFAULT_IMAGE_RATIO,
                            localPath = draftImage.previewPath,
                        )
                    },
                    sendStatus = ThreadSendStatus.SENDING,
                    replyTo = replyDraft,
                )
                draft = ""
                draftImages = emptyList()
                replyDraft = null
                mediaNotice = null
                messages = messages + message
                scope.launch { listState.animateScrollToItem(0) }
                scope.launch {
                    val preparePlaintext: suspend () -> FscpOutgoingPlaintext? = prepare@{
                        val uploadedImages = ArrayList<FscpPlaintextImage>(draftSnapshot.size)
                        for (draftImage in draftSnapshot) {
                            val path = draftImage.preparedPath ?: return@prepare null
                            val bytes = withContext(Dispatchers.IO) {
                                runCatching {
                                    val file = File(path)
                                    if (!file.isFile || file.length() <= 0L) null else file.readBytes()
                                }.getOrNull()
                            } ?: return@prepare null
                            val uploaded = runtime.mediaV2Uploader.uploadImage(
                                toUserUuid = peer.userUuid,
                                friBytes = bytes,
                            ) ?: return@prepare null
                            uploadedImages += FscpPlaintextImage(
                                assetUuid = uploaded.assetUuid,
                                contentType = FSCP_MEDIA_IMAGE_CONTENT_TYPE,
                                encryption = uploaded.encryption,
                            )
                        }
                        fscpBuildOutgoingBlockPlaintext(
                            text = trimmed.takeIf { it.isNotEmpty() },
                            images = uploadedImages,
                            clientCreatedAt = createdAt,
                        )
                    }
                    val result = controller.sendMessage(
                        conversationUuid = conversationUuid,
                        recipientUserUuid = peer.userUuid,
                        messageUuid = messageId,
                        messageKeyId = messageKeyId,
                        clientCreatedAt = createdAt,
                        uploadWire = { wire ->
                            if (api.sendMessage(conversationUuid, wire) != null) {
                                FscpSendAttemptOutcome.ACKED
                            } else {
                                FscpSendAttemptOutcome.TRANSPORT_FAILURE
                            }
                        },
                        regeneratedMessageUuid = newFscpV2UuidV7(),
                        preparePlaintext = preparePlaintext,
                    )
                    messages = messages.map { current ->
                        if (current.id != messageId) {
                            current
                        } else {
                            when (result) {
                                is FscpSendUiState.Sent -> current.copy(sendStatus = null)
                                is FscpSendUiState.Sending -> current
                                else -> current.copy(sendStatus = ThreadSendStatus.FAILED)
                            }
                        }
                    }
                    if (result is FscpSendUiState.Sent) {
                        dataCache?.invalidate(FloraPreloadKeys.threadFirst(conversationUuid))
                        dataCache?.invalidate(FloraPreloadKeys.MESSAGES_CONVERSATIONS)
                    }
                }
                return
            }
            val messageId = newFscpV2UuidV7()
            val messageKeyId = newFscpV2UuidV7()
            val createdAt = formatThreadIsoUtc(now)
            val message = ThreadMessage(
                id = messageId,
                isFromMe = true,
                text = trimmed,
                createdAt = createdAt,
                kind = ThreadMessageKind.TEXT,
                sendStatus = ThreadSendStatus.SENDING,
                replyTo = replyDraft,
            )
            draft = ""
            replyDraft = null
            messages = messages + message
            scope.launch { listState.animateScrollToItem(0) }
            scope.launch {
                val result = controller.sendText(
                    conversationUuid = conversationUuid,
                    recipientUserUuid = peer.userUuid,
                    text = trimmed,
                    messageUuid = messageId,
                    messageKeyId = messageKeyId,
                    clientCreatedAt = createdAt,
                    uploadWire = { wire ->
                        if (api.sendMessage(conversationUuid, wire) != null) {
                            FscpSendAttemptOutcome.ACKED
                        } else {
                            FscpSendAttemptOutcome.TRANSPORT_FAILURE
                        }
                    },
                    regeneratedMessageUuid = newFscpV2UuidV7(),
                )
                messages = messages.map { current ->
                    if (current.id != messageId) {
                        current
                    } else {
                        when (result) {
                            is FscpSendUiState.Sent -> current.copy(sendStatus = null)
                            is FscpSendUiState.Sending -> current
                            else -> current.copy(sendStatus = ThreadSendStatus.FAILED)
                        }
                    }
                }
                if (result is FscpSendUiState.Sent) {
                    dataCache?.invalidate(FloraPreloadKeys.threadFirst(conversationUuid))
                    dataCache?.invalidate(FloraPreloadKeys.MESSAGES_CONVERSATIONS)
                }
            }
            return
        }
        val message = ThreadMessage(
            id = "local-$now",
            isFromMe = true,
            text = trimmed,
            createdAt = formatThreadIsoUtc(now),
            kind = if (hasImages) ThreadMessageKind.PHOTO else ThreadMessageKind.TEXT,
            images = if (hasImages) {
                draftImages.map { ThreadImageBlock(ratio = THREAD_DEFAULT_IMAGE_RATIO) }
            } else {
                emptyList()
            },
            sendStatus = ThreadSendStatus.SENDING,
            replyTo = replyDraft,
        )
        draft = ""
        draftImages = emptyList()
        replyDraft = null
        appendOutgoing(message)
    }

    fun retryFailedSend() {
        val failedMessage = messages.lastOrNull {
            it.isFromMe && it.sendStatus == ThreadSendStatus.FAILED
        }
        val sendUuid = when (val send = fscpState.send) {
            is FscpSendUiState.Failed -> send.messageUuid
            is FscpSendUiState.Pending -> send.messageUuid
            is FscpSendUiState.RetryWire -> send.messageUuid
            is FscpSendUiState.Rebuild -> send.messageUuid
            else -> null
        } ?: failedMessage?.id ?: return
        if (fixtureMode) {
            scope.launch {
                val result = controller.retryPendingSend(
                    ownerUserUuid = null,
                    messageUuid = sendUuid,
                    uploadWire = { FscpSendAttemptOutcome.ACKED },
                    regeneratedMessageUuid = "fixture-retry-$sendUuid",
                )
                if (result is FscpSendUiState.Sent) {
                    messages = messages.map { current ->
                        if (current.sendStatus == ThreadSendStatus.FAILED) {
                            current.copy(sendStatus = null)
                        } else {
                            current
                        }
                    }
                }
            }
            return
        }
        scope.launch {
            val result = controller.retryPendingSend(
                ownerUserUuid = null,
                messageUuid = sendUuid,
                uploadWire = { wire ->
                    if (api.sendMessage(conversationUuid, wire) != null) {
                        FscpSendAttemptOutcome.ACKED
                    } else {
                        FscpSendAttemptOutcome.TRANSPORT_FAILURE
                    }
                },
                regeneratedMessageUuid = newFscpV2UuidV7(),
            )
            messages = messages.map { current ->
                val target = current.id == sendUuid ||
                    (failedMessage != null && current.id == failedMessage.id)
                if (target && current.sendStatus == ThreadSendStatus.FAILED) {
                    if (result is FscpSendUiState.Sent) {
                        current.copy(sendStatus = null)
                    } else {
                        current.copy(sendStatus = ThreadSendStatus.FAILED)
                    }
                } else {
                    current
                }
            }
            if (result is FscpSendUiState.Sent) {
                dataCache?.invalidate(FloraPreloadKeys.threadFirst(conversationUuid))
                dataCache?.invalidate(FloraPreloadKeys.MESSAGES_CONVERSATIONS)
            }
        }
    }

    fun addDraftImage() {
        if (!fixtureMode) return
        if (!threadCanAddDraftImage(draftImages)) return
        val now = System.currentTimeMillis()
        val id = threadDraftImageNextId(draftImages, now)
        draftImages = threadDraftImageAdd(draftImages, ThreadDraftImage(id = id))
    }

    fun removeDraftImage(index: Int) {
        val target = draftImages.getOrNull(index) ?: return
        target.previewPath?.let { path -> runCatching { File(path).delete() } }
        target.preparedPath?.let { path -> runCatching { File(path).delete() } }
        draftImages = threadDraftImageRemove(draftImages, index)
    }

    fun preparePickedImage(uri: Uri) {
        if (fixtureMode) return
        if (!threadCanAddDraftImage(draftImages)) {
            mediaNotice = strings.format(
                "mobile.chat.photo_limit",
                "max" to THREAD_MAX_DRAFT_IMAGES.toString(),
            )
            return
        }
        val id = threadDraftImageNextId(draftImages, System.currentTimeMillis())
        draftImages = threadDraftImageAdd(draftImages, ThreadDraftImage(id = id, preparing = true))
        mediaNotice = null
        scope.launch {
            val stem = newFscpV2UuidV7()
            val prepared = prepareDraftImageFile(
                cacheDir = appContext.cacheDir,
                contentResolver = appContext.contentResolver,
                uri = uri,
                fileNameStem = stem,
            )
            if (draftImages.none { it.id == id }) {
                prepared.previewPath?.let { path -> runCatching { File(path).delete() } }
                prepared.preparedPath?.let { path -> runCatching { File(path).delete() } }
                return@launch
            }
            if (prepared.errorKey != null) {
                draftImages = draftImages.filterNot { it.id == id }
                mediaNotice = strings.get(prepared.errorKey)
            } else {
                draftImages = draftImages.map { image ->
                    if (image.id == id) {
                        image.copy(
                            preparing = false,
                            previewPath = prepared.previewPath,
                            preparedPath = prepared.preparedPath,
                            ratio = prepared.ratio,
                        )
                    } else {
                        image
                    }
                }
            }
        }
    }

    val photoPicker = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        if (uri != null) preparePickedImage(uri)
    }

    fun discardRealVoice() {
        voicePollJob?.cancel()
        voicePollJob = null
        voiceTranscodeJob?.cancel()
        voiceTranscodeJob = null
        deleteVoiceFile(preparedVoice)
        preparedVoice = null
        recordedVoice?.let { audioRecorder?.deleteRecorded(it) }
        audioRecorder?.cancel()
        recordedVoice = null
        voiceState = ThreadVoiceState()
    }

    fun stopRealVoice() {
        val recorder = audioRecorder ?: return
        voicePollJob?.cancel()
        voicePollJob = null
        voiceTranscodeJob?.cancel()
        voiceTranscodeJob = null
        deleteVoiceFile(preparedVoice)
        preparedVoice = null
        val elapsed = recorder.elapsedMs()
        val audio = runCatching { recorder.stop() }.getOrNull()
        if (audio == null) {
            recordedVoice = null
            voiceState = ThreadVoiceState()
            return
        }
        recordedVoice = audio
        val transcoder = voiceTranscoder
        if (transcoder != null) {
            voiceTranscodeJob = scope.launch {
                val outcome = withContext(Dispatchers.IO) { transcoder.transcode(audio.uri) }
                if (outcome is VoiceTranscodeOutcome.Ready) {
                    preparedVoice = outcome.voice
                }
            }
        }
        voiceState = voiceState.copy(
            recording = false,
            elapsedMs = maxOf(audio.durationMs, elapsed),
            canSend = true,
            waveform = voiceState.waveform.ifEmpty {
                AudioLogic.buildScrollingInlineWaveform(
                    emptyList(),
                    AudioLogic.WAVE_BAR_COUNT,
                    matchExtractSensitivity = true,
                )
            },
        )
    }

    fun beginRealRecording() {
        val recorder = audioRecorder ?: return
        val started = runCatching {
            recorder.start(AudioLogic.DEFAULT_MAX_DURATION_MS.toDouble())
        }.isSuccess
        if (!started) {
            recordedVoice = null
            voiceState = ThreadVoiceState()
            return
        }
        recordedVoice = null
        editingMessageId = null
        replyDraft = null
        emojiOpen = false
        voiceState = ThreadVoiceState(
            active = true,
            recording = true,
            elapsedMs = 0L,
            canSend = false,
            waveform = AudioLogic.buildScrollingInlineWaveform(
                emptyList(),
                AudioLogic.WAVE_BAR_COUNT,
                matchExtractSensitivity = true,
            ),
        )
        voicePollJob?.cancel()
        voicePollJob = scope.launch {
            val levels = ArrayList<Float>(AudioLogic.WAVE_BAR_COUNT * 4)
            while (voiceState.active && voiceState.recording) {
                val elapsed = recorder.elapsedMs()
                levels.add(AudioLogic.waveLevelFromMeter(recorder.levelDbfs()))
                while (levels.size > AudioLogic.WAVE_BAR_COUNT * 4) levels.removeAt(0)
                voiceState = voiceState.copy(
                    elapsedMs = elapsed,
                    waveform = AudioLogic.buildScrollingInlineWaveform(
                        levels,
                        AudioLogic.WAVE_BAR_COUNT,
                        matchExtractSensitivity = true,
                    ),
                )
                if (recorder.pollAutoFinalize()) {
                    stopRealVoice()
                    break
                }
                delay(AudioLogic.LIVE_METER_INTERVAL_MS)
            }
        }
    }

    val microphonePermissionsLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions(),
    ) { results ->
        if (PlatformPermissions.requestSnapshot(PlatformPermission.RECORD_AUDIO, results).granted) {
            beginRealRecording()
        }
    }

    fun startVoice() {
        if (!fixtureMode) {
            if (composerDisabled || voiceState.active) return
            if (PlatformPermissions.isGranted(appContext, PlatformPermission.RECORD_AUDIO)) {
                beginRealRecording()
            } else {
                val requested = PlatformPermissions.requestArray(PlatformPermission.RECORD_AUDIO)
                if (requested.isNotEmpty()) {
                    runCatching { microphonePermissionsLauncher.launch(requested) }
                }
            }
            return
        }
        editingMessageId = null
        replyDraft = null
        emojiOpen = false
        voiceState = ThreadVoiceState(
            active = true,
            recording = true,
            elapsedMs = 0L,
            canSend = false,
            waveform = threadFixtureVoiceWaveform(seed = 11),
        )
    }

    fun stopVoice() {
        if (!voiceState.active) return
        if (!fixtureMode) {
            stopRealVoice()
            return
        }
        val duration = if (voiceState.elapsedMs > 0L) {
            voiceState.elapsedMs
        } else {
            ThreadFixture.VoiceFixtureElapsedMs
        }
        voiceState = voiceState.copy(
            recording = false,
            elapsedMs = duration,
            canSend = true,
            waveform = voiceState.waveform.ifEmpty { threadFixtureVoiceWaveform(seed = 11) },
        )
    }

    fun sendVoice() {
        if (!voiceState.active || !voiceState.canSend || voiceSending) return
        val state = voiceState
        val now = System.currentTimeMillis()
        val attachedVoice = preparedVoice ?: recordedVoice?.let {
            TranscodedVoice(it.uri, it.mimeType)
        }
        if (fixtureMode) {
            voiceSending = true
            val message = ThreadMessage(
                id = "local-voice-$now",
                isFromMe = true,
                createdAt = formatThreadIsoUtc(now),
                kind = ThreadMessageKind.VOICE,
                voiceDurationMs = state.elapsedMs,
                voiceWaveform = state.waveform,
                sendStatus = ThreadSendStatus.SENDING,
                localMediaUri = attachedVoice?.uri,
                mediaContentType = attachedVoice?.contentType,
            )
            voicePollJob?.cancel()
            voicePollJob = null
            voiceTranscodeJob?.cancel()
            voiceTranscodeJob = null
            preparedVoice = null
            recordedVoice = null
            voiceState = ThreadVoiceState()
            voiceSending = false
            appendOutgoing(message)
            return
        }
        if (attachedVoice == null) return
        val durationMs = maxOf(1L, state.elapsedMs)
        val contentType = attachedVoice.contentType.trim().ifEmpty { AudioLogic.MIME_TYPE }
        val waveform = state.waveform
        val localPath = attachedVoice.uri.toUri().path
        val messageId = newFscpV2UuidV7()
        val messageKeyId = newFscpV2UuidV7()
        val createdAt = formatThreadIsoUtc(now)
        val message = ThreadMessage(
            id = messageId,
            isFromMe = true,
            createdAt = createdAt,
            kind = ThreadMessageKind.VOICE,
            voiceDurationMs = durationMs,
            voiceWaveform = waveform,
            sendStatus = ThreadSendStatus.SENDING,
            localMediaUri = attachedVoice.uri,
            mediaContentType = contentType,
            replyTo = replyDraft,
        )
        voicePollJob?.cancel()
        voicePollJob = null
        voiceTranscodeJob?.cancel()
        voiceTranscodeJob = null
        preparedVoice = null
        recordedVoice = null
        voiceState = ThreadVoiceState()
        replyDraft = null
        voiceSending = true
        mediaNotice = null
        messages = messages + message
        scope.launch { listState.animateScrollToItem(0) }
        scope.launch {
            try {
                val preparePlaintext: suspend () -> FscpOutgoingPlaintext? = prepare@{
                    val path = localPath ?: return@prepare null
                    val bytes = withContext(Dispatchers.IO) {
                        runCatching {
                            val file = File(path)
                            if (!file.isFile || file.length() <= 0L ||
                                file.length() > AudioLogic.MAX_UPLOAD_BYTES
                            ) {
                                null
                            } else {
                                file.readBytes()
                            }
                        }.getOrNull()
                    } ?: return@prepare null
                    val uploaded = runtime.mediaV2Uploader.uploadVoice(
                        toUserUuid = peer.userUuid,
                        audioBytes = bytes,
                        durationMs = durationMs,
                    ) ?: return@prepare null
                    val voice = FscpPlaintextVoice(
                        assetUuid = uploaded.assetUuid,
                        contentType = contentType,
                        encryption = uploaded.encryption,
                        durationMs = durationMs,
                        waveform = waveform,
                    )
                    fscpBuildOutgoingBlockPlaintext(
                        text = null,
                        voices = listOf(voice),
                        clientCreatedAt = createdAt,
                    )
                }
                val result = controller.sendMessage(
                    conversationUuid = conversationUuid,
                    recipientUserUuid = peer.userUuid,
                    messageUuid = messageId,
                    messageKeyId = messageKeyId,
                    clientCreatedAt = createdAt,
                    uploadWire = { wire ->
                        if (api.sendMessage(conversationUuid, wire) != null) {
                            FscpSendAttemptOutcome.ACKED
                        } else {
                            FscpSendAttemptOutcome.TRANSPORT_FAILURE
                        }
                    },
                    regeneratedMessageUuid = newFscpV2UuidV7(),
                    preparePlaintext = preparePlaintext,
                )
                messages = messages.map { current ->
                    if (current.id != messageId) {
                        current
                    } else {
                        when (result) {
                            is FscpSendUiState.Sent -> current.copy(sendStatus = null)
                            is FscpSendUiState.Sending -> current
                            else -> current.copy(sendStatus = ThreadSendStatus.FAILED)
                        }
                    }
                }
                if (result is FscpSendUiState.Sent) {
                    dataCache?.invalidate(FloraPreloadKeys.threadFirst(conversationUuid))
                    dataCache?.invalidate(FloraPreloadKeys.MESSAGES_CONVERSATIONS)
                }
            } finally {
                voiceSending = false
            }
        }
    }

    fun releaseVoicePlayer() {
        voicePlayRequest += 1
        voicePlayPollJob?.cancel()
        voicePlayPollJob = null
        audioPlayer?.let { player ->
            voicePlayerId?.let { id -> runCatching { player.releasePlayer(id) } }
        }
        voicePlayerId = null
        voicePlayerMessageId = null
        playingVoiceId = null
    }

    fun startVoicePolling(playerId: String, messageId: String) {
        voicePlayPollJob?.cancel()
        voicePlayPollJob = scope.launch {
            while (true) {
                delay(200L)
                val player = audioPlayer ?: break
                val status = runCatching { player.status(playerId) }.getOrNull() ?: break
                if (!status.playing) {
                    if (voicePlayerId == playerId) releaseVoicePlayer()
                    break
                }
                if ((messages.firstOrNull { it.id == messageId }?.voiceDurationMs ?: 0L) <= 0L &&
                    status.durationMs > 0L
                ) {
                    val duration = status.durationMs
                    messages = messages.map { current ->
                        if (current.id == messageId && (current.voiceDurationMs ?: 0L) <= 0L) {
                            current.copy(voiceDurationMs = duration)
                        } else {
                            current
                        }
                    }
                }
            }
        }
    }

    suspend fun resolveVoiceSource(message: ThreadMessage): String? {
        val localUri = message.localMediaUri?.trim().orEmpty()
        if (localUri.isNotEmpty()) {
            val localPath = localUri.toUri().path
            if (!localPath.isNullOrEmpty() && File(localPath).isFile) return localUri
        }
        val voice = message.voice ?: return null
        return runtime.voiceStore.cachedVoiceUri(voice.assetUuid)
            ?: runtime.voiceStore.loadMessageVoice(
                assetUuid = voice.assetUuid,
                contentType = voice.contentType,
                encryption = voice.encryption,
            )
    }

    fun toggleVoicePlayback(message: ThreadMessage) {
        if (fixtureMode) {
            playingVoiceId = if (playingVoiceId == message.id) null else message.id
            return
        }
        val player = audioPlayer ?: return
        val activePlayerId = voicePlayerId
        if (playingVoiceId == message.id && activePlayerId != null) {
            voicePlayPollJob?.cancel()
            voicePlayPollJob = null
            runCatching { player.pause(activePlayerId) }
            playingVoiceId = null
            return
        }
        if (voicePlayerMessageId == message.id && activePlayerId != null) {
            val resumed = runCatching {
                player.play(activePlayerId)
                playingVoiceId = message.id
                startVoicePolling(activePlayerId, message.id)
            }.isSuccess
            if (!resumed) {
                releaseVoicePlayer()
                mediaNotice = strings.get("mobile.chat.voice.failed_play")
            }
            return
        }
        releaseVoicePlayer()
        val request = voicePlayRequest
        mediaNotice = null
        scope.launch {
            try {
                val source = resolveVoiceSource(message)
                if (source == null) {
                    mediaNotice = strings.get("mobile.chat.voice.failed_play")
                    return@launch
                }
                val handle = player.createPlayer(source)
                if (request != voicePlayRequest) {
                    runCatching { player.releasePlayer(handle.playerId) }
                    return@launch
                }
                voicePlayerId = handle.playerId
                voicePlayerMessageId = message.id
                if ((message.voiceDurationMs ?: 0L) <= 0L && handle.durationMs > 0L) {
                    messages = messages.map { current ->
                        if (current.id == message.id) {
                            current.copy(voiceDurationMs = handle.durationMs)
                        } else {
                            current
                        }
                    }
                }
                player.play(handle.playerId)
                playingVoiceId = message.id
                startVoicePolling(handle.playerId, message.id)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                if (request == voicePlayRequest) releaseVoicePlayer()
                mediaNotice = strings.get("mobile.chat.voice.failed_play")
            }
        }
    }

    fun openSafety() {
        if (fixtureMode) {
            if (safetyState == ThreadSafetyViewState.Idle) {
                safetyState = ThreadFixture.initialSafetyState(
                    FloraShellFixture.MessagesThreadSafety,
                )
            }
            safetyOpen = true
            return
        }
        safetyOpen = true
        scope.launch {
            safetyState = controller.openSafety(
                conversationUuid = conversationUuid,
                ownIdentity = null,
                peerIdentity = null,
                peerWire = latestPeerWire,
            )
        }
    }

    fun onBubbleAction(id: ThreadBubbleMenuId, message: ThreadMessage) {
        when (id) {
            ThreadBubbleMenuId.REPLY -> {
                val next = threadReplyDraftFromMessage(message, peerDisplayName, selfName, copy)
                if (next != null) {
                    replyDraft = next
                    editingMessageId = null
                }
            }

            ThreadBubbleMenuId.COPY -> {
                val text = threadMessageCopyText(message, copy)
                if (text.isNotEmpty()) {
                    if (fixtureMode) {
                        runCatching { clipboard.setText(AnnotatedString(text)) }
                    } else {
                        systemClipboard.copy(text, ClipboardKind.MESSAGE)
                    }
                }
            }

            ThreadBubbleMenuId.FORWARD, ThreadBubbleMenuId.PIN -> Unit

            ThreadBubbleMenuId.EDIT -> {
                if (message.isFromMe) {
                    editingMessageId = message.id
                    replyDraft = null
                    draft = message.text
                    draftImages = emptyList()
                    emojiOpen = false
                }
            }

            ThreadBubbleMenuId.DELETE -> pendingDeleteMessageId = message.id

            ThreadBubbleMenuId.REPORT -> {
                reportCategory = threadReportCategoryDefault()
                reportError = null
                reportOpen = true
            }
        }
        bubbleTargetId = null
    }

    fun confirmDeleteMessage(messageId: String) {
        pendingDeleteMessageId = null
        if (editingMessageId == messageId) {
            editingMessageId = null
            draft = ""
        }
        if (fixtureMode) {
            messages = threadRemoveMessage(messages, messageId)
        } else {
            scope.launch {
                if (api.deleteMessage(conversationUuid, messageId)) {
                    messages = threadRemoveMessage(messages, messageId)
                    dataCache?.invalidate(FloraPreloadKeys.threadFirst(conversationUuid))
                    dataCache?.invalidate(FloraPreloadKeys.MESSAGES_CONVERSATIONS)
                }
            }
        }
    }

    BackHandler {
        when {
            pendingDeleteMessageId != null -> pendingDeleteMessageId = null
            pendingDeleteChat -> pendingDeleteChat = false
            membersOpen -> membersOpen = false
            unlockOpen -> unlockOpen = false
            safetyOpen -> safetyOpen = false
            reportOpen -> if (!reportBusy) reportOpen = false
            emojiOpen -> emojiOpen = false
            bubbleTargetId != null -> bubbleTargetId = null
            moreMenuOpen -> moreMenuOpen = false
            editingMessageId != null -> {
                editingMessageId = null
                draft = ""
            }
            replyDraft != null -> replyDraft = null
            voiceState.active -> if (fixtureMode) {
                voiceState = ThreadVoiceState()
            } else {
                discardRealVoice()
            }
            else -> runtime.navigator.back()
        }
    }

    BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val windowWidthPx = constraints.maxWidth.toFloat()
        val screenWidthDp = windowWidthPx / density
        FloraSurfaceScaffold(
            surface = FloraSurface.MESSAGES_THREAD,
            modifier = Modifier.fillMaxSize(),
        ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(palette.bg),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .background(palette.bg),
            ) {
                ThreadHeader(
                    peer = peer,
                    statusLabel = statusLabel,
                    strings = strings,
                    onBack = { runtime.navigator.back() },
                    onMore = {
                        moreMenuOpen = !moreMenuOpen
                        bubbleTargetId = null
                    },
                    imageStore = imageStore,
                )
                val blockedKey = fscpThreadBlockedTextKey(fscpState, isGroupChat = false)
                if (blockedKey != null) {
                    ThreadFscpNoticeBanner(
                        text = strings.get(blockedKey),
                        onClick = {
                            when {
                                // A failed or ownerless initial check has no verdict yet: retry the
                                // whole check instead of opening the v1 unlock sheet.
                                fscpState.initialCheck == FscpInitialCheck.FAILED ||
                                    fscpState.initialCheck == FscpInitialCheck.NO_USER ->
                                    scope.launch { controller.retryProvisioning() }
                                fscpProvisioningOwnsEncryption(fscpState.provisioning) &&
                                    fscpState.provisioning != FscpProvisioningState.PasswordRequired ->
                                    scope.launch { controller.retryProvisioning() }
                                else -> {
                                    controller.resetUnlock()
                                    unlockOpen = true
                                }
                            }
                        },
                    )
                }
                val visibleWarnings = fscpVisibleIdentityWarnings(fscpState.identityWarnings)
                if (visibleWarnings.isNotEmpty()) {
                    ThreadIdentityWarningBanner(
                        warnings = visibleWarnings,
                        peerDisplayName = peerDisplayName,
                        strings = strings,
                        onVerify = { openSafety() },
                        onDismiss = { controller.dismissIdentityWarnings() },
                    )
                }
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f)
                        .onGloballyPositioned { coordinates ->
                            val bounds = coordinates.boundsInRoot()
                            feedTopPx = bounds.top
                            feedBottomPx = bounds.bottom
                        },
                ) {
                    if (rows.isEmpty()) {
                        ThreadThreadPlaceholder(
                            loading = loading,
                            loadError = loadError,
                            decryptUnavailable = !fixtureMode && hadRawMessages,
                            copy = copy,
                        )
                    } else {
                        LazyColumn(
                            state = listState,
                            reverseLayout = true,
                            modifier = Modifier.fillMaxSize(),
                            contentPadding = PaddingValues(0.dp),
                        ) {
                            items(rows, key = { it.key }) { row ->
                                ThreadMessageRowItem(
                                    row = row,
                                    peer = peer,
                                    copy = copy,
                                    language = language,
                                    nowMillis = nowMillis,
                                    screenWidthDp = screenWidthDp,
                                    measurer = measurer,
                                    imageStore = imageStore,
                                    playingVoiceId = playingVoiceId,
                                    onBubbleClick = { message ->
                                        bubbleTargetId = message.id
                                        emojiOpen = false
                                        moreMenuOpen = false
                                        pendingDeleteMessageId = null
                                    },
                                    onVoicePlay = { message -> toggleVoicePlayback(message) },
                                    onBubbleRect = { id, rect ->
                                        val previous = bubbleRects[id]
                                        if (previous == null || previous != rect) {
                                            bubbleRects[id] = rect
                                        }
                                    },
                                )
                            }
                        }
                    }
                    val atBottom by remember(listState) {
                        derivedStateOf {
                            val thresholdPx = 2 * THREAD_GRID_DP * density
                            listState.firstVisibleItemIndex == 0 &&
                                listState.firstVisibleItemScrollOffset <= thresholdPx
                        }
                    }
                    if (rows.isNotEmpty() && !atBottom) {
                        ThreadJumpLatestButton(
                            label = copy.jumpLatest,
                            modifier = Modifier
                                .align(Alignment.BottomCenter)
                                .padding(bottom = THREAD_GRID_DP.dp),
                            onClick = {
                                scope.launch { listState.animateScrollToItem(0) }
                            },
                        )
                    }
                }
                val hasFailedSend = messages.any {
                    it.isFromMe && it.sendStatus == ThreadSendStatus.FAILED
                }
                val sendRetryVisible = hasFailedSend ||
                    fscpState.send is FscpSendUiState.Failed ||
                    fscpState.send is FscpSendUiState.Pending ||
                    fscpState.send is FscpSendUiState.RetryWire ||
                    fscpState.send is FscpSendUiState.Rebuild
                if (sendRetryVisible) {
                    val failedSend = fscpState.send as? FscpSendUiState.Failed
                    ThreadSendRetryBar(
                        text = strings.get(
                            failedSend?.messageKey ?: "mobile.chat.send.retry_failed",
                        ),
                        actionLabel = strings.get("mobile.chat.send.retry_action"),
                        onRetry = { retryFailedSend() },
                    )
                }
                val editingId = editingMessageId
                if (editingId != null) {
                    ThreadComposeEditBar(
                        preview = draft,
                        strings = strings,
                        onDismiss = {
                            editingMessageId = null
                            draft = ""
                        },
                    )
                } else {
                    replyDraft?.let { reply ->
                        ThreadComposeReplyBar(
                            reply = reply,
                            strings = strings,
                            onDismiss = { replyDraft = null },
                        )
                    }
                }
                mediaNotice?.let { notice ->
                    ThreadMediaNotice(
                        text = notice,
                        onDismiss = { mediaNotice = null },
                    )
                }
                ThreadComposer(
                    draft = draft,
                    onDraftChange = { draft = it },
                    onSend = { sendDraft() },
                    copy = copy,
                    suppressIme = keyboardFixture,
                    requestFocusOnStart = keyboardFixture,
                    disabled = composerDisabled,
                    voiceAvailable = true,
                    hasPendingImages = draftImages.any { it.preparing },
                    imagesCount = draftImages.size,
                    onEmojiClick = { emojiOpen = !emojiOpen },
                    onAttachClick = if (fixtureMode) {
                        ({ addDraftImage() })
                    } else {
                        ({ runCatching { photoPicker.launch("image/*") } })
                    },
                    onVoiceClick = { startVoice() },
                    images = draftImages,
                    onRemoveImage = { index -> removeDraftImage(index) },
                    emojiActive = emojiOpen,
                    voiceState = voiceState,
                    onVoiceDiscard = {
                        if (fixtureMode) voiceState = ThreadVoiceState() else discardRealVoice()
                    },
                    onVoiceStop = { stopVoice() },
                    onVoiceSend = { sendVoice() },
                    voiceSending = voiceSending,
                )
                if (emojiOpen) {
                    ThreadEmojiDock(
                        strings = strings,
                        onPickEmoji = { emoji ->
                            draft = insertThreadEmoji(draft, emoji)
                        },
                    )
                }
                Spacer(modifier = Modifier.height(bottomInset))
            }

            if (moreMenuOpen) {
                ThreadChatMoreMenu(
                    isGroup = false,
                    isMuted = muted,
                    isArchived = false,
                    strings = strings,
                    onClose = { moreMenuOpen = false },
                    onSearch = {},
                    onMedia = {},
                    onPinned = {},
                    onMuteForever = { muted = true },
                    onMuteTemporary = { muted = true },
                    onUnmute = { muted = false },
                    onSafetyNumber = { openSafety() },
                    onArchive = {},
                    onUnarchive = {},
                    onDelete = { pendingDeleteChat = true },
                )
            }

            val bubbleTarget = bubbleTargetId?.let { id ->
                messages.firstOrNull { it.id == id }
            }
            if (bubbleTarget != null) {
                ThreadBubbleMenuOverlay(
                    target = bubbleTarget,
                    anchor = bubbleRects[bubbleTarget.id],
                    feedTopPx = feedTopPx,
                    feedBottomPx = feedBottomPx,
                    screenWidthPx = windowWidthPx,
                    copy = copy,
                    strings = strings,
                    onClose = { bubbleTargetId = null },
                    onAction = { id, message -> onBubbleAction(id, message) },
                )
            }

            ThreadReportModal(
                visible = reportOpen,
                category = reportCategory,
                strings = strings,
                busy = reportBusy,
                error = reportError,
                onCategoryChange = { reportCategory = it },
                onDismiss = {
                    if (!reportBusy) {
                        reportOpen = false
                        reportError = null
                    }
                },
                onConfirm = {
                    if (!reportBusy) {
                        if (fixtureMode) {
                            reportOpen = false
                            reportError = null
                        } else {
                            reportError = strings.get("mobile.chat.report.error")
                        }
                    }
                },
            )

            ThreadGroupMembersSheet(
                visible = membersOpen,
                info = groupInfo,
                initialDraftTitle = remember(fixture) { ThreadFixture.membersDraftTitle(fixture) },
                strings = strings,
                onClose = { membersOpen = false },
                imageStore = imageStore,
            )

            ThreadSafetyNumberModal(
                visible = safetyOpen,
                peerDisplayName = peerDisplayName,
                state = safetyState,
                strings = strings,
                onClose = { safetyOpen = false },
                onVerify = {
                    safetyState = if (fixtureMode) {
                        threadSafetyVerifyLocal(safetyState)
                    } else {
                        controller.verifySafety()
                    }
                },
                onRetry = {
                    if (fixtureMode) {
                        safetyState = ThreadFixture.initialSafetyState(
                            FloraShellFixture.MessagesThreadSafety,
                        )
                    } else {
                        openSafety()
                    }
                },
            )

            MessagesFscpUnlockSheet(
                visible = unlockOpen,
                strings = strings,
                unlockState = fscpState.unlock,
                onClose = {
                    unlockOpen = false
                    controller.resetUnlock()
                },
                onSubmit = { password -> controller.unlockWithPassword(password) },
            )

            pendingDeleteMessageId?.let { messageId ->
                FloraConfirmDialog(
                    title = strings.get("mobile.chat.message.delete_title"),
                    message = strings.get("mobile.chat.message.delete_body"),
                    confirmLabel = strings.get("mobile.chat.message.menu.delete"),
                    destructive = true,
                    onConfirm = { confirmDeleteMessage(messageId) },
                    onDismiss = { pendingDeleteMessageId = null },
                    testTag = "thread_delete_message_dialog",
                )
            }

            if (pendingDeleteChat) {
                FloraConfirmDialog(
                    title = strings.get("mobile.messages.delete_chat_title"),
                    message = strings.format(
                        "mobile.chat.menu.delete_chat_body",
                        "name" to peerDisplayName,
                    ),
                    confirmLabel = strings.get("mobile.common.delete"),
                    destructive = true,
                    onConfirm = {
                        pendingDeleteChat = false
                        if (fixtureMode) {
                            runtime.navigator.back()
                        } else {
                            scope.launch {
                                if (api.deleteConversation(conversationUuid, peer.userUuid)) {
                                    dataCache?.invalidate(FloraPreloadKeys.threadFirst(conversationUuid))
                                    dataCache?.invalidate(FloraPreloadKeys.MESSAGES_CONVERSATIONS)
                                    dataCache?.invalidate(FloraPreloadKeys.MESSAGES_OVERLAY)
                                    runtime.navigator.back()
                                }
                            }
                        }
                    },
                    onDismiss = { pendingDeleteChat = false },
                    testTag = "thread_delete_chat_dialog",
                )
            }
        }
    }
    }
}

private data class PreparedDraftImage(
    val previewPath: String?,
    val preparedPath: String?,
    val ratio: Float?,
    val errorKey: String?,
)

/**
 * Copies the picked image into the app cache (preview input for the optimistic bubble) and
 * encodes the outgoing §11 media payload as FRI. Files stay in [cacheDir] until the composer
 * removes the draft or the screen disposes; failures clean both files and return a copy key.
 */
private suspend fun prepareDraftImageFile(
    cacheDir: File,
    contentResolver: ContentResolver,
    uri: Uri,
    fileNameStem: String,
): PreparedDraftImage = withContext(Dispatchers.IO) {
    val preview = File(cacheDir, "msg_draft_${fileNameStem}.img")
    val encoded = File(cacheDir, "msg_draft_${fileNameStem}.fri")
    var keepFiles = false
    try {
        val source = contentResolver.openInputStream(uri)
            ?: return@withContext PreparedDraftImage(
                null,
                null,
                null,
                "mobile.chat.message.photo_error",
            )
        source.use { input ->
            preview.outputStream().use { output -> input.copyTo(output, 64 * 1024) }
        }
        if (!preview.isFile || preview.length() <= 0L) {
            return@withContext PreparedDraftImage(
                null,
                null,
                null,
                "mobile.chat.message.photo_error",
            )
        }
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(preview.path, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) {
            return@withContext PreparedDraftImage(
                null,
                null,
                null,
                "mobile.chat.message.photo_error",
            )
        }
        val ratio = bounds.outWidth.toFloat() / bounds.outHeight.toFloat()
        val outcome = FrcI.encodeFile(
            inputPath = preview.path,
            outputPath = encoded.path,
            quality = MediaLogic.MESSAGE_IMAGE_QUALITY,
        )
        if (outcome !is FrcIOutcome.Success || !encoded.isFile || encoded.length() <= 0L) {
            return@withContext PreparedDraftImage(
                null,
                null,
                null,
                "mobile.chat.message.photo_error",
            )
        }
        if (!fscpMediaFitsStreamCapV2(encoded.length(), FSCP_MEDIA_IMAGE_STREAM_CAP)) {
            return@withContext PreparedDraftImage(
                null,
                null,
                null,
                "mobile.chat.photo_too_big",
            )
        }
        keepFiles = true
        PreparedDraftImage(
            previewPath = preview.path,
            preparedPath = encoded.path,
            ratio = ratio,
            errorKey = null,
        )
    } catch (_: Exception) {
        PreparedDraftImage(null, null, null, "mobile.chat.message.photo_error")
    } finally {
        if (!keepFiles) {
            runCatching { preview.delete() }
            runCatching { encoded.delete() }
        }
    }
}

@Composable
private fun ThreadEmojiDock(
    strings: FloraStrings,
    onPickEmoji: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    Box(
        modifier = modifier
            .fillMaxWidth()
            .background(palette.bg)
            .padding(horizontal = sPx(15).dp, vertical = sPx(15).dp),
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(sPx(320).dp)
                .clip(RoundedCornerShape(sPx(12).dp))
                .background(palette.surfaceElevated)
                .border(1.dp, palette.greenDark, RoundedCornerShape(sPx(12).dp)),
        ) {
            ComposeEmojiPanel(
                strings = strings,
                onPickEmoji = onPickEmoji,
                modifier = Modifier.fillMaxSize(),
            )
        }
    }
}

private fun rememberThreadCopy(strings: FloraStrings): ThreadCopy = ThreadCopy(
    decrypting = strings.get("mobile.messages.decrypting"),
    decryptFailed = strings.get("mobile.messages.decrypt_failed"),
    decryptUnavailable = strings.get("mobile.chat.decrypt_unavailable"),
    emptyFirstMessage = strings.get("mobile.chat.empty_first_message"),
    loadingMessages = strings.get("mobile.chat.loading_messages"),
    loadError = strings.get("mobile.chat.load_error"),
    jumpLatest = strings.get("mobile.chat.jump_latest"),
    yesterday = strings.get("mobile.time.yesterday"),
    placeholder = strings.get("mobile.chat.composer.label"),
    sendUnavailable = strings.get("mobile.chat.composer.send_unavailable"),
    send = strings.get("mobile.common.send"),
    attachPhoto = strings.get("mobile.chat.composer.photo"),
    voice = strings.get("mobile.chat.composer.voice"),
    stickers = strings.get("mobile.chat.composer.stickers"),
    keyboard = strings.get("mobile.chat.composer.keyboard"),
    backToChats = strings.get("mobile.chat.back_to_chats"),
    menu = strings.get("mobile.chat.menu.open"),
    closeMenu = strings.get("mobile.chat.menu.close"),
    receiptRead = strings.get("mobile.chat.message.receipt.read"),
    receiptSent = strings.get("mobile.chat.message.receipt.sent"),
    receiptSending = strings.get("mobile.chat.message.receipt.sending"),
    peerFallback = strings.get("mobile.chat.peer"),
    statusOnline = strings.get("mobile.chat.status.online"),
    statusOffline = strings.get("mobile.chat.status.offline"),
    statusTyping = strings.get("mobile.chat.status.typing"),
    photo = strings.get("mobile.common.photo"),
    voiceMessage = strings.get("mobile.chat.composer.voice"),
    editedLabel = strings.get("mobile.chat.message.edited"),
    failedSend = strings.get("mobile.chat.message.failed"),
)

@Composable
private fun ThreadThreadPlaceholder(
    loading: Boolean,
    loadError: Boolean,
    decryptUnavailable: Boolean,
    copy: ThreadCopy,
) {
    val palette = LocalFloraPalette.current
    val emptyStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.45,
        textAlign = TextAlign.Center,
    )
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(top = THREAD_BUBBLE_ROW_GAP_DP.dp + THREAD_GRID_DP.dp * 4f),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        if (loading) {
            CircularProgressIndicator(
                modifier = Modifier.size(24.dp),
                color = palette.greenLight,
                strokeWidth = 2.dp,
            )
            Spacer(Modifier.height(THREAD_GRID_DP.dp))
            Text(
                text = copy.loadingMessages,
                modifier = Modifier.padding(top = THREAD_GRID_DP.dp * 4f),
                style = emptyStyle,
            )
        } else {
            val label = when {
                loadError -> copy.loadError
                decryptUnavailable -> copy.decryptUnavailable
                else -> copy.emptyFirstMessage
            }
            Text(
                text = label,
                modifier = Modifier.padding(top = THREAD_GRID_DP.dp * 4f),
                style = emptyStyle,
            )
        }
    }
}

@Composable
private fun ThreadJumpLatestButton(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(16.dp)
    Box(
        modifier = modifier
            .background(palette.greenDark, shape)
            .border(1.dp, palette.greenDark, shape)
            .floraClickable(
                role = Role.Button,
                onClick = onClick
            )
            .semantics { contentDescription = label }
            .padding(horizontal = THREAD_GRID_DP.dp, vertical = THREAD_GRID_FINE_DP.dp * 2f),
    ) {
        Text(
            text = label,
            style = rnTextStyle(
                fontSize = 13,
                weight = FontWeight.Light,
                color = palette.greenLight,
                letterSpacing = 0.39,
            ),
            maxLines = 1,
        )
    }
}
