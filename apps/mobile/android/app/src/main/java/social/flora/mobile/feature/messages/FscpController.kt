package social.flora.mobile.feature.messages

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.mapNotNull
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import social.flora.ffi.FfiAbi
import social.flora.ffi.FfiClient
import social.flora.ffi.FfiEvent
import social.flora.ffi.FloraApiClient
import social.flora.ffi.FscpEvent
import social.flora.ffi.FscpOutcome
import social.flora.ffi.contracts.FscpBootstrapEventDto
import social.flora.ffi.contracts.FscpMaterialRequest
import social.flora.ffi.contracts.FscpResolveRequest
import social.flora.ffi.contracts.FscpSyncOnLoginRequest
import social.flora.ffi.contracts.FscpV2ApplyD2dEnvelopeRequest
import social.flora.ffi.contracts.FscpV2BackupOutcomeDto
import social.flora.ffi.contracts.FscpV2BootstrapEpochRequest
import social.flora.ffi.contracts.FscpV2BootstrapEpochWithPasswordRequest
import social.flora.ffi.contracts.FscpV2BootstrapOutcomeDto
import social.flora.ffi.contracts.FscpV2DeviceApprovalDto
import social.flora.ffi.contracts.FscpV2DeviceBundlesRequest
import social.flora.ffi.contracts.FscpV2EstablishOutboundRequest
import social.flora.ffi.contracts.FscpV2MaterialEnsureRequest
import social.flora.ffi.contracts.FscpV2ReceiveDmRequest
import social.flora.ffi.contracts.FscpV2ReceivedDto
import social.flora.ffi.contracts.FscpV2ReceiveOutcome
import social.flora.ffi.contracts.FscpV2RestoreKeyBackupRequest
import social.flora.ffi.contracts.FscpV2RotateKeyBackupPassphraseRequest
import social.flora.ffi.contracts.FscpV2SafetyIdentityDto
import social.flora.ffi.contracts.FscpV2SafetyNumberDto
import social.flora.ffi.contracts.FscpV2SafetyNumberRequest
import social.flora.ffi.contracts.FscpV2SendDmRequest
import social.flora.ffi.contracts.FscpV2SendRetryDto
import social.flora.ffi.contracts.FscpV2SendRetryRequest
import social.flora.ffi.contracts.FscpV2SentDto
import social.flora.ffi.contracts.FscpV2SignDeviceApprovalRequest

/** Narrow seam over the FSCP commands the message surfaces drive through [FfiClient]. */
internal interface FscpCommandGateway : FscpV2ProvisioningCommands, FscpV2SendCommands {
    suspend fun resolve(request: FscpResolveRequest): FscpOutcome<FscpBootstrapEventDto>

    suspend fun syncOnLogin(request: FscpSyncOnLoginRequest): FscpOutcome<FscpBootstrapEventDto>

    suspend fun clearMaterial(request: FscpMaterialRequest): FscpOutcome<Unit>

    suspend fun rotateKeyBackupPassphrase(
        request: FscpV2RotateKeyBackupPassphraseRequest,
    ): FscpOutcome<FscpV2BackupOutcomeDto>

    suspend fun safetyNumber(request: FscpV2SafetyNumberRequest): FscpOutcome<FscpV2SafetyNumberDto>

    suspend fun sendDm(request: FscpV2SendDmRequest): FscpOutcome<FscpV2SentDto>

    suspend fun receiveDm(request: FscpV2ReceiveDmRequest): FscpOutcome<FscpV2ReceivedDto>

    suspend fun receiveDmPreview(request: FscpV2ReceiveDmRequest): FscpOutcome<FscpV2ReceivedDto>

    suspend fun sendRetry(request: FscpV2SendRetryRequest): FscpOutcome<FscpV2SendRetryDto>

    suspend fun signDeviceApproval(
        request: FscpV2SignDeviceApprovalRequest,
    ): FscpOutcome<FscpV2DeviceApprovalDto>
}

internal class FfiFscpCommandGateway(private val client: FfiClient) : FscpCommandGateway {
    override suspend fun resolve(request: FscpResolveRequest) = client.fscpResolve(request)

    override suspend fun syncOnLogin(
        request: FscpSyncOnLoginRequest,
    ) = client.fscpSyncOnLogin(request)

    override suspend fun clearMaterial(request: FscpMaterialRequest) = client.fscpClearMaterial(request)

    override suspend fun restoreKeyBackup(
        request: FscpV2RestoreKeyBackupRequest,
    ) = client.fscpV2RestoreKeyBackup(request)

    override suspend fun rotateKeyBackupPassphrase(
        request: FscpV2RotateKeyBackupPassphraseRequest,
    ) = client.fscpV2RotateKeyBackupPassphrase(request)

    override suspend fun bootstrapEpoch(
        request: FscpV2BootstrapEpochRequest,
    ) = client.fscpV2BootstrapEpoch(request)

    override suspend fun bootstrapEpochWithPassword(
        request: FscpV2BootstrapEpochWithPasswordRequest,
    ) = client.fscpV2BootstrapEpochWithPassword(request)

    override suspend fun deviceBundles(
        request: FscpV2DeviceBundlesRequest,
    ) = client.fscpV2DeviceBundles(request)

    override suspend fun materialEnsure(
        request: FscpV2MaterialEnsureRequest,
    ) = client.fscpV2MaterialEnsure(request)

    override suspend fun applyD2dEnvelope(
        request: FscpV2ApplyD2dEnvelopeRequest,
    ) = client.fscpV2ApplyD2dEnvelope(request)

    override suspend fun establishOutbound(
        request: FscpV2EstablishOutboundRequest,
    ) = client.fscpV2EstablishOutbound(request)

    override suspend fun safetyNumber(
        request: FscpV2SafetyNumberRequest,
    ) = client.fscpV2SafetyNumber(request)

    override suspend fun sendDm(request: FscpV2SendDmRequest) = client.fscpV2SendDm(request)

    override suspend fun receiveDm(
        request: FscpV2ReceiveDmRequest,
    ) = client.fscpV2ReceiveDm(request)

    override suspend fun receiveDmPreview(
        request: FscpV2ReceiveDmRequest,
    ) = client.fscpV2ReceiveDmPreview(request)

    override suspend fun sendRetry(
        request: FscpV2SendRetryRequest,
    ) = client.fscpV2SendRetry(request)

    override suspend fun signDeviceApproval(
        request: FscpV2SignDeviceApprovalRequest,
    ) = client.fscpV2SignDeviceApproval(request)
}

/** Outcome of one plain-text send plan: the prepared request or a closed failure code. */
sealed interface FscpSendPlanOutcome {
    data class Ready(val request: FscpV2SendDmRequest) : FscpSendPlanOutcome

    data class Failed(val code: String, val detail: String? = null) : FscpSendPlanOutcome {
        /** Stable state code: `<code>:<detail>` when a detail is present. */
        fun stateCode(): String = if (detail.isNullOrBlank()) code else "$code:$detail"
    }
}

/** Strict wire plaintext plus the richer local copy (display fields kept for own/history rows). */
data class FscpOutgoingPlaintext(
    val wire: JsonObject,
    val local: JsonObject = wire,
)

/** Optional planner that turns plain text or a prepared media plaintext into `fscp.v2.sendDm`. */
fun interface FscpSendRequestPlanner {
    suspend fun plan(
        ownerUserUuid: String,
        conversationUuid: String,
        recipientUserUuid: String,
        text: String,
        messageUuid: String,
        messageKeyId: String,
        clientCreatedAt: String,
    ): FscpSendPlanOutcome

    /** Plans a send around an already-built wire plaintext (v2 media blocks, text blocks). */
    suspend fun planPlaintext(
        ownerUserUuid: String,
        conversationUuid: String,
        recipientUserUuid: String,
        plaintext: JsonObject,
        messageUuid: String,
        messageKeyId: String,
        clientCreatedAt: String,
    ): FscpSendPlanOutcome = FscpSendPlanOutcome.Failed("fscp.v2.unavailable")
}

/**
 * Process controller of the FSCP v2 message surfaces.
 *
 * Subscribes to typed FFI events and exposes one token-free [FscpUiState] flow. Passwords only
 * exist as transient arguments of [unlockWithPassword], [restoreKeyBackup] and
 * [rotateKeyBackupPassphrase]; nothing secret is logged, stored in state or kept in fields.
 * Fixture controllers never touch FFI or the network.
 */
class FscpController private constructor(
    private val gateway: FscpCommandGateway?,
    private val events: Flow<FfiEvent>?,
    private val ownerProvider: (suspend () -> String?)?,
    private val fixtureMode: Boolean,
    initial: FscpUiState,
    private val scope: CoroutineScope?,
    private val sendPlanner: FscpSendRequestPlanner?,
    private val warningQueue: FscpIdentityWarningQueue,
    private val sleep: suspend (Long) -> Unit,
    private val provisioner: FscpV2Provisioner? = null,
    private val historyBackup: FscpV2HistoryBackupSession? = null,
    private val bootstrapCache: FscpBootstrapCache? = null,
    private val messageCache: FscpMessageCache? = null,
) {
    private val _state = MutableStateFlow(initial)
    val state: StateFlow<FscpUiState> = _state.asStateFlow()

    private var eventJob: Job? = null
    private var cachedOwner: String? = null
    private var activePeerUserUuid: String? = null
    private val pendingWireByMessage = mutableMapOf<String, String>()
    private val sendPlaintextByMessage = mutableMapOf<String, Pair<JsonObject, String>>()
    private val sendAttemptByMessage = mutableMapOf<String, SendAttempt>()

    private data class SendAttempt(
        val conversationUuid: String,
        val recipientUserUuid: String,
        val text: String,
        val messageUuid: String,
        val messageKeyId: String,
        val clientCreatedAt: String,
        val preparePlaintext: (suspend () -> FscpOutgoingPlaintext?)? = null,
    )

    /** Starts collecting decoded FSCP events; idempotent and a no-op for fixtures. */
    fun start() {
        if (fixtureMode || events == null || scope == null) return
        if (eventJob?.isActive == true) return
        eventJob = scope.launch {
            events.collect { event -> applyFfiEvent(event) }
        }
    }

    /** Stops the event subscription. */
    fun close() {
        eventJob?.cancel()
        eventJob = null
    }

    private fun applyFfiEvent(event: FfiEvent) {
        when (event) {
            is FfiEvent.Fscp -> applyFscpEvent(event.event)
            else -> Unit
        }
    }

    private fun applyFscpEvent(event: FscpEvent) {
        when (event) {
            is FscpEvent.Bootstrap -> applyBootstrapEvent(event.event)
            is FscpEvent.Epoch -> Unit
            is FscpEvent.Material -> Unit
            is FscpEvent.V2MaterialState -> Unit
            is FscpEvent.V2Session -> Unit
            is FscpEvent.V2Sent -> Unit
            is FscpEvent.V2Received -> Unit
            is FscpEvent.V2DeviceBundles -> Unit
            is FscpEvent.V2SafetyNumber -> {
                _state.update { current ->
                    current.copy(
                        safety = fscpSafetyReadyState(event.event.safetyNumber, current.safety),
                    )
                }
            }
            is FscpEvent.V2SendRetry -> {
                _state.update { current ->
                    current.copy(send = fscpSendUiStateFromRetry(event.event, 0, 0))
                }
            }
            is FscpEvent.V2DeviceApproval -> {
                _state.update { it.copy(deviceApproval = FscpDeviceApprovalUiState.Approved) }
            }
            is FscpEvent.V2ReceivedPreview -> {
                _state.update { it.copy(preview = fscpPreviewStateFromReceived(event.event).flowStatus) }
            }
            is FscpEvent.V2D2dApplied -> Unit
            is FscpEvent.V2BootstrapOutcome -> applyBootstrapOutcomeEvent(event.event)
            is FscpEvent.V2D2dTargetPrepared -> Unit
            is FscpEvent.V2D2dEnvelopeBuilt -> Unit
            is FscpEvent.V2BackupOutcome -> applyBackupEvent(event.event)
            is FscpEvent.V2DeviceProof -> Unit
        }
    }

    private fun applyBootstrapEvent(event: social.flora.ffi.contracts.FscpBootstrapEventDto) {
        val status = fscpBootstrapStatusFromBridge(event.bootstrap.status)
        _state.update { current ->
            if (fscpInterimEventDropped(current)) return@update current
            val unlock = if (current.unlock is FscpUnlockUiState.Submitting) {
                fscpUnlockStateForStatus(status)
            } else {
                current.unlock
            }
            current.copy(status = status, unlock = unlock)
        }
    }

    private fun applyBackupEvent(dto: FscpV2BackupOutcomeDto) {
        val backup = fscpBackupOutcomeUi(dto)
        _state.update { current ->
            if (fscpInterimEventDropped(current)) return@update current
            val unlock = if (current.unlock is FscpUnlockUiState.Submitting ||
                current.backup is FscpBackupUiState.Restoring
            ) {
                fscpUnlockStateForBackup(backup) ?: current.unlock
            } else {
                current.unlock
            }
            current.copy(
                backup = backup,
                status = fscpStatusForBackup(backup) ?: current.status,
                unlock = unlock,
            )
        }
    }

    private fun applyBootstrapOutcomeEvent(dto: FscpV2BootstrapOutcomeDto) {
        val outcome = fscpBootstrapOutcomeUi(dto)
        if (outcome is FscpBootstrapOutcomeUi.Bootstrapped) {
            _state.update { it.copy(status = FscpBootstrapStatus.READY) }
        } else if (outcome is FscpBootstrapOutcomeUi.Rejected) {
            _state.update {
                it.copy(backup = FscpBackupUiState.Rejected(outcome.code, outcome.messageKey))
            }
        }
    }

    private suspend fun resolveOwner(): String? {
        cachedOwner?.let { return it }
        repeat(OWNER_RESOLVE_ATTEMPTS) { attempt ->
            val value = ownerProvider?.invoke()?.trim().orEmpty()
            if (value.isNotEmpty()) {
                cachedOwner = value
                return value
            }
            if (attempt < OWNER_RESOLVE_ATTEMPTS - 1) sleep(OWNER_RESOLVE_RETRY_MS)
        }
        return null
    }

    /**
     * Loads bootstrap status and the v2 device provisioning verdict for the signed-in owner.
     *
     * One pass settles the initial check together with the status and provisioning update. Every
     * await of the pass (owner, resolve, provisioning) funnels exceptions and cancellation here, so
     * a failed check never spins and never publishes the default v1 status.
     */
    suspend fun refreshBootstrapState(): FscpBootstrapStatus = refreshBootstrapState(useCache = true)

    private suspend fun refreshBootstrapState(useCache: Boolean): FscpBootstrapStatus {
        if (fixtureMode) return _state.value.status
        setInitialCheck(FscpInitialCheck.CHECKING)
        return try {
            loadBootstrapVerdict(useCache)
        } catch (cancelled: CancellationException) {
            setInitialCheck(FscpInitialCheck.FAILED)
            throw cancelled
        } catch (_: Exception) {
            setInitialCheck(FscpInitialCheck.FAILED)
        }
    }

    private suspend fun loadBootstrapVerdict(useCache: Boolean): FscpBootstrapStatus {
        val owner = resolveOwner() ?: return setInitialCheck(FscpInitialCheck.NO_USER)
        val client = gateway ?: return setInitialCheck(FscpInitialCheck.FAILED)
        if (useCache && _state.value.initialCheck != FscpInitialCheck.SETTLED) {
            bootstrapCache?.get(owner)?.let { cached ->
                applyCachedBootstrapVerdict(cached)
                return _state.value.status
            }
        }
        val v1Status = when (val result = client.resolve(
            FscpResolveRequest(
                ownerUserUuid = owner,
                accountPassword = null,
                preferBackupOverLocal = false,
                forceRestoreFromBackupOnLogin = false,
            ),
        )) {
            is FscpOutcome.Completed -> fscpBootstrapStatusFromBridge(result.value.bootstrap.status)
            is FscpOutcome.Rejected -> null
            FscpOutcome.Cancelled -> return setInitialCheck(FscpInitialCheck.FAILED)
            FscpOutcome.Unavailable,
            FscpOutcome.TimedOut,
            -> null
        }
        val provisioning = if (provisioner != null) {
            provisioner.provision(owner)
        } else {
            readProvisioningState(owner)
        }

        // The record rule keeps `PasswordRequired`; the raw verdict rides along so an unreadable
        // backup stays distinguishable without waiting for an FFI event.
        val backup = provisioning?.let(::fscpBackupStateForProvisioning)
        val nextStatus = v1Status ?: FscpBootstrapStatus.TRANSIENT_ERROR
        var recordedProvisioning = provisioning ?: _state.value.provisioning
        var recordedBackup: FscpBackupUiState = backup ?: _state.value.backup
        _state.update { current ->
            val next = provisioning?.let { fscpProvisioningRecord(current.provisioning, it) }
                ?: current.provisioning
            val nextBackup = backup ?: current.backup
            recordedProvisioning = next
            recordedBackup = nextBackup
            current.copy(
                status = nextStatus,
                provisioning = next,
                backup = nextBackup,
                initialCheck = fscpInitialCheckAfterRefresh(
                    current = current.initialCheck,
                    v1Status = v1Status,
                    provisioning = next,
                    hasProvisioner = provisioner != null,
                ),
            )
        }

        val cache = bootstrapCache
        if (cache != null) {
            if (provisioning !is FscpProvisioningState.Failed &&
                fscpBootstrapVerdictCacheable(nextStatus, recordedProvisioning)
            ) {
                cache.put(
                    owner,
                    FscpBootstrapVerdict(
                        status = nextStatus,
                        provisioning = recordedProvisioning,
                        backup = recordedBackup,
                    ),
                )
            } else {
                cache.clear()
            }
        }
        return _state.value.status
    }

    private fun applyCachedBootstrapVerdict(cached: FscpBootstrapVerdict) {
        _state.update { current ->
            current.copy(
                status = cached.status,
                provisioning = fscpProvisioningRecord(current.provisioning, cached.provisioning),
                backup = cached.backup ?: current.backup,
                initialCheck = FscpInitialCheck.SETTLED,
            )
        }
    }

    /** Replaces the cached verdict with the current state after an explicit action. */
    private fun refreshBootstrapCacheFromState(owner: String?) {
        val cache = bootstrapCache ?: return
        val key = owner?.trim()?.takeIf { it.isNotEmpty() } ?: cachedOwner ?: return
        val snapshot = _state.value
        if (fscpBootstrapVerdictCacheable(snapshot.status, snapshot.provisioning)) {
            cache.put(
                key,
                FscpBootstrapVerdict(
                    status = snapshot.status,
                    provisioning = snapshot.provisioning,
                    backup = snapshot.backup,
                ),
            )
        } else {
            cache.clear()
        }
    }

    /** Applies [next] unless the check already settled, and returns the current status. */
    private fun setInitialCheck(next: FscpInitialCheck): FscpBootstrapStatus {
        _state.update { current ->
            current.copy(initialCheck = current.unresolvedCheckOr(next))
        }
        return _state.value.status
    }

    /** Keeps a settled check closed; an unresolved one takes [next]. */
    private fun FscpUiState.unresolvedCheckOr(next: FscpInitialCheck): FscpInitialCheck =
        if (initialCheck == FscpInitialCheck.SETTLED) initialCheck else next

    private suspend fun readProvisioningState(owner: String): FscpProvisioningState? {
        val client = gateway ?: return null
        return when (val result = client.deviceBundles(FscpV2DeviceBundlesRequest(owner))) {
            is FscpOutcome.Completed -> when {
                result.value.activeBundle.isNotEmpty() -> FscpProvisioningState.Active
                result.value.pendingBundle.isNotEmpty() -> FscpProvisioningState.Pending
                else -> FscpProvisioningState.Unavailable
            }
            is FscpOutcome.Rejected -> FscpProvisioningState.Failed(
                stage = "deviceBundles",
                code = result.errorCode?.toString(),
            )
            FscpOutcome.Cancelled -> null
            FscpOutcome.Unavailable,
            FscpOutcome.TimedOut,
            -> FscpProvisioningState.Unavailable
        }
    }

    // --- Unlock sheet --------------------------------------------------------

    /** Resets an error/success state back to idle when the sheet closes or reopens. */
    fun resetUnlock() {
        _state.update { current ->
            if (current.unlock is FscpUnlockUiState.Submitting) {
                current
            } else {
                current.copy(unlock = FscpUnlockUiState.Idle)
            }
        }
    }

    /**
     * Restores keys with the account password. The password is passed straight to the command
     * and never stored; returns the resulting unlock state.
     *
     * A live provisioner owns this path: the password is restore-only, never replaces the
     * login-proven handoff and never creates a first epoch, so an unproven v2 answer cannot fall
     * back to the v1 sync or the local material wipe.
     */
    suspend fun unlockWithPassword(password: String): FscpUnlockUiState {
        if (!fscpUnlockSubmitEnabled(password)) return _state.value.unlock
        if (fixtureMode) {
            val outcome = fscpOutcomeForFixture(password)
            val next = fscpUnlockStateForOutcome(outcome)
            _state.update { current ->
                val status = when (outcome) {
                    MessagesFscpOutcome.READY -> FscpBootstrapStatus.READY
                    MessagesFscpOutcome.WRONG_PASSWORD -> FscpBootstrapStatus.WRONG_PASSWORD
                    MessagesFscpOutcome.BACKUP_NOT_FOUND -> FscpBootstrapStatus.BACKUP_NOT_FOUND
                    MessagesFscpOutcome.FAILED -> current.status
                }
                current.copy(status = status, unlock = next)
            }
            return _state.value.unlock
        }
        _state.update { it.copy(unlock = FscpUnlockUiState.Submitting) }
        val owner = resolveOwner()
        if (owner == null) {
            val next = fscpUnlockNoUserError()
            _state.update { current ->
                current.copy(
                    unlock = next,
                    initialCheck = current.unresolvedCheckOr(FscpInitialCheck.NO_USER),
                )
            }
            return next
        }
        val client = gateway
        if (client == null) {
            val next = fscpUnlockNetworkError()
            _state.update { current ->
                current.copy(
                    unlock = next,
                    initialCheck = current.unresolvedCheckOr(FscpInitialCheck.FAILED),
                )
            }
            return next
        }
        if (provisioner != null) {
            bootstrapCache?.clear()
            val candidate = provisioner.provision(owner, restorePassword = password)
            val next = fscpUnlockStateForProvisioning(candidate)
            val backup = fscpBackupStateForProvisioning(candidate)
            _state.update { current ->
                val recorded = fscpProvisioningRecord(current.provisioning, candidate)
                current.copy(
                    unlock = next,
                    provisioning = recorded,
                    backup = backup ?: current.backup,
                    status = backup?.let(::fscpStatusForBackup) ?: current.status,
                    initialCheck = current.unresolvedCheckOr(
                        if (fscpProvisioningOwnsEncryption(recorded)) {
                            FscpInitialCheck.SETTLED
                        } else {
                            FscpInitialCheck.FAILED
                        },
                    ),
                )
            }
            if (candidate is FscpProvisioningState.Failed) {
                bootstrapCache?.clear()
            } else {
                refreshBootstrapCacheFromState(owner)
            }
            return next
        }
        bootstrapCache?.clear()
        if (_state.value.status == FscpBootstrapStatus.KEY_MISMATCH) {
            client.clearMaterial(FscpMaterialRequest(owner))
        }
        val result = client.syncOnLogin(
            FscpSyncOnLoginRequest(
                ownerUserUuid = owner,
                accountPassword = password,
                autoPublishOnMismatch = false,
                preferBackupOverLocal = true,
                forceRestoreFromBackupOnLogin = true,
                skipKeyBackupUpload = true,
                authoritativeOverwrite = false,
            ),
        )
        return when (result) {
            is FscpOutcome.Completed -> {
                val status = fscpBootstrapStatusFromBridge(result.value.bootstrap.status)
                val next = fscpUnlockStateForStatus(status)
                _state.update {
                    it.copy(
                        status = status,
                        unlock = next,
                        // A real v1 answer ends the check; its banner rules apply again.
                        initialCheck = FscpInitialCheck.SETTLED,
                    )
                }
                refreshBootstrapCacheFromState(owner)
                next
            }
            is FscpOutcome.Rejected -> {
                val next = if (result.errorCode == FfiAbi.HOST_ERROR) {
                    fscpUnlockNetworkError()
                } else {
                    FscpUnlockUiState.Error("mobile.chat.unlock.failed", retryable = true)
                }
                _state.update {
                    it.copy(unlock = next, initialCheck = it.unresolvedCheckOr(FscpInitialCheck.FAILED))
                }
                next
            }
            FscpOutcome.Cancelled -> {
                _state.update { it.copy(unlock = FscpUnlockUiState.Idle) }
                FscpUnlockUiState.Idle
            }
            FscpOutcome.Unavailable,
            FscpOutcome.TimedOut,
            -> {
                val next = fscpUnlockNetworkError()
                _state.update {
                    it.copy(unlock = next, initialCheck = it.unresolvedCheckOr(FscpInitialCheck.FAILED))
                }
                next
            }
        }
    }

    /** Banner actions without a password: publish local key or retry a pending sync operation. */
    suspend fun publishOrRetryBootstrap(autoPublishOnMismatch: Boolean): FscpBootstrapStatus {
        if (fixtureMode) {
            _state.update { it.copy(status = FscpBootstrapStatus.READY) }
            return FscpBootstrapStatus.READY
        }
        val owner = resolveOwner() ?: return _state.value.status
        val client = gateway ?: return _state.value.status
        bootstrapCache?.clear()
        val result = client.syncOnLogin(
            FscpSyncOnLoginRequest(
                ownerUserUuid = owner,
                accountPassword = null,
                autoPublishOnMismatch = autoPublishOnMismatch,
                preferBackupOverLocal = false,
                forceRestoreFromBackupOnLogin = false,
                skipKeyBackupUpload = true,
                authoritativeOverwrite = false,
            ),
        )
        if (result is FscpOutcome.Completed) {
            val status = fscpBootstrapStatusFromBridge(result.value.bootstrap.status)
            _state.update { it.copy(status = status) }
            refreshBootstrapCacheFromState(owner)
            return status
        }
        return _state.value.status
    }

    /** Enroll/approve checkpoint for a pending provisioning banner; real path reloads bundles. */
    suspend fun retryProvisioning(): FscpProvisioningState {
        if (fixtureMode && _state.value.provisioning == FscpProvisioningState.Pending) {
            val next = FscpProvisioningState.Active
            _state.update { it.copy(provisioning = next) }
            return next
        }
        if (!fixtureMode) {
            // The banner of an unresolved check asks for the whole check again, not only for the
            // provisioning half of it.
            if (_state.value.initialCheck != FscpInitialCheck.SETTLED) {
                refreshBootstrapState(useCache = false)
                return _state.value.provisioning
            }
            val owner = resolveOwner()
            if (provisioner != null && owner != null) {
                bootstrapCache?.clear()
                val candidate = provisioner.provision(owner)
                _state.update { current ->
                    current.copy(provisioning = fscpProvisioningRecord(current.provisioning, candidate))
                }
                if (candidate is FscpProvisioningState.Failed) {
                    bootstrapCache?.clear()
                } else {
                    refreshBootstrapCacheFromState(owner)
                }
            } else {
                refreshBootstrapState(useCache = false)
            }
        }
        return _state.value.provisioning
    }

    // --- Backup restore / rotation / bootstrap --------------------------------

    /** `fscp.v2.restoreKeyBackup` with a transient password; no key or password reaches state. */
    suspend fun restoreKeyBackup(
        ownerUserUuid: String,
        primaryKeyEpochId: String,
        password: String,
    ): FscpBackupUiState {
        val owner = ownerUserUuid.trim()
        val epoch = primaryKeyEpochId.trim()
        if (owner.isEmpty() || epoch.isEmpty() || password.trim().isEmpty()) {
            val next = fscpBackupFailure("params", "mobile.chat.unlock.failed")
            applyBackup(next, affectsUnlock = true)
            return next
        }
        if (fixtureMode) {
            val next = if (password.trim() == "wrong") {
                fscpBackupFailure("unreadable", "mobile.chat.unlock.backup_unreadable")
            } else {
                FscpBackupUiState.Restored(epochsApplied = 1L)
            }
            applyBackup(next, affectsUnlock = true)
            return next
        }
        bootstrapCache?.clear()
        val next = when (val result = gateway?.restoreKeyBackup(
            FscpV2RestoreKeyBackupRequest(
                ownerUserUuid = owner,
                password = password,
                primaryKeyEpochId = epoch,
            ),
        )) {
            is FscpOutcome.Completed -> fscpBackupOutcomeUi(result.value)
            is FscpOutcome.Rejected -> fscpBackupFailure(
                code = result.errorCode?.toString(),
                messageKey = if (result.errorCode == FfiAbi.HOST_ERROR) {
                    "mobile.chat.unlock.network_error"
                } else {
                    "mobile.chat.unlock.failed"
                },
            )
            FscpOutcome.Cancelled -> return FscpBackupUiState.Idle
            FscpOutcome.Unavailable,
            FscpOutcome.TimedOut,
            -> fscpBackupFailure(null, "mobile.chat.unlock.network_error")
            null -> fscpBackupFailure(null, "mobile.chat.unlock.network_error")
        }
        applyBackup(next, affectsUnlock = true)
        if (next is FscpBackupUiState.Restored) {
            refreshBootstrapCacheFromState(owner)
        } else {
            bootstrapCache?.clear()
        }
        return next
    }

    /** `fscp.v2.rotateKeyBackupPassphrase` after a password change; passwords never persist. */
    suspend fun rotateKeyBackupPassphrase(
        ownerUserUuid: String,
        oldPassword: String,
        newPassword: String,
        updatedAt: String,
    ): FscpBackupUiState {
        val owner = ownerUserUuid.trim()
        if (owner.isEmpty() || oldPassword.trim().isEmpty() ||
            newPassword.trim().isEmpty() || updatedAt.trim().isEmpty()
        ) {
            val next = fscpBackupFailure("params", "mobile.chat.unlock.failed")
            _state.update { it.copy(backup = next) }
            return next
        }
        if (fixtureMode) {
            val next = FscpBackupUiState.Rotated(backupRevision = 2L)
            _state.update { it.copy(backup = next) }
            return next
        }
        bootstrapCache?.clear()
        val next = when (val result = gateway?.rotateKeyBackupPassphrase(
            FscpV2RotateKeyBackupPassphraseRequest(
                newPassword = newPassword,
                oldPassword = oldPassword,
                ownerUserUuid = owner,
                updatedAt = updatedAt,
            ),
        )) {
            is FscpOutcome.Completed -> fscpBackupOutcomeUi(result.value)
            is FscpOutcome.Rejected -> fscpBackupFailure(
                code = result.errorCode?.toString(),
                messageKey = "mobile.chat.unlock.failed",
            )
            FscpOutcome.Cancelled -> return FscpBackupUiState.Idle
            FscpOutcome.Unavailable,
            FscpOutcome.TimedOut,
            -> fscpBackupFailure(null, "mobile.chat.unlock.network_error")
            null -> fscpBackupFailure(null, "mobile.chat.unlock.network_error")
        }
        _state.update { current -> current.copy(backup = next) }
        if (next is FscpBackupUiState.Rotated || next is FscpBackupUiState.Restored) {
            refreshBootstrapCacheFromState(owner)
        } else {
            bootstrapCache?.clear()
        }
        return next
    }

    private fun applyBackup(next: FscpBackupUiState, affectsUnlock: Boolean) {
        _state.update { current ->
            val unlock = if (affectsUnlock) {
                fscpUnlockStateForBackup(next) ?: current.unlock
            } else {
                current.unlock
            }
            current.copy(
                backup = next,
                status = fscpStatusForBackup(next) ?: current.status,
                unlock = unlock,
            )
        }
    }

    /** `fscp.v2.bootstrapEpochWithPassword`: password transient, response folds to closed states. */
    suspend fun bootstrapEpochWithPassword(
        request: FscpV2BootstrapEpochWithPasswordRequest,
    ): FscpBootstrapOutcomeUi {
        if (fixtureMode) {
            val next = FscpBootstrapOutcomeUi.Bootstrapped(newKeyEpochId = request.newKeyEpochId)
            _state.update { it.copy(status = FscpBootstrapStatus.READY) }
            return next
        }
        bootstrapCache?.clear()
        val outcome = when (val result = gateway?.bootstrapEpochWithPassword(request)) {
            is FscpOutcome.Completed -> fscpBootstrapOutcomeUi(result.value)
            is FscpOutcome.Rejected -> FscpBootstrapOutcomeUi.Rejected(
                code = result.errorCode?.toString(),
                messageKey = if (result.errorCode == FfiAbi.HOST_ERROR) {
                    "mobile.chat.unlock.network_error"
                } else {
                    "mobile.chat.unlock.failed"
                },
            )
            FscpOutcome.Cancelled -> return FscpBootstrapOutcomeUi.Rejected(
                code = "cancelled",
                messageKey = "mobile.chat.unlock.failed",
            )
            FscpOutcome.Unavailable,
            FscpOutcome.TimedOut,
            -> FscpBootstrapOutcomeUi.Rejected(
                code = "unavailable",
                messageKey = "mobile.chat.unlock.network_error",
            )
            null -> FscpBootstrapOutcomeUi.Rejected(
                code = "unavailable",
                messageKey = "mobile.chat.unlock.network_error",
            )
        }
        if (outcome is FscpBootstrapOutcomeUi.Bootstrapped) {
            _state.update { it.copy(status = FscpBootstrapStatus.READY) }
            refreshBootstrapCacheFromState(request.ownerUserUuid)
        } else if (outcome is FscpBootstrapOutcomeUi.Rejected) {
            _state.update {
                it.copy(backup = FscpBackupUiState.Rejected(outcome.code, outcome.messageKey))
            }
            bootstrapCache?.clear()
        } else {
            bootstrapCache?.clear()
        }
        return outcome
    }

    // --- Safety number -------------------------------------------------------

    /** Opens the safety modal: derives the number and folds every failure into [FscpUiState.safety]. */
    suspend fun openSafety(
        conversationUuid: String,
        ownIdentity: FscpV2SafetyIdentityDto?,
        peerIdentity: FscpV2SafetyIdentityDto?,
        peerWire: String? = null,
    ): ThreadSafetyViewState {
        if (fixtureMode) {
            val current = _state.value.safety
            val next = if (current is ThreadSafetyViewState.Ready) {
                current
            } else {
                ThreadSafetyViewState.Ready(
                    groups = formatThreadSafetyNumber(threadFixtureSafetyHex())
                        ?: threadFixtureSafetyHex(),
                    status = ThreadSafetyStatus.NEW,
                    verified = false,
                )
            }
            _state.update { it.copy(safety = next) }
            return next
        }
        var resolvedOwn = ownIdentity
        var resolvedPeer = peerIdentity
        if (resolvedOwn == null && resolvedPeer == null) {
            val conversation = conversationUuid.trim()
            val wire = peerWire?.trim().orEmpty()
            if (conversation.isEmpty() || wire.isEmpty()) {
                return setSafetyUnavailable(ThreadSafetyUnavailableReason.PARAMS)
            }
            resolvedPeer = fscpReadWireSenderIdentity(wire)
                ?: return setSafetyUnavailable(ThreadSafetyUnavailableReason.PEER_IDENTITY)
            val owner = resolveOwner()
                ?: return setSafetyUnavailable(ThreadSafetyUnavailableReason.OWN_IDENTITY)
            val client = gateway
                ?: return setSafetyUnavailable(ThreadSafetyUnavailableReason.OWN_IDENTITY)
            val bundles = when (val result = client.deviceBundles(FscpV2DeviceBundlesRequest(owner))) {
                is FscpOutcome.Completed -> result.value
                is FscpOutcome.Rejected -> {
                    _state.update { it.copy(safety = ThreadSafetyViewState.Error) }
                    return ThreadSafetyViewState.Error
                }
                FscpOutcome.Cancelled -> return _state.value.safety
                FscpOutcome.Unavailable,
                FscpOutcome.TimedOut,
                -> {
                    _state.update { it.copy(safety = ThreadSafetyViewState.Error) }
                    return ThreadSafetyViewState.Error
                }
            }
            resolvedOwn = fscpReadBundleIdentity(bundles.activeBundle)
                ?: return setSafetyUnavailable(ThreadSafetyUnavailableReason.OWN_IDENTITY)
        }
        when (val request = fscpSafetyRequest(conversationUuid, resolvedOwn, resolvedPeer)) {
            is FscpSafetyRequestResult.Unavailable -> {
                return setSafetyUnavailable(request.reason)
            }
            is FscpSafetyRequestResult.Ready -> {
                val previous = _state.value.safety
                _state.update { it.copy(safety = ThreadSafetyViewState.Loading) }
                val client = gateway
                val next = if (client == null) {
                    ThreadSafetyViewState.Error
                } else {
                    when (val outcome = client.safetyNumber(request.request)) {
                        is FscpOutcome.Completed -> fscpSafetyReadyState(
                            outcome.value.safetyNumber,
                            previous,
                        )
                        is FscpOutcome.Rejected -> ThreadSafetyViewState.Error
                        FscpOutcome.Cancelled -> ThreadSafetyViewState.Idle
                        FscpOutcome.Unavailable,
                        FscpOutcome.TimedOut,
                        -> ThreadSafetyViewState.Error
                    }
                }
                _state.update { it.copy(safety = next) }
                return next
            }
        }
    }

    private fun setSafetyUnavailable(reason: ThreadSafetyUnavailableReason): ThreadSafetyViewState {
        val next = fscpSafetyUnavailable(reason)
        _state.update { it.copy(safety = next) }
        return next
    }

    /** Marks the shown safety number verified (`UNCHANGED`, `verified=true`). */
    fun verifySafety(): ThreadSafetyViewState {
        val next = fscpSafetyVerify(_state.value.safety)
        _state.update { it.copy(safety = next) }
        return next
    }

    // --- Identity warnings ---------------------------------------------------

    /** Keeps the warning list scoped to the open DM peer and drains queued records for it. */
    fun refreshIdentityWarnings(ownerUserUuid: String, peerUserUuid: String) {
        val peer = peerUserUuid.trim().lowercase()
        if (peer.isEmpty()) return
        activePeerUserUuid = peer
        if (fixtureMode) return
        val drained = warningQueue.drain(ownerUserUuid)
        val merged = drained.fold(_state.value.identityWarnings) { acc, warning ->
            fscpMergeIdentityWarning(acc, warning)
        }
        _state.update { it.copy(identityWarnings = fscpFilterIdentityWarnings(merged, peer)) }
    }

    /** Clears the thread warning banner (RN `onDismiss`). */
    fun dismissIdentityWarnings() {
        _state.update { it.copy(identityWarnings = emptyList()) }
    }

    /** Records one D54 verdict; only `rebind` enters the warning queue. */
    fun recordIdentityVerdict(
        ownerUserUuid: String,
        peerUserUuid: String,
        senderDeviceUuid: String,
        verdict: FscpIdentityVerdict,
        peerDisplayName: String = "",
    ) {
        if (fixtureMode) return
        val recorded = warningQueue.record(
            ownerUserUuid = ownerUserUuid,
            verdict = verdict,
            peerUserUuid = peerUserUuid,
            senderDeviceUuid = senderDeviceUuid,
            peerDisplayName = peerDisplayName,
        ) ?: return
        val active = activePeerUserUuid
        if (active == null || fscpIsIdentityWarningForPeer(recorded, active)) {
            _state.update { it.copy(identityWarnings = fscpMergeIdentityWarning(it.identityWarnings, recorded)) }
        }
    }

    // --- Preview / receive ----------------------------------------------------

    private fun captureHistoryPlaintext(owner: String, wire: String, plaintextJson: String?) {
        val backup = historyBackup ?: return
        val raw = plaintextJson?.trim().orEmpty()
        if (raw.isEmpty()) return
        val parsed = try {
            Json.parseToJsonElement(raw)
        } catch (_: IllegalArgumentException) {
            return
        }
        backup.capture(owner, wire, parsed)
    }

    private suspend fun historyPreviewState(owner: String, wire: String): FscpPreviewUiState? {
        val backup = historyBackup ?: return null
        val plaintext = backup.lookupOrSync(owner, wire) ?: return null
        val content = fscpPlaintextContent(plaintext) ?: return null
        return when {
            content.text != null -> FscpPreviewUiState.Ready(content.text)
            content.images.isNotEmpty() -> FscpPreviewUiState.Media
            content.voices.isNotEmpty() -> FscpPreviewUiState.Voice
            else -> null
        }
    }

    private suspend fun historyReceiveOutcome(
        owner: String,
        wire: String,
        senderUserUuid: String?,
        senderDeviceUuid: String?,
    ): FscpReceiveUiOutcome? {
        val backup = historyBackup ?: return null
        val plaintext = backup.lookupOrSync(owner, wire) ?: return null
        val content = fscpPlaintextContent(plaintext) ?: return null
        if (content.text == null && content.images.isEmpty() && content.voices.isEmpty()) return null
        return FscpReceiveUiOutcome.Opened(
            text = content.text,
            senderUserUuid = senderUserUuid,
            senderDeviceUuid = senderDeviceUuid,
            images = content.images,
            voices = content.voices,
        )
    }

    private fun recordOwnSend(
        ownerUserUuid: String,
        messageUuid: String,
        wire: String,
        plaintext: JsonObject?,
        createdAt: String?,
    ) {
        if (plaintext == null) return
        val stamp = createdAt?.trim()?.takeIf { it.isNotEmpty() }
            ?: ((plaintext["clientCreatedAt"] as? JsonPrimitive)
                ?.takeIf { it.isString }
                ?.content
                ?.trim()
                .orEmpty())
        if (stamp.isEmpty()) return
        val record = FscpV2OwnPlaintext.record(
            ownerUserUuid = ownerUserUuid,
            messageUuid = messageUuid,
            wire = wire,
            plaintext = plaintext,
            createdAt = stamp,
        ) ?: return
        try {
            historyBackup?.capture(ownerUserUuid, wire, FscpV2OwnPlaintext.toMessage(record))
        } catch (_: Exception) {
            // History capture must never turn a successful send into a failure.
        }
    }

    /** Previews are cached per owner + wire hash; only terminal states are stored or returned. */
    private fun cachePreviewState(owner: String, wire: String, state: FscpPreviewUiState) {
        val cache = messageCache ?: return
        if (owner.isEmpty()) return
        cache.putPreview(owner, wire, state)
    }

    /** One real `receiveDm` success feeds the received store and its renderable preview. */
    private fun cacheReceivedOpened(
        owner: String,
        wire: String,
        opened: FscpReceiveUiOutcome.Opened,
    ) {
        val cache = messageCache ?: return
        if (owner.isEmpty()) return
        val hasContent = opened.text != null || opened.images.isNotEmpty() || opened.voices.isNotEmpty()
        if (!hasContent) return
        cache.putReceived(owner, wire, opened)
        val preview = when {
            opened.text != null -> FscpPreviewUiState.Ready(opened.text)
            opened.images.isNotEmpty() -> FscpPreviewUiState.Media
            opened.voices.isNotEmpty() -> FscpPreviewUiState.Voice
            else -> null
        }
        if (preview != null) cache.putPreview(owner, wire, preview)
    }

    /** Publishes the status-only preview field; repeated identical statuses do not re-emit. */
    private fun publishPreviewStatus(status: FscpPreviewStatus) {
        _state.update { current ->
            if (current.preview == status) current else current.copy(preview = status)
        }
    }

    /** Preview of one wire: `fscp2:` opens locally, a legacy `fscp1:` row only from history. */
    suspend fun loadPreview(ownerUserUuid: String?, wire: String): FscpPreviewUiState {
        val owner = normalizeHistoryBackupOwner(ownerUserUuid.orEmpty())
        if (!fscpIsV2Wire(wire)) {
            if (!fscpIsV1Wire(wire) || fixtureMode) {
                publishPreviewStatus(FscpPreviewStatus.PASSTHROUGH)
                return FscpPreviewUiState.Passthrough
            }
            if (owner.isNotEmpty()) {
                messageCache?.getPreview(owner, wire)?.let { cached ->
                    publishPreviewStatus(cached.flowStatus)
                    return cached
                }
                if (messageCache?.isUnreadable(owner, wire) == true) {
                    publishPreviewStatus(FscpPreviewStatus.UNAVAILABLE)
                    return FscpPreviewUiState.Unavailable
                }
            }
            // A v2-only device holds no v1 material, so the account's encrypted history is the
            // only source for a legacy row; without it the row is permanently unavailable and
            // must neither show a decrypt error nor be retried.
            val next = if (owner.isEmpty()) {
                FscpPreviewUiState.Unavailable
            } else {
                historyPreviewState(owner, wire) ?: run {
                    messageCache?.markUnreadable(owner, wire)
                    FscpPreviewUiState.Unavailable
                }
            }

            cachePreviewState(owner, wire, next)
            publishPreviewStatus(next.flowStatus)
            return next
        }
        if (fixtureMode) {
            val next = if (wire.contains("decrypting")) {
                FscpPreviewUiState.Decrypting
            } else {
                FscpPreviewUiState.Unavailable
            }
            publishPreviewStatus(next.flowStatus)
            return next
        }
        if (owner.isNotEmpty()) {
            messageCache?.getPreview(owner, wire)?.let { cached ->
                publishPreviewStatus(cached.flowStatus)
                return cached
            }
            val own = FscpV2OwnPlaintext.read(owner, wire = wire)
            if (own != null) {
                val next = when {
                    own.text != null -> FscpPreviewUiState.Ready(own.text)
                    own.images.isNotEmpty() -> FscpPreviewUiState.Media
                    own.voices.isNotEmpty() -> FscpPreviewUiState.Voice
                    else -> FscpPreviewUiState.Unavailable
                }
                cachePreviewState(owner, wire, next)
                publishPreviewStatus(next.flowStatus)
                return next
            }
        }
        val request = fscpBuildReceiveRequest(
            ownerUserUuid = ownerUserUuid.orEmpty(),
            wire = wire,
            nowUnixSeconds = System.currentTimeMillis() / 1000L,
        )
        if (request == null) {
            publishPreviewStatus(FscpPreviewStatus.UNAVAILABLE)
            return FscpPreviewUiState.Unavailable
        }
        publishPreviewStatus(FscpPreviewStatus.DECRYPTING)
        val next = when (val outcome = gateway?.receiveDmPreview(request)) {
            is FscpOutcome.Completed -> {
                val dto = outcome.value
                when (dto.outcome) {
                    FscpV2ReceiveOutcome.Opened,
                    FscpV2ReceiveOutcome.Stored,
                    -> {
                        captureHistoryPlaintext(request.ownerUserUuid, request.wire, dto.plaintextJson)
                        fscpPreviewStateFromReceived(dto)
                    }
                    FscpV2ReceiveOutcome.Dropped,
                    FscpV2ReceiveOutcome.Rejected,
                    -> historyPreviewState(request.ownerUserUuid, request.wire)
                        ?: fscpPreviewStateFromReceived(dto)
                }
            }
            is FscpOutcome.Rejected -> {
                if (outcome.errorCode == FfiAbi.FSCP_IDENTITY_REBIND) {
                    FscpPreviewUiState.Failed
                } else {
                    historyPreviewState(request.ownerUserUuid, request.wire)
                        ?: FscpPreviewUiState.Failed
                }
            }
            FscpOutcome.Cancelled -> historyPreviewState(request.ownerUserUuid, request.wire)
                ?: FscpPreviewUiState.Unavailable
            FscpOutcome.Unavailable -> historyPreviewState(request.ownerUserUuid, request.wire)
                ?: FscpPreviewUiState.Unavailable
            FscpOutcome.TimedOut -> historyPreviewState(request.ownerUserUuid, request.wire)
                ?: FscpPreviewUiState.Unavailable
            null -> historyPreviewState(request.ownerUserUuid, request.wire)
                ?: FscpPreviewUiState.Unavailable
        }
        cachePreviewState(owner, wire, next)
        publishPreviewStatus(next.flowStatus)
        return next
    }

    /**
     * Opens one inbound `fscp2:` wire with `fscp.v2.receiveDm`. `FFI_FSCP_IDENTITY_REBIND`
     * becomes a `Rebind` outcome and queues a rebind warning for the peer.
     *
     * A legacy `fscp1:` wire cannot be opened locally after the v2 cutover: it is answered only
     * from the account's encrypted history backup, which a device that still held v1 material
     * filled with the plaintexts it could open.
     *
     * Own rows are answered from the process-local own-plaintext cache (a sending device is not
     * a recipient of its own wire); any other wire that cannot be opened locally falls back to
     * the encrypted history cache, and every successfully opened plaintext is captured there.
     */
    suspend fun receiveWire(
        ownerUserUuid: String?,
        wire: String,
        peerUserUuid: String? = null,
        peerDisplayName: String = "",
        nowUnixSeconds: Long = System.currentTimeMillis() / 1000L,
        messageUuid: String? = null,
    ): FscpReceiveUiOutcome {
        if (!fscpIsV2Wire(wire)) {
            if (!fscpIsV1Wire(wire) || fixtureMode) return FscpReceiveUiOutcome.Failed
            val owner = normalizeHistoryBackupOwner(ownerUserUuid.orEmpty())
            if (owner.isEmpty()) return FscpReceiveUiOutcome.Unavailable
            if (messageCache?.isUnreadable(owner, wire) == true) {
                return FscpReceiveUiOutcome.Unreadable
            }
            val opened = historyReceiveOutcome(owner, wire, null, null)
            if (opened != null) return opened
            messageCache?.markUnreadable(owner, wire)
            cachePreviewState(owner, wire, FscpPreviewUiState.Unavailable)
            return FscpReceiveUiOutcome.Unreadable
        }
        if (fixtureMode) return FscpReceiveUiOutcome.Failed
        val ownerNormalized = normalizeHistoryBackupOwner(ownerUserUuid.orEmpty())
        val facts = fscpReadV2WireSenderFacts(wire)
        if (ownerNormalized.isNotEmpty() && facts != null &&
            normalizeHistoryBackupOwner(facts.senderUserUuid) == ownerNormalized
        ) {
            val own = FscpV2OwnPlaintext.read(
                ownerNormalized,
                messageUuid = messageUuid?.trim()?.takeIf { it.isNotEmpty() },
                wire = wire,
            )
            if (own != null) {
                return FscpReceiveUiOutcome.Opened(
                    text = own.text,
                    senderUserUuid = facts.senderUserUuid,
                    senderDeviceUuid = facts.senderDeviceUuid,
                    images = own.images,
                    voices = own.voices,
                )
            }
        }
        if (ownerNormalized.isNotEmpty()) {
            messageCache?.getReceived(ownerNormalized, wire)?.let { cached ->
                return cached
            }
        }
        val request = fscpBuildReceiveRequest(
            ownerUserUuid = ownerUserUuid.orEmpty(),
            wire = wire,
            nowUnixSeconds = nowUnixSeconds,
        ) ?: return FscpReceiveUiOutcome.Unavailable
        val owner = request.ownerUserUuid
        return when (val outcome = gateway?.receiveDm(request)) {
            is FscpOutcome.Completed -> {
                val dto = outcome.value
                when (dto.outcome) {
                    FscpV2ReceiveOutcome.Opened,
                    FscpV2ReceiveOutcome.Stored,
                    -> {
                        captureHistoryPlaintext(owner, request.wire, dto.plaintextJson)
                        val content = fscpPlaintextContent(dto.plaintextJson)
                        val opened = FscpReceiveUiOutcome.Opened(
                            text = content?.text,
                            senderUserUuid = dto.senderIdentity?.userUuid ?: request.senderUserUuid,
                            senderDeviceUuid = request.senderDeviceUuid,
                            images = content?.images.orEmpty(),
                            voices = content?.voices.orEmpty(),
                        )
                        cacheReceivedOpened(normalizeHistoryBackupOwner(owner), request.wire, opened)
                        opened
                    }
                    FscpV2ReceiveOutcome.Dropped -> historyReceiveOutcome(
                        owner,
                        request.wire,
                        request.senderUserUuid,
                        request.senderDeviceUuid,
                    ) ?: FscpReceiveUiOutcome.Dropped
                    FscpV2ReceiveOutcome.Rejected -> historyReceiveOutcome(
                        owner,
                        request.wire,
                        request.senderUserUuid,
                        request.senderDeviceUuid,
                    ) ?: FscpReceiveUiOutcome.Failed
                }
            }
            is FscpOutcome.Rejected -> {
                if (outcome.errorCode == FfiAbi.FSCP_IDENTITY_REBIND) {
                    val peer = peerUserUuid?.trim()?.takeIf { it.isNotEmpty() }
                        ?: request.senderUserUuid
                    recordIdentityVerdict(
                        ownerUserUuid = owner,
                        peerUserUuid = peer,
                        senderDeviceUuid = request.senderDeviceUuid,
                        verdict = FscpIdentityVerdict.REBIND,
                        peerDisplayName = peerDisplayName,
                    )
                    FscpReceiveUiOutcome.Rebind
                } else {
                    historyReceiveOutcome(
                        owner,
                        request.wire,
                        request.senderUserUuid,
                        request.senderDeviceUuid,
                    ) ?: FscpReceiveUiOutcome.Failed
                }
            }
            FscpOutcome.Cancelled -> historyReceiveOutcome(
                owner,
                request.wire,
                request.senderUserUuid,
                request.senderDeviceUuid,
            ) ?: FscpReceiveUiOutcome.Failed
            FscpOutcome.Unavailable -> historyReceiveOutcome(
                owner,
                request.wire,
                request.senderUserUuid,
                request.senderDeviceUuid,
            ) ?: FscpReceiveUiOutcome.Unavailable
            FscpOutcome.TimedOut -> historyReceiveOutcome(
                owner,
                request.wire,
                request.senderUserUuid,
                request.senderDeviceUuid,
            ) ?: FscpReceiveUiOutcome.Failed
            null -> historyReceiveOutcome(
                owner,
                request.wire,
                request.senderUserUuid,
                request.senderDeviceUuid,
            ) ?: FscpReceiveUiOutcome.Unavailable
        }
    }

    // --- Device approval ------------------------------------------------------

    /** Signs a device approval as the active device; state follows pending/approving/approved/error. */
    suspend fun signDeviceApproval(
        request: FscpV2SignDeviceApprovalRequest,
    ): FscpDeviceApprovalUiState {
        if (!fscpApproverCanSign(request.approvingDeviceStatus)) {
            val next = FscpDeviceApprovalUiState.Error(
                messageKey = "mobile.common.try_again",
                code = "approver_not_active",
            )
            _state.update { it.copy(deviceApproval = next) }
            return next
        }
        if (fixtureMode) {
            val next = FscpDeviceApprovalUiState.Approved
            _state.update { it.copy(deviceApproval = next) }
            return next
        }
        _state.update { it.copy(deviceApproval = FscpDeviceApprovalUiState.Approving) }
        val next = when (val outcome = gateway?.signDeviceApproval(request)) {
            is FscpOutcome.Completed -> FscpDeviceApprovalUiState.Approved
            is FscpOutcome.Rejected -> FscpDeviceApprovalUiState.Error(
                messageKey = "mobile.common.try_again",
                code = outcome.errorCode?.toString() ?: outcome.error,
            )
            FscpOutcome.Cancelled -> FscpDeviceApprovalUiState.Pending
            FscpOutcome.Unavailable,
            FscpOutcome.TimedOut,
            -> FscpDeviceApprovalUiState.Error(
                messageKey = "mobile.common.try_again",
                code = "unavailable",
            )
            null -> FscpDeviceApprovalUiState.Error(
                messageKey = "mobile.common.try_again",
                code = "unavailable",
            )
        }
        _state.update { it.copy(deviceApproval = next) }
        return next
    }

    // --- Send / exact-wire retry ---------------------------------------------

    /** Sends one prepared `fscp.v2.sendDm` request and uploads the wire with exact-wire retry. */
    suspend fun sendDm(
        request: FscpV2SendDmRequest,
        uploadWire: suspend (String) -> FscpSendAttemptOutcome,
        regeneratedMessageUuid: String,
        localPlaintext: JsonObject? = null,
    ): FscpSendUiState {
        if (fixtureMode) {
            val next = FscpSendUiState.Sent(request.messageUuid)
            _state.update { it.copy(send = next) }
            return next
        }
        val messageUuid = request.messageUuid
        val owner = request.ownerUserUuid.trim().ifEmpty { resolveOwner().orEmpty() }
        _state.update { it.copy(send = FscpSendUiState.Sending(messageUuid)) }
        val client = gateway
        if (client == null) {
            val next = FscpSendUiState.Failed(messageUuid, "unavailable", "mobile.chat.send.retry_failed")
            _state.update { it.copy(send = next) }
            return next
        }
        return when (val outcome = client.sendDm(request)) {
            is FscpOutcome.Completed -> {
                pendingWireByMessage[messageUuid] = outcome.value.wire
                val storedPlaintext = localPlaintext ?: request.plaintext
                sendPlaintextByMessage[messageUuid] = storedPlaintext to request.createdAt
                uploadAndReport(
                    ownerUserUuid = owner,
                    messageUuid = messageUuid,
                    initialWire = outcome.value.wire,
                    uploadWire = uploadWire,
                    regeneratedMessageUuid = regeneratedMessageUuid,
                    plaintext = storedPlaintext,
                    createdAt = request.createdAt,
                )
            }
            is FscpOutcome.Rejected -> {
                val next = FscpSendUiState.Failed(
                    messageUuid = messageUuid,
                    code = outcome.errorCode?.toString() ?: outcome.error,
                    messageKey = "mobile.chat.send.retry_failed",
                )
                _state.update { it.copy(send = next) }
                next
            }
            FscpOutcome.Cancelled -> {
                _state.update { it.copy(send = FscpSendUiState.Idle) }
                FscpSendUiState.Idle
            }
            FscpOutcome.Unavailable,
            FscpOutcome.TimedOut,
            -> {
                val next = FscpSendUiState.Failed(messageUuid, "unavailable", "mobile.chat.send.retry_failed")
                _state.update { it.copy(send = next) }
                next
            }
        }
    }

    /**
     * Composes a text DM through the injected planner and sends it through [sendDm]. Without a
     * planner the send fails cleanly into the existing failed/retry UI state.
     */
    suspend fun sendText(
        conversationUuid: String,
        recipientUserUuid: String,
        text: String,
        messageUuid: String,
        messageKeyId: String,
        clientCreatedAt: String,
        uploadWire: suspend (String) -> FscpSendAttemptOutcome,
        regeneratedMessageUuid: String,
    ): FscpSendUiState {
        if (fixtureMode) {
            val next = FscpSendUiState.Sent(messageUuid)
            _state.update { it.copy(send = next) }
            return next
        }
        val owner = resolveOwner()
        if (owner == null) {
            val next = FscpSendUiState.Failed(messageUuid, "no_user", "mobile.chat.send.retry_failed")
            _state.update { it.copy(send = next) }
            return next
        }
        val attempt = SendAttempt(
            conversationUuid = conversationUuid,
            recipientUserUuid = recipientUserUuid,
            text = text,
            messageUuid = messageUuid,
            messageKeyId = messageKeyId,
            clientCreatedAt = clientCreatedAt,
        )
        sendAttemptByMessage[messageUuid] = attempt
        return planAndSend(attempt, owner, uploadWire, regeneratedMessageUuid)
    }

    /**
     * Composes a media/text DM through the injected planner. [preparePlaintext] runs before every
     * (re)plan on the pre-wire path: it uploads media, seals the stream and returns the strict wire
     * plaintext plus the local copy with display fields. `null` fails cleanly into the retry UI.
     */
    suspend fun sendMessage(
        conversationUuid: String,
        recipientUserUuid: String,
        messageUuid: String,
        messageKeyId: String,
        clientCreatedAt: String,
        uploadWire: suspend (String) -> FscpSendAttemptOutcome,
        regeneratedMessageUuid: String,
        preparePlaintext: suspend () -> FscpOutgoingPlaintext?,
    ): FscpSendUiState {
        if (fixtureMode) {
            val next = FscpSendUiState.Sent(messageUuid)
            _state.update { it.copy(send = next) }
            return next
        }
        val owner = resolveOwner()
        if (owner == null) {
            val next = FscpSendUiState.Failed(messageUuid, "no_user", "mobile.chat.send.retry_failed")
            _state.update { it.copy(send = next) }
            return next
        }
        val attempt = SendAttempt(
            conversationUuid = conversationUuid,
            recipientUserUuid = recipientUserUuid,
            text = "",
            messageUuid = messageUuid,
            messageKeyId = messageKeyId,
            clientCreatedAt = clientCreatedAt,
            preparePlaintext = preparePlaintext,
        )
        sendAttemptByMessage[messageUuid] = attempt
        return planAndSend(attempt, owner, uploadWire, regeneratedMessageUuid)
    }

    /** Plans one stored send attempt and hands a ready request to [sendDm]. */
    private suspend fun planAndSend(
        attempt: SendAttempt,
        owner: String,
        uploadWire: suspend (String) -> FscpSendAttemptOutcome,
        regeneratedMessageUuid: String,
    ): FscpSendUiState {
        val messageUuid = attempt.messageUuid
        val planner = sendPlanner ?: return failSend(messageUuid, "fscp.v2.unavailable")
        val prepare = attempt.preparePlaintext
        val prepared: FscpOutgoingPlaintext? = if (prepare != null) {
            val value = try {
                prepare()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                null
            }
            value ?: return failSend(messageUuid, "media")
        } else {
            null
        }
        val outcome = if (prepared != null) {
            planner.planPlaintext(
                ownerUserUuid = owner,
                conversationUuid = attempt.conversationUuid,
                recipientUserUuid = attempt.recipientUserUuid,
                plaintext = prepared.wire,
                messageUuid = messageUuid,
                messageKeyId = attempt.messageKeyId,
                clientCreatedAt = attempt.clientCreatedAt,
            )
        } else {
            planner.plan(
                ownerUserUuid = owner,
                conversationUuid = attempt.conversationUuid,
                recipientUserUuid = attempt.recipientUserUuid,
                text = attempt.text,
                messageUuid = messageUuid,
                messageKeyId = attempt.messageKeyId,
                clientCreatedAt = attempt.clientCreatedAt,
            )
        }
        return when (outcome) {
            is FscpSendPlanOutcome.Ready -> sendDm(
                request = outcome.request,
                uploadWire = uploadWire,
                regeneratedMessageUuid = regeneratedMessageUuid,
                localPlaintext = prepared?.local,
            )
            is FscpSendPlanOutcome.Failed -> failSend(messageUuid, outcome.stateCode())
        }
    }

    private fun failSend(messageUuid: String, code: String): FscpSendUiState {
        val next = FscpSendUiState.Failed(
            messageUuid = messageUuid,
            code = code,
            messageKey = fscpSendFailureMessageKey(code),
        )
        _state.update { it.copy(send = next) }
        return next
    }

    /** Uploads a previously stored wire again (exact-wire retry) and reports the outcome. */
    suspend fun retryPendingSend(
        ownerUserUuid: String?,
        messageUuid: String,
        uploadWire: suspend (String) -> FscpSendAttemptOutcome,
        regeneratedMessageUuid: String,
    ): FscpSendUiState {
        if (fixtureMode) {
            val next = FscpSendUiState.Sent(messageUuid)
            _state.update { it.copy(send = next) }
            return next
        }
        val wire = pendingWireByMessage[messageUuid]
        val attempt = sendAttemptByMessage[messageUuid]
        if (wire == null && attempt == null) {
            val next = FscpSendUiState.Failed(messageUuid, "no_wire", "mobile.chat.send.retry_failed")
            _state.update { it.copy(send = next) }
            return next
        }
        val owner = ownerUserUuid?.trim()?.takeIf { it.isNotEmpty() }
            ?: resolveOwner()
            ?: return FscpSendUiState.Failed(messageUuid, "no_user", "mobile.chat.send.retry_failed")
        if (wire == null) {
            // A pre-wire failure has nothing persisted in the kernel: plan again with the same
            // message identity so the retry button can succeed once the host is available.
            _state.update { it.copy(send = FscpSendUiState.Sending(messageUuid)) }
            return planAndSend(attempt!!, owner, uploadWire, regeneratedMessageUuid)
        }
        val next = FscpSendUiState.RetryWire(messageUuid)
        _state.update { it.copy(send = next) }
        val meta = sendPlaintextByMessage[messageUuid]
        return uploadAndReport(
            ownerUserUuid = owner,
            messageUuid = messageUuid,
            initialWire = wire,
            uploadWire = uploadWire,
            regeneratedMessageUuid = regeneratedMessageUuid,
            plaintext = meta?.first,
            createdAt = meta?.second,
        )
    }

    /** Reports one attempt outcome to `fscp.v2.sendRetry`; returns the kernel decision. */
    suspend fun reportSendOutcome(
        ownerUserUuid: String,
        messageUuid: String,
        outcome: FscpSendAttemptOutcome,
        regeneratedMessageUuid: String,
    ): FscpSendRetryDecision? {
        if (fixtureMode) {
            val decision = FscpSendRetryDecision(
                action = if (outcome == FscpSendAttemptOutcome.ACKED) {
                    FscpSendRetryAction.CLEAR_STORED
                } else {
                    FscpSendRetryAction.FAIL
                },
                code = null,
                messageUuid = messageUuid,
                newMessageUuid = null,
                wire = null,
            )
            val next = if (outcome == FscpSendAttemptOutcome.ACKED) {
                FscpSendUiState.Sent(messageUuid)
            } else {
                FscpSendUiState.Failed(messageUuid, null, "mobile.chat.send.retry_failed")
            }
            _state.update { it.copy(send = next) }
            return decision
        }
        val client = gateway ?: return null
        val result = client.sendRetry(
            fscpBuildSendRetryRequest(
                ownerUserUuid = ownerUserUuid.trim(),
                messageUuid = messageUuid,
                outcome = outcome,
                regeneratedMessageUuid = regeneratedMessageUuid,
            ),
        )
        if (result !is FscpOutcome.Completed) return null
        val decision = fscpSendRetryDecision(result.value)
        val next = fscpSendUiState(fscpSendStep(decision, 0, 0), messageUuid)
        _state.update { it.copy(send = next) }
        return decision
    }

    private suspend fun uploadAndReport(
        ownerUserUuid: String,
        messageUuid: String,
        initialWire: String,
        uploadWire: suspend (String) -> FscpSendAttemptOutcome,
        regeneratedMessageUuid: String,
        plaintext: JsonObject? = null,
        createdAt: String? = null,
    ): FscpSendUiState {
        var wire = initialWire
        var transportRetries = 0
        var rebuilds = 0
        while (true) {
            val outcome = runCatching { uploadWire(wire) }
                .getOrDefault(FscpSendAttemptOutcome.TRANSPORT_FAILURE)
            val decision = reportSendDecision(
                ownerUserUuid = ownerUserUuid,
                messageUuid = messageUuid,
                outcome = outcome,
                regeneratedMessageUuid = regeneratedMessageUuid,
            )
            if (decision == null) {
                val next = FscpSendUiState.Failed(messageUuid, "sendRetry", "mobile.chat.send.retry_failed")
                _state.update { it.copy(send = next) }
                return next
            }
            when (val step = fscpSendStep(decision, transportRetries, rebuilds)) {
                FscpSendStep.Sent -> {
                    pendingWireByMessage.remove(messageUuid)
                    sendPlaintextByMessage.remove(messageUuid)
                    sendAttemptByMessage.remove(messageUuid)
                    recordOwnSend(ownerUserUuid, messageUuid, wire, plaintext, createdAt)
                    val next = FscpSendUiState.Sent(messageUuid)
                    _state.update { it.copy(send = next) }
                    return next
                }
                is FscpSendStep.UploadExactWire -> {
                    pendingWireByMessage[messageUuid] = step.wire
                    transportRetries += 1
                    _state.update { it.copy(send = FscpSendUiState.RetryWire(messageUuid)) }
                    if (step.backoffMs > 0L) sleep(step.backoffMs)
                    wire = step.wire
                }
                is FscpSendStep.Rebuild -> {
                    rebuilds += 1
                    val next = FscpSendUiState.Rebuild(messageUuid, step.newMessageUuid)
                    _state.update { it.copy(send = next) }
                    return next
                }
                FscpSendStep.Pending -> {
                    pendingWireByMessage[messageUuid] = wire
                    val next = FscpSendUiState.Pending(messageUuid)
                    _state.update { it.copy(send = next) }
                    return next
                }
                is FscpSendStep.Failed -> {
                    pendingWireByMessage[messageUuid] = wire
                    val next = FscpSendUiState.Failed(
                        messageUuid = messageUuid,
                        code = step.code,
                        messageKey = "mobile.chat.send.retry_failed",
                    )
                    _state.update { it.copy(send = next) }
                    return next
                }
            }
        }
    }

    private suspend fun reportSendDecision(
        ownerUserUuid: String,
        messageUuid: String,
        outcome: FscpSendAttemptOutcome,
        regeneratedMessageUuid: String,
    ): FscpSendRetryDecision? {
        val client = gateway ?: return null
        val result = client.sendRetry(
            fscpBuildSendRetryRequest(
                ownerUserUuid = ownerUserUuid.trim(),
                messageUuid = messageUuid,
                outcome = outcome,
                regeneratedMessageUuid = regeneratedMessageUuid,
            ),
        )
        return (result as? FscpOutcome.Completed)?.value?.let(::fscpSendRetryDecision)
    }

    companion object {
        private val sharedWarningQueue = FscpIdentityWarningQueue()

        /** Drops process-scoped FSCP UI queues and the own-plaintext cache on session end. */
        fun clearSharedSessionState() {
            sharedWarningQueue.clear()
            FscpV2OwnPlaintext.clear()
        }

        /** Real controller over [FfiClient] events/commands; fixtures use [fixture]. */
        internal fun real(
            ffiClient: FfiClient,
            ownerProvider: suspend () -> String?,
            scope: CoroutineScope,
            apiClient: FloraApiClient? = null,
            deviceUuidProvider: (() -> String)? = null,
            sendPlanner: FscpSendRequestPlanner? = null,
            warningQueue: FscpIdentityWarningQueue = sharedWarningQueue,
            historyBackup: FscpV2HistoryBackupSession? = null,
            provisioner: FscpV2Provisioner? = null,
            ownerDeviceIds: FscpV2OwnerDeviceIds? = null,
            bootstrapCache: FscpBootstrapCache = FscpBootstrapCache(),
            messageCache: FscpMessageCache = FscpMessageCache(),
        ): FscpController {
            val events = ffiClient.events().mapNotNull { frame ->
                try {
                    ffiClient.decodeEvent(frame)
                } catch (_: IllegalArgumentException) {
                    null
                }
            }
            val gateway = FfiFscpCommandGateway(ffiClient)
            val httpApi = apiClient?.let { FscpV2HttpApi(FscpV2ApiTransport(it)) }
            // A shared runtime provisioner already binds the verified-device callback; only build a
            // local one when the caller did not hand in the process-wide instance.
            val effectiveProvisioner = provisioner ?: if (httpApi != null && deviceUuidProvider != null) {
                FscpV2Provisioner(
                    commands = gateway,
                    api = httpApi,
                    deviceUuidProvider = deviceUuidProvider,
                    historyBackup = historyBackup,
                )
            } else {
                null
            }
            val installProvider = deviceUuidProvider
            val senderDeviceResolver: ((String) -> String)? = when {
                ownerDeviceIds != null -> ownerDeviceIds::get
                installProvider != null -> { _: String -> installProvider() }
                else -> null
            }
            val effectivePlanner = sendPlanner ?: if (httpApi != null && senderDeviceResolver != null) {
                FscpV2SendPlanner(
                    commands = gateway,
                    api = httpApi,
                    deviceUuidProvider = senderDeviceResolver,
                )
            } else {
                null
            }
            return FscpController(
                gateway = gateway,
                events = events,
                ownerProvider = ownerProvider,
                fixtureMode = false,
                initial = liveInitialUiState(),
                scope = scope,
                sendPlanner = effectivePlanner,
                warningQueue = warningQueue,
                sleep = { delay(it) },
                provisioner = effectiveProvisioner,
                historyBackup = historyBackup,
                bootstrapCache = bootstrapCache,
                messageCache = messageCache,
            )
        }

        /** Deterministic fixture controller: no FFI, no network, no secrets. */
        fun fixture(scenario: FscpFixtureScenario): FscpController = FscpController(
            gateway = null,
            events = null,
            ownerProvider = { FSCP_FIXTURE_OWNER_USER_UUID },
            fixtureMode = true,
            initial = fscpFixtureUiState(scenario),
            scope = null,
            sendPlanner = null,
            warningQueue = FscpIdentityWarningQueue(),
            sleep = {},
        )

        /** Test/testable factory over an injected gateway and event flow; starts CHECKING. */
        internal fun forTest(
            gateway: FscpCommandGateway,
            events: Flow<FfiEvent>? = null,
            scope: CoroutineScope? = null,
            ownerProvider: suspend () -> String? = { "owner-1" },
            sendPlanner: FscpSendRequestPlanner? = null,
            warningQueue: FscpIdentityWarningQueue = FscpIdentityWarningQueue(),
            sleep: suspend (Long) -> Unit = {},
            provisioner: FscpV2Provisioner? = null,
            historyBackup: FscpV2HistoryBackupSession? = null,
            bootstrapCache: FscpBootstrapCache = FscpBootstrapCache(),
            messageCache: FscpMessageCache = FscpMessageCache(),
        ): FscpController = FscpController(
            gateway = gateway,
            events = events,
            ownerProvider = ownerProvider,
            fixtureMode = false,
            initial = liveInitialUiState(),
            scope = scope,
            sendPlanner = sendPlanner,
            warningQueue = warningQueue,
            sleep = sleep,
            provisioner = provisioner,
            historyBackup = historyBackup,
            bootstrapCache = bootstrapCache,
            messageCache = messageCache,
        )
    }
}

/** Bounded retry of a transiently missing owner on the cold-start bootstrap check. */
private const val OWNER_RESOLVE_ATTEMPTS: Int = 3
private const val OWNER_RESOLVE_RETRY_MS: Long = 200L

/**
 * Initial view state of every live controller ([FscpController.real] and [FscpController.forTest]).
 *
 * The readiness check starts unresolved, so the first frame and the initial refresh show no keys
 * prompt, no blocked copy and no auto-opened unlock sheet. Fixture scenarios stay settled.
 */
internal fun liveInitialUiState(): FscpUiState = FscpUiState(
    fixtureMode = false,
    initialCheck = FscpInitialCheck.CHECKING,
)

/** Deterministic initial view state of each fixture scenario (no FFI). */
internal fun fscpFixtureUiState(scenario: FscpFixtureScenario): FscpUiState = when (scenario) {
    FscpFixtureScenario.DEFAULT -> FscpUiState(
        fixtureMode = true,
        status = FscpBootstrapStatus.READY,
    )
    FscpFixtureScenario.LIST_BANNER -> FscpUiState(
        fixtureMode = true,
        status = FscpBootstrapStatus.NEEDS_RESTORE,
    )
    FscpFixtureScenario.LIST_UNLOCK -> FscpUiState(
        fixtureMode = true,
        status = FscpBootstrapStatus.NEEDS_RESTORE,
    )
    FscpFixtureScenario.THREAD_IDENTITY_WARNING -> FscpUiState(
        fixtureMode = true,
        status = FscpBootstrapStatus.READY,
        identityWarnings = listOf(
            FscpIdentityWarning(
                peerUserUuid = ThreadFixture.KonstantinUserUuid.trim().lowercase(),
                senderDeviceUuid = FSCP_FIXTURE_DEVICE_UUID,
                kind = FscpIdentityWarningKind.REBIND,
            ),
        ),
    )
    FscpFixtureScenario.THREAD_SAFETY_VERIFIED -> FscpUiState(
        fixtureMode = true,
        status = FscpBootstrapStatus.READY,
        safety = ThreadSafetyViewState.Ready(
            groups = formatThreadSafetyNumber(threadFixtureSafetyHex()) ?: threadFixtureSafetyHex(),
            status = ThreadSafetyStatus.UNCHANGED,
            verified = true,
        ),
    )
    FscpFixtureScenario.THREAD_STATES -> FscpUiState(
        fixtureMode = true,
        status = FscpBootstrapStatus.READY,
        send = FscpSendUiState.Failed(
            messageUuid = "fixture-failed",
            code = null,
            messageKey = "mobile.chat.send.retry_failed",
        ),
    )
}

/** Maps a shell fixture to its deterministic FSCP scenario. */
fun fscpScenarioForFixture(fixture: social.flora.mobile.shell.FloraShellFixture): FscpFixtureScenario =
    when (fixture) {
        social.flora.mobile.shell.FloraShellFixture.MessagesFscpBanner -> FscpFixtureScenario.LIST_BANNER
        social.flora.mobile.shell.FloraShellFixture.MessagesFscpUnlock -> FscpFixtureScenario.LIST_UNLOCK
        social.flora.mobile.shell.FloraShellFixture.MessagesThreadIdentityWarning ->
            FscpFixtureScenario.THREAD_IDENTITY_WARNING
        social.flora.mobile.shell.FloraShellFixture.MessagesThreadSafetyVerified ->
            FscpFixtureScenario.THREAD_SAFETY_VERIFIED
        social.flora.mobile.shell.FloraShellFixture.MessagesThreadStates ->
            FscpFixtureScenario.THREAD_STATES
        else -> FscpFixtureScenario.DEFAULT
    }
