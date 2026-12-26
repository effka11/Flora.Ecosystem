package social.flora.ffi

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import social.flora.ffi.contracts.BridgeSessionStatus
import social.flora.ffi.contracts.SessionAuthErrorCode
import social.flora.ffi.contracts.SessionAuthResultDto
import social.flora.ffi.contracts.SessionAuthStatus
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

/**
 * Token-free session state of the native shell. Mirrors the closed
 * `SessionStateDto` statuses plus the terminal refusals `accountBlocked` and
 * `upgradeRequired` that arrive through `session.auth` results.
 */
sealed interface FloraSessionState {
    data object Loading : FloraSessionState

    data object SignedOut : FloraSessionState

    data class TwoFactorPending(val error: String? = null) : FloraSessionState

    data class Authenticated(
        val expiresAtMs: Long? = null,
        val requiresProfileCompletion: Boolean = false,
        val twoFactorEnabled: Boolean = false,
    ) : FloraSessionState

    data class Blocked(
        val errorCode: SessionAuthErrorCode = SessionAuthErrorCode.AccountBlocked,
        val blockedUntilMs: Long? = null,
        val permanent: Boolean = false,
    ) : FloraSessionState

    data object UpgradeRequired : FloraSessionState
}

/**
 * Session facade over [FfiClient] for the native shell.
 *
 * Subscribes to the typed `session.state` / `session.auth` events, applies
 * their transitions to a [StateFlow] and wraps every `session.*` command.
 * Only token-free DTO fields reach the state; passwords, codes and tokens
 * are user input to the core and are never stored, logged or echoed here.
 */
class FloraSessionStore private constructor(
    private val ffiClient: FfiClient,
    private val scope: CoroutineScope,
    private val ownsScope: Boolean,
) {
    constructor(ffiClient: FfiClient) : this(
        ffiClient = ffiClient,
        scope = CoroutineScope(SupervisorJob() + Dispatchers.Default),
        ownsScope = true,
    )

    constructor(ffiClient: FfiClient, scope: CoroutineScope) : this(
        ffiClient = ffiClient,
        scope = scope,
        ownsScope = false,
    )

    private val _state = MutableStateFlow<FloraSessionState>(FloraSessionState.Loading)
    val state: StateFlow<FloraSessionState> = _state.asStateFlow()

    private var subscriptionJob: Job? = null

    /** Starts collecting `FfiClient.events()`; idempotent while the job is active. */
    fun start() {
        if (subscriptionJob?.isActive == true) return
        subscriptionJob = scope.launch {
            ffiClient.events().collect { frame ->
                val event = try {
                    ffiClient.decodeEvent(frame)
                } catch (_: IllegalArgumentException) {
                    return@collect
                }
                when (event) {
                    is FfiEvent.SessionState -> applyState(event.state)
                    is FfiEvent.SessionAuth -> applyAuthResult(event.result)
                    else -> Unit
                }
            }
        }
    }

    /** Stops the event subscription and releases an owned scope. */
    fun close() {
        subscriptionJob?.cancel()
        subscriptionJob = null
        if (ownsScope) scope.cancel()
    }

    /** Applies the state carried by a handshake result (or falls back to SignedOut). */
    fun onHandshake(outcome: HandshakeOutcome) {
        val state = (outcome as? HandshakeOutcome.Ready)?.state
        if (state != null) {
            applyState(state)
            return
        }
        if (_state.value == FloraSessionState.Loading) {
            _state.value = FloraSessionState.SignedOut
        }
    }

    suspend fun signIn(identifier: String, password: String): SessionAuthOutcome =
        applyOutcome(
            ffiClient.signIn(
                SessionSignInRequest(identifier = identifier, password = password),
            ),
        )

    suspend fun twoFactorPassword(password: String): SessionAuthOutcome =
        applyOutcome(
            ffiClient.twoFactorPassword(SessionTwoFactorPasswordRequest(password = password)),
        )

    suspend fun twoFactorCode(code: String): SessionAuthOutcome =
        applyOutcome(
            ffiClient.twoFactorCode(SessionTwoFactorCodeRequest(code = code)),
        )

    suspend fun register(email: String, password: String): SessionAuthOutcome =
        applyOutcome(
            ffiClient.register(SessionRegisterRequest(email = email, password = password)),
        )

    suspend fun registerVerify(email: String, code: String): SessionAuthOutcome =
        applyOutcome(
            ffiClient.registerVerify(
                SessionRegisterVerifyRequest(code = code, email = email),
            ),
        )

    suspend fun registerCancel(email: String): SessionAuthOutcome =
        applyOutcome(
            ffiClient.registerCancel(SessionRegisterCancelRequest(email = email)),
        )

    suspend fun passwordResetStart(email: String): SessionAuthOutcome =
        applyOutcome(
            ffiClient.passwordResetStart(SessionPasswordResetStartRequest(email = email)),
        )

    suspend fun passwordResetVerify(email: String, code: String): SessionAuthOutcome =
        applyOutcome(
            ffiClient.passwordResetVerify(
                SessionPasswordResetVerifyRequest(code = code, email = email),
            ),
        )

    suspend fun passwordResetComplete(email: String, newPassword: String): SessionAuthOutcome =
        applyOutcome(
            ffiClient.passwordResetComplete(
                SessionPasswordResetCompleteRequest(email = email, newPassword = newPassword),
            ),
        )

    suspend fun completeProfile(displayName: String, username: String): SessionAuthOutcome =
        applyOutcome(
            ffiClient.completeProfile(
                SessionCompleteProfileRequest(displayName = displayName, username = username),
            ),
        )

    suspend fun refresh(): SessionAuthOutcome = applyOutcome(ffiClient.refresh())

    /** Refreshes the session; alias used by the shell lifecycle. */
    suspend fun refreshSession(): SessionAuthOutcome = refresh()

    suspend fun signOut(
        wipeLocalMaterial: Boolean = false,
        ownerUserUuid: String? = null,
    ): SignOutOutcome {
        val request = if (wipeLocalMaterial) {
            SessionSignOutRequest(
                wipeLocalMaterial = true,
                ownerUserUuid = ownerUserUuid,
            )
        } else {
            null
        }
        val outcome = ffiClient.signOut(request)
        if (outcome is SignOutOutcome.Completed) {
            _state.value = FloraSessionState.SignedOut
        }
        return outcome
    }

    private fun applyOutcome(outcome: SessionAuthOutcome): SessionAuthOutcome {
        if (outcome is SessionAuthOutcome.Completed) {
            applyAuthResult(outcome.result)
        }
        return outcome
    }

    private fun applyState(dto: SessionStateDto) {
        _state.value = when (dto.status) {
            BridgeSessionStatus.Anonymous -> FloraSessionState.SignedOut
            BridgeSessionStatus.TwoFactorPending -> FloraSessionState.TwoFactorPending(
                error = dto.challengeError,
            )
            BridgeSessionStatus.Authenticated -> FloraSessionState.Authenticated(
                expiresAtMs = dto.expiresAtMs,
                requiresProfileCompletion = dto.requiresProfileCompletion ?: false,
                twoFactorEnabled = dto.twoFactorEnabled ?: false,
            )
        }
    }

    private fun applyAuthResult(result: SessionAuthResultDto) {
        when (result.status) {
            SessionAuthStatus.Authenticated -> {
                if (_state.value !is FloraSessionState.Authenticated) {
                    _state.value = FloraSessionState.Authenticated()
                }
            }
            SessionAuthStatus.TwoFactorRequired -> {
                _state.value = FloraSessionState.TwoFactorPending(error = null)
            }
            SessionAuthStatus.Rejected -> when (result.errorCode) {
                SessionAuthErrorCode.InvalidCredentials -> {
                    _state.value = FloraSessionState.SignedOut
                }
                SessionAuthErrorCode.AccountBlocked -> {
                    _state.value = FloraSessionState.Blocked()
                }
                SessionAuthErrorCode.UpgradeRequired -> {
                    _state.value = FloraSessionState.UpgradeRequired
                }
                else -> Unit
            }
            SessionAuthStatus.VerificationPending, SessionAuthStatus.Completed -> Unit
        }
    }
}
