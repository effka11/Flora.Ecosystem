@file:OptIn(ExperimentalSerializationApi::class)

package social.flora.ffi

import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.collect
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.KSerializer
import kotlinx.serialization.serializer
import kotlinx.serialization.json.Json
import social.flora.ffi.contracts.BridgeApiDownloadRequestDto
import social.flora.ffi.contracts.BridgeApiRequestDto
import social.flora.ffi.contracts.BridgeApiResponseDto
import social.flora.ffi.contracts.BridgeApiUploadRequestDto
import social.flora.ffi.contracts.BridgeCommandStatus
import social.flora.ffi.contracts.BridgeHandshake
import social.flora.ffi.contracts.CommandResultDto
import social.flora.ffi.contracts.FscpBootstrapEventDto
import social.flora.ffi.contracts.FscpCheckEpochRequest
import social.flora.ffi.contracts.FscpEpochEventDto
import social.flora.ffi.contracts.FscpMaterialEventDto
import social.flora.ffi.contracts.FscpMaterialRequest
import social.flora.ffi.contracts.FscpResolveRequest
import social.flora.ffi.contracts.FscpSyncOnLoginRequest
import social.flora.ffi.contracts.FscpV2ApplyD2dEnvelopeRequest
import social.flora.ffi.contracts.FscpV2BackupOutcomeDto
import social.flora.ffi.contracts.FscpV2BootstrapEpochRequest
import social.flora.ffi.contracts.FscpV2BootstrapEpochWithPasswordRequest
import social.flora.ffi.contracts.FscpV2BootstrapOutcomeDto
import social.flora.ffi.contracts.FscpV2D2dAppliedDto
import social.flora.ffi.contracts.FscpV2D2dEnvelopeBuiltDto
import social.flora.ffi.contracts.FscpV2D2dTargetPreparedDto
import social.flora.ffi.contracts.FscpV2DeviceApprovalDto
import social.flora.ffi.contracts.FscpV2DeviceBundlesDto
import social.flora.ffi.contracts.FscpV2DeviceBundlesRequest
import social.flora.ffi.contracts.FscpV2DeviceProofDto
import social.flora.ffi.contracts.FscpV2EstablishInboundRequest
import social.flora.ffi.contracts.FscpV2EstablishOutboundRequest
import social.flora.ffi.contracts.FscpV2MaterialEnsureRequest
import social.flora.ffi.contracts.FscpV2MaterialStateDto
import social.flora.ffi.contracts.FscpV2PrepareD2dTargetRequest
import social.flora.ffi.contracts.FscpV2ReceiveDmRequest
import social.flora.ffi.contracts.FscpV2ReceivedDto
import social.flora.ffi.contracts.FscpV2RestoreKeyBackupRequest
import social.flora.ffi.contracts.FscpV2RotateKeyBackupPassphraseRequest
import social.flora.ffi.contracts.FscpV2SafetyNumberDto
import social.flora.ffi.contracts.FscpV2SafetyNumberRequest
import social.flora.ffi.contracts.FscpV2SendD2dRecoveryRequest
import social.flora.ffi.contracts.FscpV2SendDmRequest
import social.flora.ffi.contracts.FscpV2SendRetryDto
import social.flora.ffi.contracts.FscpV2SendRetryRequest
import social.flora.ffi.contracts.FscpV2SentDto
import social.flora.ffi.contracts.FscpV2SessionDto
import social.flora.ffi.contracts.FscpV2SignDeviceApprovalRequest
import social.flora.ffi.contracts.FscpV2SignDeviceProofRequest
import social.flora.ffi.contracts.SessionAuthResultDto
import social.flora.ffi.contracts.SessionCompleteProfileRequest
import social.flora.ffi.contracts.SessionPasswordResetCompleteRequest
import social.flora.ffi.contracts.SessionPasswordResetStartRequest
import social.flora.ffi.contracts.SessionPasswordResetVerifyRequest
import social.flora.ffi.contracts.SessionRegisterCancelRequest
import social.flora.ffi.contracts.SessionRegisterRequest
import social.flora.ffi.contracts.SessionRegisterVerifyRequest
import social.flora.ffi.contracts.SessionSignInRequest
import social.flora.ffi.contracts.SessionSignOutRequest
import social.flora.ffi.contracts.SessionStateDto
import social.flora.ffi.contracts.SessionTwoFactorCodeRequest
import social.flora.ffi.contracts.SessionTwoFactorPasswordRequest

/** Typed view over the events the core publishes on the FFI frame stream. */
sealed interface FfiEvent {
    data class BridgeReady(val handshake: BridgeHandshake) : FfiEvent

    data class SessionState(val state: SessionStateDto) : FfiEvent

    data class CommandCompleted(val result: CommandResultDto) : FfiEvent

    data class SessionAuth(val result: SessionAuthResultDto) : FfiEvent

    data class ApiResponse(val response: BridgeApiResponseDto) : FfiEvent

    data class Fscp(val event: FscpEvent) : FfiEvent

    /** Any event kind outside the typed decoders; the payload stays raw for later layers. */
    data class Unknown(val kind: Int, val payload: String) : FfiEvent
}

/** Outcome of [FfiClient.handshake]. */
sealed interface HandshakeOutcome {
    data class Ready(
        val handshake: BridgeHandshake,
        val state: SessionStateDto?,
    ) : HandshakeOutcome

    data class Rejected(val errorCode: Int?, val error: String?) : HandshakeOutcome

    data object Unavailable : HandshakeOutcome

    data object TimedOut : HandshakeOutcome
}

/**
 * Outcome of one `session.*` command.
 *
 * [Completed] carries the token-free typed result (its own `status` may be `rejected` with a
 * closed `errorCode`); [Rejected] means the command failed before a typed result existed
 * (for example `FFI_HOST_ERROR` or a payload validation failure).
 */
sealed interface SessionAuthOutcome {
    data class Completed(val result: SessionAuthResultDto) : SessionAuthOutcome

    data class Rejected(val errorCode: Int?, val error: String?) : SessionAuthOutcome

    data object Cancelled : SessionAuthOutcome

    data object Unavailable : SessionAuthOutcome

    data object TimedOut : SessionAuthOutcome
}

/**
 * Outcome of one `api.request`/`api.upload`/`api.download` command.
 *
 * [Completed] carries the allowlisted response for any HTTP status 100..=599; [Rejected] means
 * the host or payload failed before an `api.response` existed.
 */
sealed interface ApiOutcome {
    data class Completed(val response: BridgeApiResponseDto) : ApiOutcome

    data class Rejected(val errorCode: Int?, val error: String?) : ApiOutcome

    data object Cancelled : ApiOutcome

    data object Unavailable : ApiOutcome

    data object TimedOut : ApiOutcome
}

/**
 * Outcome of `session.sign_out`: the one session command that answers with a plain
 * `command.completed` instead of a `session.auth` event (`ffi_abi.md` §1.1).
 */
sealed interface SignOutOutcome {
    data class Completed(val result: CommandResultDto) : SignOutOutcome

    data class Rejected(val errorCode: Int?, val error: String?) : SignOutOutcome

    data object Cancelled : SignOutOutcome

    data object Unavailable : SignOutOutcome

    data object TimedOut : SignOutOutcome
}

/**
 * Kotlin client over the `flora-client-ffi` event/command stream.
 *
 * The poller drains frames on its own thread and pushes them into a hot [SharedFlow]; commands
 * correlate their `command.completed` result by `requestId`. Payloads stay token-free DTOs —
 * no token, key or raw state ever crosses this surface.
 */
class FfiClient(
    private val transport: FfiTransport = JniFfiTransport,
    private val json: Json = STRICT_JSON,
) {
    private val _events = MutableSharedFlow<FfiFrame>(
        replay = 0,
        extraBufferCapacity = EVENT_BUFFER_CAPACITY,
    )
    private val poller = FfiPoller(transport) { frames ->
        frames.forEach { frame -> _events.tryEmit(frame) }
    }
    private val dispatcherScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val waiterLock = Any()
    private val waitersByRequest = HashMap<Long, MutableList<CommandWaiter>>()
    private val handshakeWaiters = ArrayList<CommandWaiter>()
    private var dispatcherJob: Job? = null
    private var dispatcherToken: AtomicBoolean? = null

    fun available(): Boolean = transport.available()

    fun abiVersion(): Int = transport.abiVersion()

    /** Subscribes [poller] to [kindMask]; returns `0` when the core refuses the subscription. */
    fun subscribe(kindMask: Int = FfiAbi.ALL_EVENTS_MASK): Long = poller.start(kindMask)

    /** Stops the active subscription, if any. */
    fun unsubscribe() {
        poller.stop()
    }

    /** Stops the active subscription only when it matches [subscriptionId]. */
    fun unsubscribe(subscriptionId: Long): Int {
        if (poller.subscriptionId != subscriptionId) {
            return FfiAbi.INVALID_ARGUMENT
        }
        poller.stop()
        return FfiAbi.OK
    }

    fun events(): SharedFlow<FfiFrame> = _events.asSharedFlow()

    /** Decodes the typed event kinds; everything else stays [FfiEvent.Unknown]. */
    fun decodeEvent(frame: FfiFrame): FfiEvent = when (frame.kind) {
        FfiAbi.EVENT_BRIDGE_READY -> FfiEvent.BridgeReady(
            json.decodeFromString(BridgeHandshake.serializer(), frame.payload),
        )
        FfiAbi.EVENT_SESSION_STATE -> FfiEvent.SessionState(
            json.decodeFromString(SessionStateDto.serializer(), frame.payload),
        )
        FfiAbi.EVENT_COMMAND_COMPLETED -> FfiEvent.CommandCompleted(
            json.decodeFromString(CommandResultDto.serializer(), frame.payload),
        )
        FfiAbi.EVENT_SESSION_AUTH -> FfiEvent.SessionAuth(
            json.decodeFromString(SessionAuthResultDto.serializer(), frame.payload),
        )
        FfiAbi.EVENT_API_RESPONSE -> FfiEvent.ApiResponse(
            json.decodeFromString(BridgeApiResponseDto.serializer(), frame.payload),
        )
        else -> decodeFscpEvent(frame, json)?.let { FfiEvent.Fscp(it) }
            ?: FfiEvent.Unknown(frame.kind, frame.payload)
    }

    private fun registerWaiter(waiter: CommandWaiter) {
        synchronized(waiterLock) {
            waitersByRequest.getOrPut(waiter.requestId) { ArrayList(1) }.add(waiter)
            if (waiter.handshake) {
                handshakeWaiters.add(waiter)
            }
            startDispatcherLocked()
        }
    }

    private fun unregisterWaiter(waiter: CommandWaiter) {
        var jobToCancel: Job? = null
        synchronized(waiterLock) {
            val list = waitersByRequest[waiter.requestId]
            if (list != null) {
                list.remove(waiter)
                if (list.isEmpty()) {
                    waitersByRequest.remove(waiter.requestId)
                }
            }
            if (waiter.handshake) {
                handshakeWaiters.remove(waiter)
            }
            if (waitersByRequest.isEmpty()) {
                jobToCancel = dispatcherJob
                dispatcherJob = null
                dispatcherToken?.set(false)
                dispatcherToken = null
            }
        }
        jobToCancel?.cancel()
    }

    private fun startDispatcherLocked() {
        val current = dispatcherJob
        if (current != null && current.isActive) {
            return
        }
        val token = AtomicBoolean(true)
        dispatcherToken = token
        // UNDISPATCHED keeps the collector subscribed before the waiter submits its command.
        val job = dispatcherScope.launch(Dispatchers.Default, start = CoroutineStart.UNDISPATCHED) {
            try {
                events().collect { frame ->
                    if (token.get()) {
                        dispatchFrame(frame)
                    }
                }
            } finally {
                token.set(false)
            }
        }
        dispatcherJob = job
    }

    /** Decodes one frame once and hands it to waiters by `requestId`; foreign ids are ignored. */
    private fun dispatchFrame(frame: FfiFrame) {
        val event = try {
            decodeEvent(frame)
        } catch (_: IllegalArgumentException) {
            return
        }
        when (event) {
            is FfiEvent.BridgeReady ->
                handshakeWaitersSnapshot().forEach { it.ready.set(event.handshake) }
            is FfiEvent.SessionState ->
                handshakeWaitersSnapshot().forEach { it.session.set(event.state) }
            is FfiEvent.CommandCompleted -> {
                val result = event.result
                waitersFor(result.requestId).forEach { it.completed.complete(result) }
            }
            is FfiEvent.SessionAuth -> routeTyped(frame.kind, event.result.requestId, event)
            is FfiEvent.ApiResponse -> routeTyped(frame.kind, event.response.requestId, event)
            is FfiEvent.Fscp -> routeTyped(frame.kind, fscpRequestId(event.event), event)
            is FfiEvent.Unknown -> Unit
        }
    }

    private fun routeTyped(eventKind: Int, requestId: Long, event: FfiEvent) {
        waitersFor(requestId).forEach { waiter ->
            if (waiter.typedEventKind == eventKind) {
                waiter.typed.complete(event)
            }
        }
    }

    private fun waitersFor(requestId: Long): List<CommandWaiter> =
        synchronized(waiterLock) {
            waitersByRequest[requestId]?.toList() ?: emptyList<CommandWaiter>()
        }

    private fun handshakeWaitersSnapshot(): List<CommandWaiter> =
        synchronized(waiterLock) {
            if (handshakeWaiters.isEmpty()) {
                emptyList<CommandWaiter>()
            } else {
                ArrayList(handshakeWaiters)
            }
        }

    private fun fscpRequestId(event: FscpEvent): Long = when (event) {
        is FscpEvent.Bootstrap -> event.event.requestId
        is FscpEvent.Epoch -> event.event.requestId
        is FscpEvent.Material -> event.event.requestId
        is FscpEvent.V2MaterialState -> event.event.requestId
        is FscpEvent.V2Session -> event.event.requestId
        is FscpEvent.V2Sent -> event.event.requestId
        is FscpEvent.V2Received -> event.event.requestId
        is FscpEvent.V2DeviceBundles -> event.event.requestId
        is FscpEvent.V2SafetyNumber -> event.event.requestId
        is FscpEvent.V2SendRetry -> event.event.requestId
        is FscpEvent.V2DeviceApproval -> event.event.requestId
        is FscpEvent.V2ReceivedPreview -> event.event.requestId
        is FscpEvent.V2D2dApplied -> event.event.requestId
        is FscpEvent.V2BootstrapOutcome -> event.event.requestId
        is FscpEvent.V2D2dTargetPrepared -> event.event.requestId
        is FscpEvent.V2D2dEnvelopeBuilt -> event.event.requestId
        is FscpEvent.V2BackupOutcome -> event.event.requestId
        is FscpEvent.V2DeviceProof -> event.event.requestId
    }

    private fun fscpTypedValue(event: FscpEvent): Any = when (event) {
        is FscpEvent.Bootstrap -> event.event
        is FscpEvent.Epoch -> event.event
        is FscpEvent.Material -> event.event
        is FscpEvent.V2MaterialState -> event.event
        is FscpEvent.V2Session -> event.event
        is FscpEvent.V2Sent -> event.event
        is FscpEvent.V2Received -> event.event
        is FscpEvent.V2DeviceBundles -> event.event
        is FscpEvent.V2SafetyNumber -> event.event
        is FscpEvent.V2SendRetry -> event.event
        is FscpEvent.V2DeviceApproval -> event.event
        is FscpEvent.V2ReceivedPreview -> event.event
        is FscpEvent.V2D2dApplied -> event.event
        is FscpEvent.V2BootstrapOutcome -> event.event
        is FscpEvent.V2D2dTargetPrepared -> event.event
        is FscpEvent.V2D2dEnvelopeBuilt -> event.event
        is FscpEvent.V2BackupOutcome -> event.event
        is FscpEvent.V2DeviceProof -> event.event
    }

    fun command(kind: Int, requestId: Long, payload: ByteArray? = null): Int =
        transport.command(kind, requestId, payload)

    fun cancel(requestId: Long): Int = transport.cancel(requestId)

    /** Process-unique non-zero `requestId`; `1` stays reserved for [handshake]'s default. */
    fun nextRequestId(): Long = REQUEST_IDS.incrementAndGet()

    /**
     * Sends `bridge.handshake` and waits for the matching `command.completed`.
     *
     * `bridge.ready` (the accepted [BridgeHandshake]) and the latest `session.state` emitted before
     * the completion are part of a [HandshakeOutcome.Ready] outcome.
     */
    suspend fun handshake(
        uiBuildId: String,
        requestId: Long = 1,
        timeoutMs: Long = 5000,
    ): HandshakeOutcome {
        if (!transport.available()) {
            return HandshakeOutcome.Unavailable
        }
        val payload = json.encodeToString(
            BridgeHandshake.serializer(),
            BridgeHandshake(
                bridgeAbiVersion = FfiAbi.BRIDGE_ABI_VERSION.toLong(),
                uiBuildId = uiBuildId,
            ),
        ).toByteArray(Charsets.UTF_8)
        return try {
            withTimeout(timeoutMs) {
                awaitHandshake(requestId, payload)
            }
        } catch (_: TimeoutCancellationException) {
            HandshakeOutcome.TimedOut
        }
    }

    private suspend fun awaitHandshake(
        requestId: Long,
        payload: ByteArray,
    ): HandshakeOutcome {
        val waiter = CommandWaiter(requestId = requestId, handshake = true)
        registerWaiter(waiter)
        try {
            val status = try {
                transport.command(FfiAbi.COMMAND_BRIDGE_HANDSHAKE, requestId, payload)
            } catch (_: UnsatisfiedLinkError) {
                return HandshakeOutcome.Unavailable
            }
            if (status != FfiAbi.OK) {
                return HandshakeOutcome.Rejected(errorCode = status, error = null)
            }
            val result = waiter.completed.await()
            return when (result.status) {
                BridgeCommandStatus.Ok -> {
                    val handshake = waiter.ready.get()
                    if (handshake == null) {
                        HandshakeOutcome.Rejected(
                            errorCode = null,
                            error = "bridge.ready missing before command.completed",
                        )
                    } else {
                        HandshakeOutcome.Ready(handshake = handshake, state = waiter.session.get())
                    }
                }
                else -> HandshakeOutcome.Rejected(
                    errorCode = result.errorCode,
                    error = result.error,
                )
            }
        } finally {
            unregisterWaiter(waiter)
        }
    }

    suspend fun signIn(
        request: SessionSignInRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): SessionAuthOutcome = runSessionCommand(
        FfiAbi.COMMAND_SESSION_SIGN_IN,
        requestId,
        encodePayload(SessionSignInRequest.serializer(), request),
        timeoutMs,
    )

    suspend fun twoFactorPassword(
        request: SessionTwoFactorPasswordRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): SessionAuthOutcome = runSessionCommand(
        FfiAbi.COMMAND_SESSION_TWO_FACTOR_PASSWORD,
        requestId,
        encodePayload(SessionTwoFactorPasswordRequest.serializer(), request),
        timeoutMs,
    )

    suspend fun twoFactorCode(
        request: SessionTwoFactorCodeRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): SessionAuthOutcome = runSessionCommand(
        FfiAbi.COMMAND_SESSION_TWO_FACTOR_CODE,
        requestId,
        encodePayload(SessionTwoFactorCodeRequest.serializer(), request),
        timeoutMs,
    )

    suspend fun register(
        request: SessionRegisterRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): SessionAuthOutcome = runSessionCommand(
        FfiAbi.COMMAND_SESSION_REGISTER,
        requestId,
        encodePayload(SessionRegisterRequest.serializer(), request),
        timeoutMs,
    )

    suspend fun registerVerify(
        request: SessionRegisterVerifyRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): SessionAuthOutcome = runSessionCommand(
        FfiAbi.COMMAND_SESSION_REGISTER_VERIFY,
        requestId,
        encodePayload(SessionRegisterVerifyRequest.serializer(), request),
        timeoutMs,
    )

    suspend fun registerCancel(
        request: SessionRegisterCancelRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): SessionAuthOutcome = runSessionCommand(
        FfiAbi.COMMAND_SESSION_REGISTER_CANCEL,
        requestId,
        encodePayload(SessionRegisterCancelRequest.serializer(), request),
        timeoutMs,
    )

    suspend fun passwordResetStart(
        request: SessionPasswordResetStartRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): SessionAuthOutcome = runSessionCommand(
        FfiAbi.COMMAND_SESSION_PASSWORD_RESET_START,
        requestId,
        encodePayload(SessionPasswordResetStartRequest.serializer(), request),
        timeoutMs,
    )

    suspend fun passwordResetVerify(
        request: SessionPasswordResetVerifyRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): SessionAuthOutcome = runSessionCommand(
        FfiAbi.COMMAND_SESSION_PASSWORD_RESET_VERIFY,
        requestId,
        encodePayload(SessionPasswordResetVerifyRequest.serializer(), request),
        timeoutMs,
    )

    suspend fun passwordResetComplete(
        request: SessionPasswordResetCompleteRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): SessionAuthOutcome = runSessionCommand(
        FfiAbi.COMMAND_SESSION_PASSWORD_RESET_COMPLETE,
        requestId,
        encodePayload(SessionPasswordResetCompleteRequest.serializer(), request),
        timeoutMs,
    )

    suspend fun completeProfile(
        request: SessionCompleteProfileRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): SessionAuthOutcome = runSessionCommand(
        FfiAbi.COMMAND_SESSION_COMPLETE_PROFILE,
        requestId,
        encodePayload(SessionCompleteProfileRequest.serializer(), request),
        timeoutMs,
    )

    suspend fun refresh(
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): SessionAuthOutcome = runSessionCommand(
        FfiAbi.COMMAND_SESSION_REFRESH,
        requestId,
        payload = null,
        timeoutMs,
    )

    /** Sends `session.sign_out` with an optional [SessionSignOutRequest] wipe payload. */
    suspend fun signOut(
        request: SessionSignOutRequest? = null,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): SignOutOutcome {
        if (!transport.available()) return SignOutOutcome.Unavailable
        val payload = request?.let {
            encodePayload(SessionSignOutRequest.serializer(), it)
        }
        var submitted = false
        return try {
            withTimeout(timeoutMs) {
                awaitSignOut(requestId, payload) { submitted = true }
            }
        } catch (_: TimeoutCancellationException) {
            if (submitted) runCatching { transport.cancel(requestId) }
            SignOutOutcome.TimedOut
        } catch (error: CancellationException) {
            if (submitted) runCatching { transport.cancel(requestId) }
            throw error
        }
    }

    suspend fun apiRequest(
        request: BridgeApiRequestDto,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
    ): ApiOutcome = runApiCommand(
        FfiAbi.COMMAND_API_REQUEST,
        request.requestId,
        encodePayload(BridgeApiRequestDto.serializer(), request),
        timeoutMs,
    )

    suspend fun apiUpload(
        request: BridgeApiUploadRequestDto,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
    ): ApiOutcome = runApiCommand(
        FfiAbi.COMMAND_API_UPLOAD,
        request.requestId,
        encodePayload(BridgeApiUploadRequestDto.serializer(), request),
        timeoutMs,
    )

    suspend fun apiDownload(
        request: BridgeApiDownloadRequestDto,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
    ): ApiOutcome = runApiCommand(
        FfiAbi.COMMAND_API_DOWNLOAD,
        request.requestId,
        encodePayload(BridgeApiDownloadRequestDto.serializer(), request),
        timeoutMs,
    )

    // -----------------------------------------------------------------------
    // FSCP commands (5..29): typed result events correlated by request_id.
    // Passwords travel as transient request fields only and never enter a result.
    // -----------------------------------------------------------------------

    suspend fun fscpResolve(
        request: FscpResolveRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpBootstrapEventDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_RESOLVE,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_BOOTSTRAP,
        timeoutMs,
    )

    suspend fun fscpSyncOnLogin(
        request: FscpSyncOnLoginRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpBootstrapEventDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_SYNC_ON_LOGIN,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_BOOTSTRAP,
        timeoutMs,
    )

    suspend fun fscpCheckEpoch(
        request: FscpCheckEpochRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpEpochEventDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_CHECK_EPOCH,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_EPOCH,
        timeoutMs,
    )

    suspend fun fscpMaterialStatus(
        request: FscpMaterialRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpMaterialEventDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_MATERIAL_STATUS,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_MATERIAL,
        timeoutMs,
    )

    /** Erases one owner profile; completes with a plain `command.completed` envelope. */
    suspend fun fscpClearMaterial(
        request: FscpMaterialRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<Unit> = runFscpVoid(
        FfiAbi.COMMAND_FSCP_CLEAR_MATERIAL,
        requestId,
        encodePayload(FscpMaterialRequest.serializer(), request),
        timeoutMs,
    )

    /** Erases every stored profile; no payload, completes with `command.completed`. */
    suspend fun fscpWipeMaterial(
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<Unit> = runFscpVoid(
        FfiAbi.COMMAND_FSCP_WIPE_MATERIAL,
        requestId,
        payload = null,
        timeoutMs = timeoutMs,
    )

    suspend fun fscpV2MaterialEnsure(
        request: FscpV2MaterialEnsureRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2MaterialStateDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_MATERIAL_ENSURE,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_MATERIAL_STATE,
        timeoutMs,
    )

    suspend fun fscpV2EstablishOutbound(
        request: FscpV2EstablishOutboundRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2SessionDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_ESTABLISH_OUTBOUND,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_SESSION,
        timeoutMs,
    )

    suspend fun fscpV2EstablishInbound(
        request: FscpV2EstablishInboundRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2SessionDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_ESTABLISH_INBOUND,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_SESSION,
        timeoutMs,
    )

    suspend fun fscpV2SendDm(
        request: FscpV2SendDmRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2SentDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_SEND_DM,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_SENT,
        timeoutMs,
    )

    suspend fun fscpV2ReceiveDm(
        request: FscpV2ReceiveDmRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2ReceivedDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_RECEIVE_DM,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_RECEIVED,
        timeoutMs,
    )

    suspend fun fscpV2DeviceBundles(
        request: FscpV2DeviceBundlesRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2DeviceBundlesDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_DEVICE_BUNDLES,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_BUNDLES,
        timeoutMs,
    )

    suspend fun fscpV2SafetyNumber(
        request: FscpV2SafetyNumberRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2SafetyNumberDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_SAFETY_NUMBER,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_SAFETY_NUMBER,
        timeoutMs,
    )

    suspend fun fscpV2SendRetry(
        request: FscpV2SendRetryRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2SendRetryDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_SEND_RETRY,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_SEND_RETRY,
        timeoutMs,
    )

    suspend fun fscpV2SignDeviceApproval(
        request: FscpV2SignDeviceApprovalRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2DeviceApprovalDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_SIGN_DEVICE_APPROVAL,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_DEVICE_APPROVAL,
        timeoutMs,
    )

    /** Non-persisting preview receive: same request, answers `fscp.v2.receivedPreview`. */
    suspend fun fscpV2ReceiveDmPreview(
        request: FscpV2ReceiveDmRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2ReceivedDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_RECEIVE_DM_PREVIEW,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_RECEIVED_PREVIEW,
        timeoutMs,
    )

    suspend fun fscpV2ApplyD2dEnvelope(
        request: FscpV2ApplyD2dEnvelopeRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2D2dAppliedDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_APPLY_D2D_ENVELOPE,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_D2D_APPLIED,
        timeoutMs,
    )

    suspend fun fscpV2BootstrapEpoch(
        request: FscpV2BootstrapEpochRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2BootstrapOutcomeDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_BOOTSTRAP_EPOCH,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_BOOTSTRAP_OUTCOME,
        timeoutMs,
    )

    suspend fun fscpV2PrepareD2dTarget(
        request: FscpV2PrepareD2dTargetRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2D2dTargetPreparedDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_PREPARE_D2D_TARGET,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_D2D_TARGET_PREPARED,
        timeoutMs,
    )

    suspend fun fscpV2SendD2dRecovery(
        request: FscpV2SendD2dRecoveryRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2D2dEnvelopeBuiltDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_SEND_D2D_RECOVERY,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_D2D_ENVELOPE_BUILT,
        timeoutMs,
    )

    suspend fun fscpV2BootstrapEpochWithPassword(
        request: FscpV2BootstrapEpochWithPasswordRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2BootstrapOutcomeDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_BOOTSTRAP_OUTCOME,
        timeoutMs,
    )

    suspend fun fscpV2RestoreKeyBackup(
        request: FscpV2RestoreKeyBackupRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2BackupOutcomeDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_RESTORE_KEY_BACKUP,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_BACKUP_OUTCOME,
        timeoutMs,
    )

    suspend fun fscpV2RotateKeyBackupPassphrase(
        request: FscpV2RotateKeyBackupPassphraseRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2BackupOutcomeDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_BACKUP_OUTCOME,
        timeoutMs,
    )

    suspend fun fscpV2SignDeviceProof(
        request: FscpV2SignDeviceProofRequest,
        timeoutMs: Long = DEFAULT_COMMAND_TIMEOUT_MS,
        requestId: Long = nextRequestId(),
    ): FscpOutcome<FscpV2DeviceProofDto> = fscpCommand(
        FfiAbi.COMMAND_FSCP_V2_SIGN_DEVICE_PROOF,
        requestId,
        request,
        FfiAbi.EVENT_FSCP_V2_DEVICE_PROOF,
        timeoutMs,
    )

    private fun <T> encodePayload(serializer: KSerializer<T>, value: T): ByteArray =
        json.encodeToString(serializer, value).toByteArray(Charsets.UTF_8)

    private suspend fun awaitSignOut(
        requestId: Long,
        payload: ByteArray?,
        onSubmitted: () -> Unit,
    ): SignOutOutcome {
        val waiter = CommandWaiter(requestId = requestId)
        registerWaiter(waiter)
        try {
            val status = try {
                transport.command(FfiAbi.COMMAND_SESSION_SIGN_OUT, requestId, payload)
            } catch (_: UnsatisfiedLinkError) {
                return SignOutOutcome.Unavailable
            }
            if (status != FfiAbi.OK) {
                return SignOutOutcome.Rejected(status, null)
            }
            onSubmitted()
            val result = waiter.completed.await()
            return when (result.status) {
                BridgeCommandStatus.Ok -> SignOutOutcome.Completed(result)
                BridgeCommandStatus.Cancelled -> SignOutOutcome.Cancelled
                else -> SignOutOutcome.Rejected(result.errorCode, result.error)
            }
        } finally {
            unregisterWaiter(waiter)
        }
    }

    private suspend fun runSessionCommand(
        kind: Int,
        requestId: Long,
        payload: ByteArray?,
        timeoutMs: Long,
    ): SessionAuthOutcome = when (
        val outcome = runTypedCommand(
            kind = kind,
            requestId = requestId,
            payload = payload,
            typedEventKind = FfiAbi.EVENT_SESSION_AUTH,
            timeoutMs = timeoutMs,
        )
    ) {
        is TypedOutcome.Completed -> {
            val result = (outcome.event as? FfiEvent.SessionAuth)?.result
            if (result == null) {
                SessionAuthOutcome.Rejected(errorCode = null, error = TYPED_MISSING_ERROR)
            } else {
                SessionAuthOutcome.Completed(result)
            }
        }
        is TypedOutcome.Rejected -> SessionAuthOutcome.Rejected(outcome.errorCode, outcome.error)
        TypedOutcome.Cancelled -> SessionAuthOutcome.Cancelled
        TypedOutcome.Unavailable -> SessionAuthOutcome.Unavailable
        TypedOutcome.TimedOut -> SessionAuthOutcome.TimedOut
    }

    /**
     * Runs one API proxy command; when the bounded in-flight queue is full
     * (`FFI_BACKPRESSURE`) the core did not accept it, so the same request id is offered again
     * until a slot opens or the deadline passes. Media downloads and screen data share the one
     * worker, so an immediate refusal here used to drop data and leave images missing.
     */
    private suspend fun runApiCommand(
        kind: Int,
        requestId: Long,
        payload: ByteArray,
        timeoutMs: Long,
    ): ApiOutcome {
        val deadline = System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(timeoutMs)
        while (true) {
            val outcome = runTypedCommand(
                kind = kind,
                requestId = requestId,
                payload = payload,
                typedEventKind = FfiAbi.EVENT_API_RESPONSE,
                timeoutMs = timeoutMs,
            )
            val backpressure = outcome is TypedOutcome.Rejected &&
                outcome.errorCode == FfiAbi.BACKPRESSURE
            if (!backpressure) {
                return when (outcome) {
                    is TypedOutcome.Completed -> {
                        val response = (outcome.event as? FfiEvent.ApiResponse)?.response
                        if (response == null) {
                            ApiOutcome.Rejected(errorCode = null, error = TYPED_MISSING_ERROR)
                        } else {
                            ApiOutcome.Completed(response)
                        }
                    }
                    is TypedOutcome.Rejected -> ApiOutcome.Rejected(outcome.errorCode, outcome.error)
                    TypedOutcome.Cancelled -> ApiOutcome.Cancelled
                    TypedOutcome.Unavailable -> ApiOutcome.Unavailable
                    TypedOutcome.TimedOut -> ApiOutcome.TimedOut
                }
            }
            if (System.nanoTime() >= deadline) {
                return ApiOutcome.Rejected(FfiAbi.BACKPRESSURE, null)
            }
            delay(BACKPRESSURE_RETRY_MS)
        }
    }

    private suspend inline fun <reified Req, reified Res> fscpCommand(
        kind: Int,
        requestId: Long,
        request: Req,
        typedEventKind: Int,
        timeoutMs: Long,
    ): FscpOutcome<Res> = runFscpTyped(
        kind = kind,
        requestId = requestId,
        payload = encodePayload(serializer<Req>(), request),
        typedEventKind = typedEventKind,
        timeoutMs = timeoutMs,
    )

    private suspend inline fun <reified T> runFscpTyped(
        kind: Int,
        requestId: Long,
        payload: ByteArray,
        typedEventKind: Int,
        timeoutMs: Long,
    ): FscpOutcome<T> = when (
        val outcome = runTypedCommand(
            kind = kind,
            requestId = requestId,
            payload = payload,
            typedEventKind = typedEventKind,
            timeoutMs = timeoutMs,
        )
    ) {
        is TypedOutcome.Completed -> {
            val value = (outcome.event as? FfiEvent.Fscp)?.let { fscpTypedValue(it.event) }
            if (value is T) {
                FscpOutcome.Completed(value)
            } else {
                FscpOutcome.Rejected(errorCode = null, error = TYPED_MISSING_ERROR)
            }
        }
        is TypedOutcome.Rejected -> FscpOutcome.Rejected(outcome.errorCode, outcome.error)
        TypedOutcome.Cancelled -> FscpOutcome.Cancelled
        TypedOutcome.Unavailable -> FscpOutcome.Unavailable
        TypedOutcome.TimedOut -> FscpOutcome.TimedOut
    }

    /** FSCP commands that answer only with `command.completed` (clear/wipe material). */
    private suspend fun runFscpVoid(
        kind: Int,
        requestId: Long,
        payload: ByteArray?,
        timeoutMs: Long,
    ): FscpOutcome<Unit> {
        if (!transport.available()) {
            return FscpOutcome.Unavailable
        }
        var submitted = false
        return try {
            withTimeout(timeoutMs) {
                awaitFscpVoid(kind, requestId, payload) { submitted = true }
            }
        } catch (_: TimeoutCancellationException) {
            if (submitted) runCatching { transport.cancel(requestId) }
            FscpOutcome.TimedOut
        } catch (error: CancellationException) {
            if (submitted) runCatching { transport.cancel(requestId) }
            throw error
        }
    }

    private suspend fun awaitFscpVoid(
        kind: Int,
        requestId: Long,
        payload: ByteArray?,
        onSubmitted: () -> Unit,
    ): FscpOutcome<Unit> {
        val waiter = CommandWaiter(requestId = requestId)
        registerWaiter(waiter)
        try {
            val status = try {
                transport.command(kind, requestId, payload)
            } catch (_: UnsatisfiedLinkError) {
                return FscpOutcome.Unavailable
            }
            if (status != FfiAbi.OK) {
                return FscpOutcome.Rejected(status, null)
            }
            onSubmitted()
            val result = waiter.completed.await()
            return when (result.status) {
                BridgeCommandStatus.Ok -> FscpOutcome.Completed(Unit)
                BridgeCommandStatus.Cancelled -> FscpOutcome.Cancelled
                else -> FscpOutcome.Rejected(result.errorCode, result.error)
            }
        } finally {
            unregisterWaiter(waiter)
        }
    }

    private class CommandWaiter(
        val requestId: Long,
        val typedEventKind: Int? = null,
        val handshake: Boolean = false,
    ) {
        val typed = CompletableDeferred<FfiEvent>()
        val completed = CompletableDeferred<CommandResultDto>()
        val ready = AtomicReference<BridgeHandshake?>(null)
        val session = AtomicReference<SessionStateDto?>(null)
    }

    private sealed interface TypedOutcome {
        data class Completed(val event: FfiEvent) : TypedOutcome

        data class Rejected(val errorCode: Int?, val error: String?) : TypedOutcome

        data object Cancelled : TypedOutcome

        data object Unavailable : TypedOutcome

        data object TimedOut : TypedOutcome
    }

    private suspend fun runTypedCommand(
        kind: Int,
        requestId: Long,
        payload: ByteArray?,
        typedEventKind: Int,
        timeoutMs: Long,
    ): TypedOutcome {
        if (!transport.available()) {
            return TypedOutcome.Unavailable
        }
        var submitted = false
        return try {
            withTimeout(timeoutMs) {
                awaitTyped(kind, requestId, payload, typedEventKind) {
                    submitted = true
                }
            }
        } catch (_: TimeoutCancellationException) {
            if (submitted) {
                runCatching { transport.cancel(requestId) }
            }
            TypedOutcome.TimedOut
        } catch (error: CancellationException) {
            if (submitted) {
                runCatching { transport.cancel(requestId) }
            }
            throw error
        }
    }

    private suspend fun awaitTyped(
        kind: Int,
        requestId: Long,
        payload: ByteArray?,
        typedEventKind: Int,
        onSubmitted: () -> Unit,
    ): TypedOutcome {
        val waiter = CommandWaiter(requestId = requestId, typedEventKind = typedEventKind)
        registerWaiter(waiter)
        try {
            val status = try {
                transport.command(kind, requestId, payload)
            } catch (_: UnsatisfiedLinkError) {
                return TypedOutcome.Unavailable
            }
            if (status != FfiAbi.OK) {
                return TypedOutcome.Rejected(status, null)
            }
            onSubmitted()
            val result = waiter.completed.await()
            return when (result.status) {
                BridgeCommandStatus.Ok -> {
                    if (waiter.typed.isCompleted) {
                        TypedOutcome.Completed(waiter.typed.await())
                    } else {
                        TypedOutcome.Rejected(errorCode = null, error = TYPED_MISSING_ERROR)
                    }
                }
                BridgeCommandStatus.Cancelled -> TypedOutcome.Cancelled
                else -> TypedOutcome.Rejected(result.errorCode, result.error)
            }
        } finally {
            unregisterWaiter(waiter)
        }
    }

    companion object {
        const val EVENT_BUFFER_CAPACITY = 64
        const val DEFAULT_COMMAND_TIMEOUT_MS = 60_000L
        private const val BACKPRESSURE_RETRY_MS = 25L
        private const val TYPED_MISSING_ERROR = "typed result missing before command.completed"

        private val REQUEST_IDS = AtomicLong(1L)

        val STRICT_JSON: Json = Json {
            ignoreUnknownKeys = false
            coerceInputValues = false
            explicitNulls = true
        }
    }
}
